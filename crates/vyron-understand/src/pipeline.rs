//! Visual Pipeline: the continuous integration of a project, read from its
//! files — the workflows of GitHub Actions (and of Forgejo and Gitea, which
//! write them the same way) and `.gitlab-ci.yml` — as jobs that wait for
//! each other, to be drawn as a graph.

pub mod log;

use crate::ci::SERVICES;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use yaml_rust2::{Yaml, YamlLoader};

/// Who runs a workflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    /// GitHub Actions, Forgejo or Gitea Actions.
    Actions,
    /// GitLab CI.
    GitLab,
}

/// A step of a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// Its name, or what it runs when it has none.
    pub name: String,
    /// The command it runs.
    pub run: Option<String>,
    /// The action it uses (`actions/checkout@v4`).
    pub uses: Option<String>,
    /// The folder its command starts in, from the root; none for the root.
    pub within: Option<String>,
}

/// A job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    /// Its key in the file.
    pub id: String,
    /// Its name, as shown by the CI.
    pub name: String,
    /// The jobs it waits for (their ids).
    pub needs: Vec<String>,
    /// Its stage (GitLab).
    pub stage: Option<String>,
    /// Where it runs: `ubuntu-latest`, an image.
    pub runs_on: String,
    /// How many times it runs, with its matrix; 0 when the matrix is
    /// computed while the workflow runs.
    pub matrix: usize,
    /// When it runs (`if:`, `rules`, `only`).
    pub condition: Option<String>,
    /// A workflow it calls, instead of steps.
    pub calls: Option<String>,
    /// Its steps.
    pub steps: Vec<Step>,
    /// The files it gives, as it names them.
    pub gives: Vec<String>,
    /// Its line in the file, from 1.
    pub line: usize,
    /// Its column in the graph: 0 for those that wait for nothing.
    pub depth: usize,
}

/// A workflow: one file of GitHub Actions, or the pipeline of GitLab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workflow {
    /// Its file, from the root of the project.
    pub file: PathBuf,
    /// Its name.
    pub name: String,
    /// Who runs it.
    pub provider: Provider,
    /// What starts it: `push`, `pull_request`, `schedule`…
    pub triggers: Vec<String>,
    /// Its jobs, column by column.
    pub jobs: Vec<Job>,
    /// Why it could not be read, if it could not.
    pub error: Option<String>,
}

impl Workflow {
    /// The links of the graph: (the job waited for, the job that waits),
    /// as indexes in `jobs`.
    pub fn edges(&self) -> Vec<(usize, usize)> {
        let index: HashMap<&str, usize> = self
            .jobs
            .iter()
            .enumerate()
            .map(|(i, j)| (j.id.as_str(), i))
            .collect();
        let mut edges = Vec::new();
        for (to, job) in self.jobs.iter().enumerate() {
            for need in &job.needs {
                if let Some(&from) = index.get(need.as_str()) {
                    edges.push((from, to));
                }
            }
        }
        edges
    }

    /// How many columns.
    pub fn columns(&self) -> usize {
        self.jobs.iter().map(|j| j.depth + 1).max().unwrap_or(0)
    }
}

/// Reads every workflow of a project, of the services of [`SERVICES`] it can
/// read; the files that cannot be read come with their error.
pub fn read(root: &Path) -> Vec<Workflow> {
    sources(root)
        .into_iter()
        .map(|(provider, file, text)| match provider {
            Provider::Actions => actions(&text, file),
            Provider::GitLab => gitlab_ci(&text, file),
        })
        .collect()
}

/// The files Visual Pipeline reads, with their text and who runs them. They
/// come from the one list of the services: what is read is also what the
/// agent asks about before it changes it.
fn sources(root: &Path) -> Vec<(Provider, PathBuf, String)> {
    let mut found = Vec::new();
    for service in SERVICES {
        let Some(provider) = service.read_as else {
            continue;
        };
        for dir in service.folders {
            let Ok(entries) = std::fs::read_dir(root.join(dir)) else {
                continue;
            };
            let mut files: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "yml" || e == "yaml"))
                .collect();
            files.sort();
            for path in files {
                let rel = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                found.push((provider, rel, text));
            }
        }
        // The actions of a project have no jobs: they are not drawn.
        if provider == Provider::Actions {
            continue;
        }
        for file in service.files.iter().filter(|f| !f.contains('*')) {
            if let Ok(text) = std::fs::read_to_string(root.join(file)) {
                found.push((provider, PathBuf::from(file), text));
            }
        }
    }
    found
}

/// How many files the pipelines may include in all: a project that goes
/// round in circles, or worse, is not read for ever.
const MOST_INCLUDED: usize = 200;

/// How many files and folders are looked at for the patterns of a pipeline.
const MOST_LOOKED_AT: usize = 5000;

/// The largest file of a pipeline read, in bytes.
const LARGEST: u64 = 1 << 20;

/// What the workflows name in the project itself: the actions and workflows
/// they use, the files they include, and what these name in turn. As written,
/// from the root, without what starts them.
pub(crate) fn local_uses(root: &Path) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    // The files left to read, and who runs them.
    let mut left: Vec<(Provider, String)> = sources(root)
        .into_iter()
        .map(|(provider, _, source)| (provider, source))
        .collect();
    let mut looked_at = 0;
    while let Some((provider, source)) = left.pop() {
        for path in named_by(provider, &source) {
            let path = path.trim_start_matches("./").trim_matches('/').to_owned();
            if found.contains(&path) || found.len() >= MOST_INCLUDED {
                continue;
            }
            let files = match provider {
                Provider::Actions => ["action.yml", "action.yaml"]
                    .map(|name| format!("{path}/{name}"))
                    .to_vec(),
                Provider::GitLab if path.contains('*') => files_of(root, &path, &mut looked_at),
                Provider::GitLab => vec![path.clone()],
            };
            found.push(path);
            let read = files.iter().filter_map(|file| read_inside(root, file));
            left.extend(read.map(|source| (provider, source)));
        }
    }
    found
}

/// What one file names in the project, as written.
fn named_by(provider: Provider, source: &str) -> Vec<String> {
    let doc = load(source).unwrap_or(Yaml::Null);
    let values = |y: &Yaml| -> Vec<Yaml> {
        let map = y.as_hash();
        map.map_or_else(Vec::new, |h| h.values().cloned().collect())
    };
    match provider {
        // The steps of the jobs of a workflow, or those of an action.
        Provider::Actions => {
            let mut jobs = values(key(&doc, "jobs"));
            jobs.push(key(&doc, "runs").clone());
            let mut uses = Vec::new();
            for job in &jobs {
                uses.extend(text(key(job, "uses")));
                let steps = key(job, "steps").as_vec();
                uses.extend(
                    steps
                        .into_iter()
                        .flatten()
                        .filter_map(|s| text(key(s, "uses"))),
                );
            }
            uses.retain(|u| u.starts_with("./"));
            uses
        }
        // What the pipeline includes, then the pipelines its jobs start.
        Provider::GitLab => {
            let mut includes = vec![key(&doc, "include").clone()];
            for job in values(&doc) {
                includes.push(key(key(&job, "trigger"), "include").clone());
            }
            let items = includes.iter().flat_map(|include| {
                let one = std::slice::from_ref(include);
                include.as_vec().map_or(one, Vec::as_slice)
            });
            // A name alone is a file of the project, or an address.
            items
                .filter_map(|item| {
                    text(key(item, "local")).or_else(|| text(item).filter(|t| !t.contains("://")))
                })
                .collect()
        }
    }
}

/// Whether a path from the root stays in the project.
pub(crate) fn is_inside(path: &Path) -> bool {
    let inside = |c| matches!(c, std::path::Component::Normal(_));
    path.components().all(inside)
}

/// The text of a file of the project, by its path from the root; none out of
/// the project.
fn read_inside(root: &Path, file: &str) -> Option<String> {
    if !is_inside(Path::new(file)) {
        return None;
    }
    let path = root.join(file);
    let size = std::fs::metadata(&path).ok()?.len();
    (size <= LARGEST).then(|| std::fs::read_to_string(path).ok())?
}

/// The files a pattern stands for, by their path from the root. `looked_at`
/// counts what was looked at for all the patterns.
fn files_of(root: &Path, pattern: &str, looked_at: &mut usize) -> Vec<String> {
    let before = pattern.split_once('*').map_or("", |(before, _)| before);
    let base = before.rsplit_once('/').map_or("", |(folder, _)| folder);
    let mut found = Vec::new();
    if !is_inside(Path::new(base)) {
        return found;
    }
    let mut folders = vec![base.to_owned()];
    while let Some(folder) = folders.pop() {
        let entries = std::fs::read_dir(root.join(&folder));
        for entry in entries.into_iter().flatten().flatten() {
            *looked_at += 1;
            if *looked_at > MOST_LOOKED_AT {
                return found;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = match folder.as_str() {
                "" => name.clone(),
                _ => format!("{folder}/{name}"),
            };
            // A link to a folder is not followed.
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                if !matches!(name.as_str(), ".git" | "node_modules" | "target") {
                    folders.push(path);
                }
            } else if crate::ci::matches(&path, pattern) {
                found.push(path);
            }
        }
    }
    found
}

fn empty(file: PathBuf, provider: Provider) -> Workflow {
    let name = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Workflow {
        file,
        name,
        provider,
        triggers: Vec::new(),
        jobs: Vec::new(),
        error: None,
    }
}

fn load(text: &str) -> Result<Yaml, String> {
    let mut docs = YamlLoader::load_from_str(text).map_err(|e| e.to_string())?;
    Ok(if docs.is_empty() {
        Yaml::Null
    } else {
        docs.swap_remove(0)
    })
}

/// A value written as text: a string, a number, a boolean.
fn text(y: &Yaml) -> Option<String> {
    match y {
        Yaml::String(s) | Yaml::Real(s) => Some(s.clone()),
        Yaml::Integer(i) => Some(i.to_string()),
        Yaml::Boolean(b) => Some(b.to_string()),
        _ => None,
    }
}

/// A list of texts, or a single text.
fn texts(y: &Yaml) -> Vec<String> {
    match y {
        Yaml::Array(items) => items.iter().filter_map(text).collect(),
        other => text(other).into_iter().collect(),
    }
}

/// The value of a key of a map, whether it is written as text or not
/// (`on:` is `true` for a reader of YAML 1.1).
fn key<'a>(map: &'a Yaml, name: &str) -> &'a Yaml {
    static BAD: Yaml = Yaml::BadValue;
    match map.as_hash() {
        Some(h) => h
            .iter()
            .find(|(k, _)| match k {
                Yaml::String(s) => s == name,
                Yaml::Boolean(true) => name == "on",
                _ => false,
            })
            .map_or(&BAD, |(_, v)| v),
        None => &BAD,
    }
}

/// The first line of a command, shortened.
fn first_line(run: &str) -> String {
    let line = run.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let line = line.trim();
    if line.chars().count() > 80 {
        let cut: String = line.chars().take(79).collect();
        format!("{cut}…")
    } else {
        line.to_owned()
    }
}

/// The line, from 1, where a job is written: `  id:` under `jobs:` for
/// Actions, `id:` at the start of a line for GitLab.
fn line_of(source: &str, id: &str, top: bool) -> usize {
    let wanted = [format!("{id}:"), format!("\"{id}\":"), format!("'{id}':")];
    let mut in_jobs = top;
    // The indentation of the jobs: that of the first key under `jobs:`.
    let mut indent = top.then_some(0);
    for (i, line) in source.lines().enumerate() {
        if !top && line.starts_with("jobs:") {
            in_jobs = true;
            continue;
        }
        let t = line.trim();
        if !in_jobs || t.is_empty() || t.starts_with('#') {
            continue;
        }
        let spaces = line.len() - line.trim_start().len();
        if *indent.get_or_insert(spaces) != spaces {
            continue;
        }
        if wanted
            .iter()
            .any(|w| t == w || t.starts_with(&format!("{w} ")) || t.starts_with(&format!("{w}#")))
        {
            return i + 1;
        }
    }
    1
}

/// How many times a matrix runs its job; 0 when it is computed while the
/// workflow runs.
fn matrix_size(strategy: &Yaml) -> usize {
    let matrix = key(strategy, "matrix");
    let Some(axes) = matrix.as_hash() else {
        // `matrix: ${{ fromJson(...) }}`
        return if matches!(matrix, Yaml::String(_)) {
            0
        } else {
            1
        };
    };
    let mut product = 1usize;
    let mut any = false;
    let mut include = 0;
    let mut exclude = 0;
    for (k, v) in axes {
        match k.as_str() {
            Some("include") => include = v.as_vec().map_or(0, Vec::len),
            Some("exclude") => exclude = v.as_vec().map_or(0, Vec::len),
            _ => match v {
                Yaml::Array(values) => {
                    any = true;
                    product *= values.len();
                }
                Yaml::String(_) => return 0,
                _ => {}
            },
        }
    }
    if any {
        product.saturating_sub(exclude).max(1)
    } else {
        include.max(1)
    }
}

/// The columns of the jobs: one more than the deepest job they wait for.
fn lay_out(jobs: &mut [Job]) {
    let index: HashMap<String, usize> = jobs
        .iter()
        .enumerate()
        .map(|(i, j)| (j.id.clone(), i))
        .collect();
    let mut depth: Vec<Option<usize>> = vec![None; jobs.len()];
    fn visit(
        i: usize,
        jobs: &[Job],
        index: &HashMap<String, usize>,
        depth: &mut [Option<usize>],
        on_path: &mut Vec<bool>,
    ) -> usize {
        if let Some(d) = depth[i] {
            return d;
        }
        if on_path[i] {
            return 0; // A circle: the CI refuses it; drawn anyway.
        }
        on_path[i] = true;
        let mut d = 0;
        for need in &jobs[i].needs {
            if let Some(&n) = index.get(need) {
                d = d.max(visit(n, jobs, index, depth, on_path) + 1);
            }
        }
        on_path[i] = false;
        depth[i] = Some(d);
        d
    }
    let mut on_path = vec![false; jobs.len()];
    for i in 0..jobs.len() {
        visit(i, jobs, &index, &mut depth, &mut on_path);
    }
    for (job, d) in jobs.iter_mut().zip(depth) {
        job.depth = d.unwrap_or(0);
    }
    // Column by column, in the order of the file.
    jobs.sort_by_key(|j| j.depth);
}

/// What the steps of a job upload: the name they give it, or its path. What
/// is known only once it runs says so with its last word: `deb`
/// for `${{ steps.installers.outputs.deb }}`.
fn given(steps: &[Yaml]) -> Vec<String> {
    let uploads = |step: &&Yaml| {
        let uses = text(key(step, "uses")).unwrap_or_default();
        uses.split('@')
            .next()
            .unwrap_or_default()
            .ends_with("/upload-artifact")
    };
    let mut found = Vec::new();
    for step in steps.iter().filter(uploads) {
        let with = key(step, "with");
        let Some(said) = text(key(with, "name")).or_else(|| text(key(with, "path"))) else {
            continue;
        };
        for one in said.lines().map(|line| computed(line.trim())) {
            if !one.is_empty() && !one.starts_with('!') && !found.contains(&one) {
                found.push(one);
            }
        }
    }
    found
}

/// A text with `…` for what is computed while it runs; the last word of it
/// when there is nothing else.
fn computed(said: &str) -> String {
    let mut out = String::new();
    let mut rest = said;
    let mut last = "";
    while let Some((before, after)) = rest.split_once("${{") {
        let (inside, after) = after.split_once("}}").unwrap_or((after, ""));
        out += before;
        out.push('…');
        last = inside.trim().rsplit('.').next().unwrap_or_default();
        rest = after;
    }
    out += rest;
    match out == "…" {
        true => last.to_owned(),
        false => out,
    }
}

/// Reads a workflow of GitHub Actions (or Forgejo, or Gitea).
pub fn actions(source: &str, file: PathBuf) -> Workflow {
    let mut w = empty(file, Provider::Actions);
    let doc = match load(source) {
        Ok(doc) => doc,
        Err(e) => {
            w.error = Some(e);
            return w;
        }
    };
    if let Some(name) = text(key(&doc, "name")) {
        w.name = name;
    }
    w.triggers = match key(&doc, "on") {
        Yaml::Hash(h) => h.keys().filter_map(text).collect(),
        other => texts(other),
    };
    let folder_of = |of: &Yaml| {
        let run = key(key(of, "defaults"), "run");
        text(key(run, "working-directory"))
    };
    let Some(jobs) = key(&doc, "jobs").as_hash() else {
        return w;
    };
    for (id, job) in jobs {
        let Some(id) = text(id) else { continue };
        let steps = key(job, "steps")
            .as_vec()
            .map(|steps| {
                steps
                    .iter()
                    .map(|s| {
                        let run = text(key(s, "run"));
                        let uses = text(key(s, "uses"));
                        let name = text(key(s, "name"))
                            .or_else(|| uses.clone())
                            .or_else(|| run.as_deref().map(first_line))
                            .unwrap_or_default();
                        let within = text(key(s, "working-directory"))
                            .or_else(|| folder_of(job))
                            .or_else(|| folder_of(&doc))
                            .filter(|folder| !folder.contains("${{"));
                        Step {
                            name,
                            run,
                            uses,
                            within,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let runs_on = match key(job, "runs-on") {
            Yaml::Hash(_) => {
                let group = text(key(key(job, "runs-on"), "group"));
                let labels = texts(key(key(job, "runs-on"), "labels"));
                group.unwrap_or_else(|| labels.join(", "))
            }
            other => texts(other).join(", "),
        };
        w.jobs.push(Job {
            name: text(key(job, "name")).unwrap_or_else(|| id.clone()),
            needs: texts(key(job, "needs")),
            stage: None,
            runs_on,
            matrix: matrix_size(key(job, "strategy")),
            condition: text(key(job, "if")),
            calls: text(key(job, "uses")),
            steps,
            gives: key(job, "steps")
                .as_vec()
                .map(|s| given(s))
                .unwrap_or_default(),
            line: line_of(source, &id, false),
            depth: 0,
            id,
        });
    }
    lay_out(&mut w.jobs);
    w
}

/// The keys of `.gitlab-ci.yml` that are not jobs.
const GITLAB_RESERVED: [&str; 13] = [
    "stages",
    "variables",
    "default",
    "include",
    "workflow",
    "image",
    "services",
    "before_script",
    "after_script",
    "cache",
    "types",
    "spec",
    "interruptible",
];

/// Reads the pipeline of GitLab.
pub fn gitlab_ci(source: &str, file: PathBuf) -> Workflow {
    let mut w = empty(file, Provider::GitLab);
    w.name = "GitLab CI".into();
    let doc = match load(source) {
        Ok(doc) => doc,
        Err(e) => {
            w.error = Some(e);
            return w;
        }
    };
    let Some(top) = doc.as_hash() else {
        return w;
    };
    let mut stages = texts(key(&doc, "stages"));
    if stages.is_empty() {
        stages = ["build", "test", "deploy"].map(String::from).to_vec();
    }
    stages.insert(0, ".pre".into());
    stages.push(".post".into());
    let default_image = text(key(&doc, "image"))
        .or_else(|| text(key(key(&doc, "image"), "name")))
        .or_else(|| text(key(key(&doc, "default"), "image")))
        .unwrap_or_default();
    // Each job, and whether it says what it waits for.
    let mut found: Vec<(Job, bool)> = Vec::new();
    for (id, job) in top {
        let Some(id) = text(id) else { continue };
        if id.starts_with('.') || GITLAB_RESERVED.contains(&id.as_str()) || job.as_hash().is_none()
        {
            continue;
        }
        let stage = text(key(job, "stage")).unwrap_or_else(|| "test".into());
        let needs_given = !key(job, "needs").is_badvalue();
        let needs = match key(job, "needs") {
            Yaml::Array(items) => items
                .iter()
                .filter_map(|n| text(n).or_else(|| text(key(n, "job"))))
                .collect(),
            _ => Vec::new(),
        };
        let mut steps = Vec::new();
        for part in ["before_script", "script", "after_script"] {
            for line in texts(key(job, part)) {
                steps.push(Step {
                    name: first_line(&line),
                    run: Some(line),
                    uses: None,
                    within: None,
                });
            }
        }
        let image = text(key(job, "image"))
            .or_else(|| text(key(key(job, "image"), "name")))
            .unwrap_or_else(|| default_image.clone());
        let condition = match key(job, "rules") {
            Yaml::Array(rules) => {
                let ifs: Vec<String> = rules.iter().filter_map(|r| text(key(r, "if"))).collect();
                (!ifs.is_empty()).then(|| ifs.join(" · "))
            }
            _ => None,
        }
        .or_else(|| {
            let only = texts(key(job, "only"));
            (!only.is_empty()).then(|| format!("only: {}", only.join(", ")))
        });
        let matrix = match key(key(job, "parallel"), "matrix") {
            Yaml::Array(sets) => sets
                .iter()
                .map(|set| {
                    set.as_hash().map_or(1, |axes| {
                        axes.values()
                            .map(|v| v.as_vec().map_or(1, Vec::len))
                            .product::<usize>()
                    })
                })
                .sum(),
            _ => match key(job, "parallel") {
                Yaml::Integer(n) => *n as usize,
                _ => 1,
            },
        };
        found.push((
            Job {
                name: id.clone(),
                needs,
                stage: Some(stage),
                runs_on: image,
                matrix,
                condition,
                calls: text(key(key(job, "trigger"), "include"))
                    .or_else(|| text(key(job, "trigger")))
                    .or_else(|| text(key(key(job, "trigger"), "project"))),
                steps,
                gives: texts(key(key(job, "artifacts"), "paths")),
                line: line_of(source, &id, true),
                depth: 0,
                id,
            },
            needs_given,
        ));
    }
    // Without needs, a job waits for every job of the stages before it: for
    // those of the nearest stage that has some, which waited for the others.
    let stage_of = |j: &Job| {
        stages
            .iter()
            .position(|s| Some(s) == j.stage.as_ref())
            .unwrap_or(stages.len())
    };
    let ids_by_stage: Vec<(usize, String)> = found
        .iter()
        .map(|(j, _)| (stage_of(j), j.id.clone()))
        .collect();
    for (job, given) in &mut found {
        if *given {
            continue;
        }
        let mine = stage_of(job);
        let before = ids_by_stage
            .iter()
            .filter(|(s, _)| *s < mine)
            .map(|(s, _)| *s)
            .max();
        if let Some(stage) = before {
            job.needs = ids_by_stage
                .iter()
                .filter(|(s, _)| *s == stage)
                .map(|(_, id)| id.clone())
                .collect();
        }
    }
    w.jobs = found.into_iter().map(|(j, _)| j).collect();
    // A column for each stage that has jobs, as GitLab draws them, even for
    // a job that waits for nothing.
    let mut used: Vec<usize> = w.jobs.iter().map(&stage_of).collect();
    used.sort_unstable();
    used.dedup();
    for job in &mut w.jobs {
        let stage = stage_of(job);
        job.depth = used.iter().position(|&s| s == stage).unwrap_or(0);
    }
    w.jobs.sort_by_key(|j| j.depth);
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    const CI: &str = r#"
name: CI
on:
  push:
  pull_request:
jobs:
  test:
    name: Tests
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - name: Unit tests
        run: cargo test
  build:
    needs: test
    runs-on: ${{ matrix.os }}
    strategy:
      matrix:
        os: [ubuntu-latest, windows-latest, macos-latest]
        arch: [x64, arm64]
        exclude:
          - os: windows-latest
            arch: arm64
    steps:
      - run: |
          cargo build --release
          ls target
  lint:
    runs-on: ubuntu-latest
    steps: []
  release:
    needs: [build, lint]
    if: github.ref == 'refs/heads/main'
    uses: ./.github/workflows/release.yml
"#;

    #[test]
    fn reads_a_workflow_of_github_actions() {
        let w = actions(CI, PathBuf::from(".github/workflows/ci.yml"));
        assert_eq!(w.error, None);
        assert_eq!(w.name, "CI");
        assert_eq!(w.triggers, ["push", "pull_request"]);
        let ids: Vec<(&str, usize)> = w.jobs.iter().map(|j| (j.id.as_str(), j.depth)).collect();
        assert_eq!(
            ids,
            [("test", 0), ("lint", 0), ("build", 1), ("release", 2)]
        );
        assert_eq!(w.columns(), 3);
        let job = |id: &str| w.jobs.iter().find(|j| j.id == id).unwrap();
        assert_eq!(job("test").name, "Tests");
        assert_eq!(job("test").steps[0].name, "actions/checkout@v4");
        assert_eq!(job("test").steps[1].run.as_deref(), Some("cargo test"));
        assert_eq!(job("test").line, 7);
        assert_eq!(job("build").matrix, 5, "3 × 2 − 1");
        assert_eq!(job("build").steps[0].name, "cargo build --release");
        assert_eq!(job("release").needs, ["build", "lint"]);
        assert_eq!(
            job("release").calls.as_deref(),
            Some("./.github/workflows/release.yml")
        );
        assert!(job("release").condition.is_some());
        assert_eq!(w.edges().len(), 3);
    }

    #[test]
    fn a_job_says_where_it_works_and_what_it_gives() {
        let w = actions(
            "defaults:\n  run:\n    working-directory: shop\njobs:\n  pack:\n    steps:\n\
             \x20     - run: make\n\
             \x20     - run: make\n        working-directory: site\n\
             \x20     - run: make\n        working-directory: ${{ matrix.at }}\n\
             \x20     - uses: actions/upload-artifact@v7\n        with:\n\
             \x20         name: shop-${{ matrix.system }}\n          path: out\n\
             \x20     - uses: actions/upload-artifact@v7\n        with:\n\
             \x20         path: ${{ steps.made.outputs.deb }}\n\
             \x20     - uses: actions/upload-artifact@v7\n        with:\n\
             \x20         path: |\n            out/*.rpm\n            !out/old.rpm\n\
             \x20     - uses: actions/download-artifact@v7\n        with:\n          name: other\n",
            PathBuf::from("ci.yml"),
        );
        assert_eq!(w.error, None);
        let within: Vec<_> = w.jobs[0]
            .steps
            .iter()
            .map(|s| s.within.as_deref())
            .collect();
        assert_eq!(within[..3], [Some("shop"), Some("site"), None]);
        assert_eq!(w.jobs[0].gives, ["shop-…", "deb", "out/*.rpm"]);
        let w = gitlab_ci(
            "pack:\n  script: make\n  artifacts:\n    paths:\n      - out/\n",
            PathBuf::from(".gitlab-ci.yml"),
        );
        assert_eq!(w.jobs[0].gives, ["out/"]);
    }

    #[test]
    fn reads_the_pipeline_of_gitlab() {
        let source = r#"
stages: [build, test, deploy]
image: rust:latest
variables:
  A: "1"
.template:
  script: [echo hidden]
compile:
  stage: build
  script:
    - cargo build
unit:
  stage: test
  script: cargo test
lint:
  stage: test
  needs: []
  script: cargo clippy
pages:
  stage: deploy
  image: alpine
  script: [ls]
  rules:
    - if: $CI_COMMIT_BRANCH == "main"
docs:
  stage: deploy
  needs: [compile]
  parallel:
    matrix:
      - LANG: [fr, en, es]
  script: [make docs]
"#;
        let w = gitlab_ci(source, PathBuf::from(".gitlab-ci.yml"));
        assert_eq!(w.error, None);
        let job = |id: &str| w.jobs.iter().find(|j| j.id == id).unwrap();
        assert!(
            w.jobs
                .iter()
                .all(|j| j.id != ".template" && j.id != "variables")
        );
        assert_eq!(job("unit").needs, ["compile"], "the stage before");
        assert!(job("lint").needs.is_empty(), "needs: [] waits for nothing");
        assert_eq!(job("pages").needs, ["unit", "lint"]);
        assert_eq!(job("docs").needs, ["compile"]);
        assert_eq!(job("docs").matrix, 3);
        assert_eq!(job("pages").runs_on, "alpine");
        assert_eq!(job("unit").runs_on, "rust:latest");
        // A column for each stage.
        assert_eq!(job("compile").depth, 0);
        assert_eq!(
            job("lint").depth,
            1,
            "in its stage, though it waits for nothing"
        );
        assert_eq!(job("pages").depth, 2);
        assert_eq!(job("docs").depth, 2);
        assert_eq!(job("unit").line, 12);
        assert!(job("pages").condition.as_deref().unwrap().contains("main"));
    }

    #[test]
    fn a_broken_file_says_why_and_a_folder_is_read_whole() {
        let w = actions("jobs: [unclosed", PathBuf::from("x.yml"));
        assert!(w.error.is_some());
        let root = std::env::temp_dir().join(format!("vyron-pipeline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".github/workflows")).unwrap();
        std::fs::write(root.join(".github/workflows/ci.yml"), CI).unwrap();
        std::fs::write(root.join(".github/workflows/notes.txt"), "no").unwrap();
        std::fs::write(root.join(".gitlab-ci.yml"), "job:\n  script: [true]\n").unwrap();
        let all = read(&root);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].file, PathBuf::from(".github/workflows/ci.yml"));
        assert_eq!(all[1].provider, Provider::GitLab);
        assert!(matches!(
            matrix_size(&load("matrix: ${{ fromJson(x) }}").unwrap()),
            0
        ));
        let _ = std::fs::remove_dir_all(&root);
    }
}
