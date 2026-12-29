//! Reading the dependencies of a project from its manifests (`Cargo.toml`,
//! `package.json`, `requirements.txt`, `pyproject.toml`, `go.mod`,
//! `rythme.toml`) and the versions really used from its lock files
//! (`Cargo.lock`, `package-lock.json`, `poetry.lock`, `uv.lock`,
//! `rythme.lock`).

use crate::{Dependency, Ecosystem};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The dependencies of the project in `root`, manifest by manifest, in
/// the order of their files: those of the root, then those of its folders
/// (a site in `web/`, a service in `api/`…), three levels down at most.
pub fn scan(root: &Path) -> Vec<Dependency> {
    let mut out = Vec::new();
    for dir in folders(root) {
        // A member of a Cargo workspace is read with the workspace.
        if !out
            .iter()
            .any(|d: &Dependency| d.manifest == dir.join("Cargo.toml"))
        {
            cargo(&dir, &mut out);
        }
        npm(&dir, &mut out);
        python(&dir, root, &mut out);
        go(&dir, &mut out);
        rythme(&dir, &mut out);
    }
    out
}

/// Folders where nobody writes a manifest by hand: what the tools
/// download or build.
const SKIPPED: &[&str] = &[
    "node_modules",
    "target",
    "vendor",
    "venv",
    "env",
    "dist",
    "build",
    "out",
    "__pycache__",
    "site-packages",
];

/// The root and its folders, level by level, sorted by name.
pub(crate) fn folders(root: &Path) -> Vec<PathBuf> {
    const DEPTH: usize = 3;
    const MOST: usize = 2_000;
    let mut all = vec![root.to_path_buf()];
    let mut level = vec![root.to_path_buf()];
    for _ in 0..DEPTH {
        let mut next = Vec::new();
        for dir in &level {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            let mut found: Vec<PathBuf> = entries
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .filter(|e| {
                    let name = e.file_name();
                    let name = name.to_string_lossy();
                    !name.starts_with('.') && !SKIPPED.contains(&name.as_ref())
                })
                .map(|e| e.path())
                .collect();
            found.sort();
            next.extend(found);
        }
        if next.is_empty() || all.len() + next.len() > MOST {
            break;
        }
        all.extend(next.iter().cloned());
        level = next;
    }
    all
}

pub(crate) fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// The line (from 0) where a dependency is named in a manifest.
fn line_of(text: &str, name: &str, quoted: bool) -> usize {
    let wanted = |l: &str| {
        let l = l.trim_start();
        if quoted {
            l.contains(&format!("\"{name}\":")) && !l.starts_with("\"name\"")
        } else {
            l.starts_with(name)
                && l[name.len()..]
                    .trim_start()
                    .starts_with(['=', ' ', '.', '>', '<', '~', '!', '[', ';'])
                || l.ends_with(&format!("dependencies.{name}]"))
                || l.starts_with(&format!("\"{name}"))
        }
    };
    text.lines().position(wanted).unwrap_or(0)
}

// ── Cargo ───────────────────────────────────────────────────────────────

/// The versions in a lock file in the TOML of Poetry or uv: each
/// `[[package]]` with its `name` and `version` (the highest when a name
/// comes several times).
fn toml_lock(path: &Path) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    let Some(table) = read(path).and_then(|t| t.parse::<toml::Table>().ok()) else {
        return map;
    };
    for p in table
        .get("package")
        .and_then(|p| p.as_array())
        .into_iter()
        .flatten()
    {
        let (Some(name), Some(version)) = (
            p.get("name").and_then(|v| v.as_str()),
            p.get("version").and_then(|v| v.as_str()),
        ) else {
            continue;
        };
        let key = normalize(name);
        let newer = map.get(&key).is_none_or(|old| {
            crate::version::Version::parse(version) > crate::version::Version::parse(old)
        });
        if newer {
            map.insert(key, version.to_owned());
        }
    }
    map
}

/// The versions of each crate in a `Cargo.lock`, from the oldest.
fn cargo_lock(path: &Path) -> HashMap<String, Vec<semver::Version>> {
    let mut map: HashMap<String, Vec<semver::Version>> = HashMap::new();
    let table = read(path).and_then(|t| t.parse::<toml::Table>().ok());
    let packages = table.as_ref().and_then(|t| t.get("package")?.as_array());
    for p in packages.into_iter().flatten() {
        let text = |key: &str| p.get(key)?.as_str();
        if let (Some(name), Some(version)) = (
            text("name"),
            text("version").and_then(|v| semver::Version::parse(v).ok()),
        ) {
            map.entry(normalize(name)).or_default().push(version);
        }
    }
    for versions in map.values_mut() {
        versions.sort();
    }
    map
}

/// The members of a Cargo workspace: `crates/*` and plain folders.
fn members(root: &Path, table: &toml::Table) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for m in table
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(|m| m.as_array())
        .into_iter()
        .flatten()
        .filter_map(|m| m.as_str())
    {
        if let Some(dir) = m.strip_suffix("/*") {
            let mut found: Vec<PathBuf> = std::fs::read_dir(root.join(dir))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path().join("Cargo.toml"))
                .filter(|p| p.is_file())
                .collect();
            found.sort();
            out.extend(found);
        } else if !m.contains('*') {
            let p = root.join(m).join("Cargo.toml");
            if p.is_file() {
                out.push(p);
            }
        }
    }
    out
}

fn cargo(root: &Path, out: &mut Vec<Dependency>) {
    let manifest = root.join("Cargo.toml");
    let Some(text) = read(&manifest) else {
        return;
    };
    let Ok(table) = text.parse::<toml::Table>() else {
        return;
    };
    let lock = cargo_lock(&root.join("Cargo.lock"));
    let used = |name: &str, wanted: &str| {
        let versions = lock.get(&normalize(name))?;
        let asked = semver::VersionReq::parse(wanted).ok();
        // A crate may be there in several versions: another one brings the
        // rest. The one used is the highest this manifest accepts.
        let mut fits = versions
            .iter()
            .filter(|v| asked.as_ref().is_some_and(|asked| asked.matches(v)));
        fits.next_back().or(versions.last()).map(|v| v.to_string())
    };
    // `name.workspace = true` takes its version from the workspace.
    let workspace: HashMap<String, String> = table
        .get("workspace")
        .and_then(|w| w.get("dependencies"))
        .and_then(|d| d.as_table())
        .map(|d| {
            d.iter()
                .filter_map(|(k, v)| Some((k.clone(), cargo_req(v)?)))
                .collect()
        })
        .unwrap_or_default();
    let mut files = vec![(manifest, text, table)];
    for m in members(root, &files[0].2) {
        if let Some(t) = read(&m)
            && let Ok(table) = t.parse::<toml::Table>()
        {
            files.push((m, t, table));
        }
    }
    for (path, text, table) in &files {
        let mut sections: Vec<(&toml::Table, bool)> = Vec::new();
        // Then those of one system: `[target.'cfg(windows)'.dependencies]`.
        let targets = table.get("target").and_then(|t| t.as_table());
        let targets = targets.into_iter().flat_map(|t| t.values());
        for of in std::iter::once(table).chain(targets.filter_map(|t| t.as_table())) {
            for (key, dev) in [
                ("dependencies", false),
                ("dev-dependencies", true),
                ("build-dependencies", true),
            ] {
                if let Some(t) = of.get(key).and_then(|d| d.as_table()) {
                    sections.push((t, dev));
                }
            }
        }
        if let Some(t) = table
            .get("workspace")
            .and_then(|w| w.get("dependencies"))
            .and_then(|d| d.as_table())
        {
            sections.push((t, false));
        }
        for (deps, dev) in sections {
            for (key, value) in deps {
                // A crate renamed: `alias = { package = "real" }`.
                let name = value
                    .get("package")
                    .and_then(|p| p.as_str())
                    .unwrap_or(key)
                    .to_owned();
                let inherited = value.get("workspace").and_then(|w| w.as_bool()) == Some(true);
                let wanted = if inherited {
                    workspace.get(key).cloned()
                } else {
                    cargo_req(value)
                };
                // A crate of this project, or from Git: no registry.
                let Some(wanted) = wanted else {
                    continue;
                };
                if inherited && path != &files[0].0 {
                    continue; // Listed once, where the workspace names it.
                }
                out.push(Dependency {
                    ecosystem: Ecosystem::Cargo,
                    resolved: used(&name, &wanted),
                    line: line_of(text, key, false),
                    name,
                    wanted,
                    dev,
                    manifest: path.clone(),
                });
            }
        }
    }
}

/// The version asked for a crate, when it comes from crates.io.
fn cargo_req(value: &toml::Value) -> Option<String> {
    match value {
        toml::Value::String(s) => Some(s.clone()),
        toml::Value::Table(t) => {
            if ["git", "registry", "path"]
                .iter()
                .any(|k| t.contains_key(*k))
            {
                return None;
            }
            t.get("version").and_then(|v| v.as_str()).map(String::from)
        }
        _ => None,
    }
}

// ── npm ─────────────────────────────────────────────────────────────────

fn npm(root: &Path, out: &mut Vec<Dependency>) {
    let manifest = root.join("package.json");
    let Some(text) = read(&manifest) else {
        return;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    let lock: Option<serde_json::Value> =
        read(&root.join("package-lock.json")).and_then(|t| serde_json::from_str(&t).ok());
    let resolved = |name: &str| -> Option<String> {
        let lock = lock.as_ref()?;
        lock.get("packages")
            .and_then(|p| p.get(format!("node_modules/{name}")))
            .or_else(|| lock.get("dependencies").and_then(|d| d.get(name)))
            .and_then(|p| p.get("version"))
            .and_then(|v| v.as_str())
            .map(String::from)
    };
    for (key, dev) in [("dependencies", false), ("devDependencies", true)] {
        let Some(deps) = json.get(key).and_then(|d| d.as_object()) else {
            continue;
        };
        for (name, wanted) in deps {
            let Some(wanted) = wanted.as_str() else {
                continue;
            };
            // Files, links, Git and workspaces: not from the registry.
            if ["file:", "link:", "git", "http", "workspace:", "github:"]
                .iter()
                .any(|p| wanted.starts_with(p))
                || wanted.contains('/') && !wanted.starts_with("npm:")
            {
                continue;
            }
            out.push(Dependency {
                ecosystem: Ecosystem::Npm,
                name: name.clone(),
                wanted: wanted.to_owned(),
                resolved: resolved(name),
                dev,
                manifest: manifest.clone(),
                line: line_of(&text, name, true),
            });
        }
    }
}

// ── Python ──────────────────────────────────────────────────────────────

/// The name of a Python package as the index compares them.
pub(crate) fn normalize(name: &str) -> String {
    name.to_ascii_lowercase().replace(['_', '.'], "-")
}

/// `requests[socks]>=2.31 ; python_version > "3.8"` → (`requests`, `>=2.31`).
pub(crate) fn pep508(spec: &str) -> Option<(String, String)> {
    // What pip-compile and uv write after a version: ` --hash=…`, or a
    // backslash, and the hashes on the next lines.
    let spec = spec.split(" --").next()?.trim_end().trim_end_matches('\\');
    let spec = spec.split(';').next()?.split('#').next()?.trim();
    if spec.is_empty() || spec.starts_with('-') || spec.contains("://") {
        return None;
    }
    let end = spec
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.'))
        .unwrap_or(spec.len());
    let name = &spec[..end];
    if name.is_empty() {
        return None;
    }
    let mut rest = spec[end..].trim();
    if rest.starts_with('[') {
        rest = rest.split_once(']').map_or("", |(_, r)| r).trim();
    }
    let wanted = rest.trim_start_matches('(').trim_end_matches(')').trim();
    Some((name.to_owned(), wanted.to_owned()))
}

/// The version pinned by `==1.2.3`.
fn pinned(wanted: &str) -> Option<String> {
    let v = wanted.strip_prefix("==")?.trim();
    (!v.contains(['*', ','])).then(|| v.to_owned())
}

/// The packages uv takes from elsewhere than the index: a folder of the
/// project, a repository.
fn uv_elsewhere(table: &toml::Table) -> Vec<String> {
    let sources = table
        .get("tool")
        .and_then(|t| t.get("uv"))
        .and_then(|u| u.get("sources"))
        .and_then(|s| s.as_table());
    let elsewhere = |v: &toml::Value| {
        ["path", "workspace", "git", "url"]
            .iter()
            .any(|key| v.get(key).is_some())
    };
    sources
        .into_iter()
        .flatten()
        .filter(|(_, v)| elsewhere(v))
        .map(|(name, _)| normalize(name))
        .collect()
}

/// Whether the folder `path` is one that `pattern` names, both cut at each
/// `/`: `*` and `?` stay in one name, `**` is any number of folders.
fn is_named(pattern: &[&str], path: &[&str]) -> bool {
    fn name(pattern: &[char], text: &[char]) -> bool {
        match pattern.split_first() {
            None => text.is_empty(),
            Some(('*', rest)) => (0..=text.len()).any(|at| name(rest, &text[at..])),
            Some((c, rest)) => text
                .split_first()
                .is_some_and(|(t, after)| (*c == '?' || c == t) && name(rest, after)),
        }
    }
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", rest)) => (0..=path.len()).any(|at| is_named(rest, &path[at..])),
        Some((first, rest)) => path.split_first().is_some_and(|(folder, after)| {
            let chars = |text: &str| text.chars().collect::<Vec<_>>();
            name(&chars(first), &chars(folder)) && is_named(rest, after)
        }),
    }
}

/// The root, above `dir` and inside `top`, of the uv workspace that `dir` is
/// a member of: its members share its lock file. As uv does, only the nearest
/// workspace is looked at.
fn uv_workspace(dir: &Path, top: &Path) -> Option<PathBuf> {
    let above = dir.ancestors().skip(1);
    for root in above.take_while(|root| root.starts_with(top)) {
        let table = read(&root.join("pyproject.toml")).and_then(|t| t.parse::<toml::Table>().ok());
        let Some(table) = table else {
            continue;
        };
        let uv = table.get("tool").and_then(|tool| tool.get("uv"));
        let Some(workspace) = uv.and_then(|uv| uv.get("workspace")) else {
            continue;
        };
        let inside = dir.strip_prefix(root).ok()?;
        let inside: Vec<_> = inside.iter().map(|part| part.to_string_lossy()).collect();
        let inside: Vec<&str> = inside.iter().map(|part| part.as_ref()).collect();
        let names = |key: &str| {
            let patterns = workspace.get(key).and_then(|list| list.as_array());
            let mut patterns = patterns.into_iter().flatten().filter_map(|p| p.as_str());
            patterns.any(|pattern| {
                let parts = pattern.split('/').filter(|part| !matches!(*part, "" | "."));
                is_named(&parts.collect::<Vec<_>>(), &inside)
            })
        };
        return (names("members") && !names("exclude")).then(|| root.to_path_buf());
    }
    None
}

/// Reads the manifests of `root`, a folder of the project in `top`.
fn python(root: &Path, top: &Path, out: &mut Vec<Dependency>) {
    let mut lock = toml_lock(&root.join("poetry.lock"));
    let own = root.join("uv.lock");
    lock.extend(toml_lock(&own));
    // Of `pyproject.toml` alone: uv does not look at the other files.
    let shared = match uv_workspace(root, top) {
        Some(above) if !own.is_file() => toml_lock(&above.join("uv.lock")),
        _ => HashMap::new(),
    };
    let in_workspace = root.join("pyproject.toml");
    let mut push = |name: String, wanted: String, dev: bool, manifest: &Path, text: &str| {
        let above = shared.get(&normalize(&name));
        let resolved = lock
            .get(&normalize(&name))
            .or(above.filter(|_| manifest == in_workspace))
            .cloned()
            .or_else(|| pinned(&wanted));
        out.push(Dependency {
            ecosystem: Ecosystem::PyPI,
            line: line_of(text, &name, false),
            name,
            wanted: if wanted.is_empty() {
                "*".into()
            } else {
                wanted
            },
            resolved,
            dev,
            manifest: manifest.to_path_buf(),
        });
    };
    for (file, dev) in [
        ("requirements.txt", false),
        ("requirements-dev.txt", true),
        ("dev-requirements.txt", true),
    ] {
        let path = root.join(file);
        if let Some(text) = read(&path) {
            for line in text.lines() {
                if let Some((name, wanted)) = pep508(line) {
                    push(name, wanted, dev, &path, &text);
                }
            }
        }
    }
    let path = root.join("pyproject.toml");
    let Some(text) = read(&path) else {
        return;
    };
    let Ok(table) = text.parse::<toml::Table>() else {
        return;
    };
    let project = table.get("project");
    let lists = project
        .and_then(|p| p.get("dependencies"))
        .and_then(|d| d.as_array())
        .map(|a| (a, false))
        .into_iter()
        .chain(
            project
                .and_then(|p| p.get("optional-dependencies"))
                .and_then(|o| o.as_table())
                .into_iter()
                .flat_map(|t| t.values())
                .filter_map(|v| v.as_array())
                .map(|a| (a, true)),
        )
        .chain(
            table
                .get("dependency-groups")
                .and_then(|o| o.as_table())
                .into_iter()
                .flat_map(|t| t.values())
                .filter_map(|v| v.as_array())
                .map(|a| (a, true)),
        );
    let elsewhere = uv_elsewhere(&table);
    for (list, dev) in lists {
        for spec in list.iter().filter_map(|s| s.as_str()) {
            if let Some((name, wanted)) = pep508(spec)
                && !elsewhere.contains(&normalize(&name))
            {
                push(name, wanted, dev, &path, &text);
            }
        }
    }
    // Poetry: `[tool.poetry.dependencies]` and its groups.
    let poetry = table.get("tool").and_then(|t| t.get("poetry"));
    let mut tables: Vec<(&toml::Table, bool)> = Vec::new();
    if let Some(t) = poetry
        .and_then(|p| p.get("dependencies"))
        .and_then(|d| d.as_table())
    {
        tables.push((t, false));
    }
    for group in poetry
        .and_then(|p| p.get("group"))
        .and_then(|g| g.as_table())
        .into_iter()
        .flat_map(|g| g.values())
    {
        if let Some(t) = group.get("dependencies").and_then(|d| d.as_table()) {
            tables.push((t, true));
        }
    }
    for (deps, dev) in tables {
        for (name, value) in deps {
            if name == "python" {
                continue;
            }
            let wanted = match value {
                toml::Value::String(s) => s.clone(),
                toml::Value::Table(t) if !t.contains_key("path") && !t.contains_key("git") => t
                    .get("version")
                    .and_then(|v| v.as_str())
                    .unwrap_or("*")
                    .to_owned(),
                _ => continue,
            };
            push(name.clone(), wanted, dev, &path, &text);
        }
    }
}

// ── Go ──────────────────────────────────────────────────────────────────

/// The modules a `go.mod` replaces by a folder: `replace a => ../a`, alone
/// or in a block. They are the person's own, not those of the proxy.
fn go_local(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|line| line.split("//").next()?.split_once("=>"))
        .filter(|(_, target)| {
            let target = target.trim().trim_matches('"');
            target.starts_with("./") || target.starts_with("../") || Path::new(target).is_absolute()
        })
        .filter_map(|(module, _)| {
            let module = module.trim();
            let module = module.strip_prefix("replace ").unwrap_or(module);
            module.split_whitespace().next()
        })
        .collect()
}

/// The modules a `go.mod` asks of the proxy: name, version, line, and
/// whether another one brings it.
pub(crate) fn go_modules(text: &str) -> Vec<(&str, &str, usize, bool)> {
    let mut out = Vec::new();
    let local = go_local(text);
    let mut block = false;
    for (i, whole) in text.lines().enumerate() {
        let line = whole.split("//").next().unwrap_or_default().trim();
        let entry = if block {
            if line == ")" {
                block = false;
                continue;
            }
            line
        } else if line == "require (" {
            block = true;
            continue;
        } else if let Some(rest) = line.strip_prefix("require ") {
            rest.trim()
        } else {
            continue;
        };
        let mut parts = entry.split_whitespace();
        let (Some(module), Some(version)) = (parts.next(), parts.next()) else {
            continue;
        };
        if !local.contains(&module) {
            out.push((module, version, i, whole.contains("// indirect")));
        }
    }
    out
}

fn go(root: &Path, out: &mut Vec<Dependency>) {
    let manifest = root.join("go.mod");
    let Some(text) = read(&manifest) else {
        return;
    };
    for (module, version, line, indirect) in go_modules(&text) {
        if !indirect {
            out.push(Dependency {
                ecosystem: Ecosystem::Go,
                name: module.to_owned(),
                wanted: version.to_owned(),
                resolved: Some(version.to_owned()),
                dev: false,
                manifest: manifest.clone(),
                line,
            });
        }
    }
}

// ── Rythme ──────────────────────────────────────────────────────────────

/// What `rythme.toml` takes from the registry or from Git; not from a
/// folder, which is the person's own. `rythme.lock` says the version used,
/// or the tag or the commit of Git.
fn rythme(root: &Path, out: &mut Vec<Dependency>) {
    let manifest = root.join("rythme.toml");
    let Some(text) = read(&manifest) else {
        return;
    };
    let Ok(table) = text.parse::<toml::Table>() else {
        return;
    };
    let lock = read(&root.join("rythme.lock")).and_then(|t| t.parse::<toml::Table>().ok());
    let locked = |name: &str| {
        let packages = lock.as_ref()?.get("package")?.as_array()?;
        let text = |p: &toml::Value, key: &str| Some(p.get(key)?.as_str()?.to_owned());
        let package = packages
            .iter()
            .find(|p| text(p, "name").as_deref() == Some(name))?;
        ["version", "tag", "commit"]
            .iter()
            .find_map(|key| text(package, key))
    };
    let deps = table.get("dependencies").and_then(|d| d.as_table());
    for (name, value) in deps.into_iter().flatten() {
        let Some(wanted) = ["version", "tag", "commit"]
            .iter()
            .find_map(|key| value.get(*key)?.as_str())
        else {
            continue;
        };
        out.push(Dependency {
            ecosystem: Ecosystem::Rythme,
            line: line_of(&text, name, false),
            name: name.clone(),
            wanted: wanted.to_owned(),
            resolved: locked(name),
            dev: false,
            manifest: manifest.clone(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-deps-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn find<'a>(deps: &'a [Dependency], name: &str) -> &'a Dependency {
        deps.iter()
            .find(|d| d.name == name)
            .unwrap_or_else(|| panic!("{name} in {deps:?}"))
    }

    /// Another crate brings a newer `rand`: the one the project uses is
    /// still the one it asks.
    #[test]
    fn of_two_versions_of_a_crate_the_one_asked_is_the_one_used() {
        let root = temp("cargo-two");
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"shop\"\n[dependencies]\nrand = \"0.8\"\nmine = { path = \"mine\", version = \"1\" }\n",
        )
        .unwrap();
        std::fs::write(
            root.join("Cargo.lock"),
            "[[package]]\nname = \"rand\"\nversion = \"0.8.4\"\n\n[[package]]\nname = \"rand\"\nversion = \"0.9.1\"\n\n[[package]]\nname = \"mine\"\nversion = \"1.0.0\"\n",
        )
        .unwrap();
        let deps = scan(&root);
        assert_eq!(
            deps.len(),
            1,
            "a crate of the project is not one of its dependencies"
        );
        assert_eq!(deps[0].resolved.as_deref(), Some("0.8.4"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reads_a_cargo_workspace_and_its_lock() {
        let root = temp("cargo");
        std::fs::create_dir_all(root.join("crates/app")).unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\nserde = { version = \"1.0\", features = [\"derive\"] }\nlocal = { path = \"crates/local\" }\n",
        )
        .unwrap();
        std::fs::write(
            root.join("crates/app/Cargo.toml"),
            "[package]\nname = \"app\"\n\n[dependencies]\nserde.workspace = true\nregex = \"1.10\"\nmine = { git = \"https://example.com/mine\" }\nrenamed = { package = \"toml\", version = \"0.8\" }\n\n[dev-dependencies]\nproptest = \"1\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("Cargo.lock"),
            "version = 4\n\n[[package]]\nname = \"regex\"\nversion = \"1.10.6\"\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.200\"\n\n[[package]]\nname = \"toml\"\nversion = \"0.5.11\"\n\n[[package]]\nname = \"toml\"\nversion = \"0.8.19\"\n",
        )
        .unwrap();
        let deps = scan(&root);
        let names: Vec<&str> = deps.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["serde", "regex", "toml", "proptest"], "{deps:?}");
        let serde = find(&deps, "serde");
        assert_eq!(serde.wanted, "1.0");
        assert_eq!(serde.resolved.as_deref(), Some("1.0.200"));
        assert_eq!(serde.line, 4);
        assert!(
            serde.manifest.ends_with("Cargo.toml") && !serde.manifest.ends_with("app/Cargo.toml")
        );
        let regex = find(&deps, "regex");
        assert_eq!(regex.line, 5);
        assert!(regex.manifest.ends_with("crates/app/Cargo.toml"));
        assert_eq!(find(&deps, "toml").resolved.as_deref(), Some("0.8.19"));
        assert!(find(&deps, "proptest").dev);
        assert!(find(&deps, "proptest").resolved.is_none());
    }

    #[test]
    fn reads_what_a_crate_uses_on_one_system_only() {
        let root = temp("target");
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"app\"\n\n[target.'cfg(windows)'.dependencies]\nwindows = \"0.61\"\n\n[target.x86_64-unknown-linux-gnu.dev-dependencies]\nnix = \"0.30\"\n",
        )
        .unwrap();
        let deps = scan(&root);
        let windows = find(&deps, "windows");
        assert_eq!((windows.wanted.as_str(), windows.line), ("0.61", 4));
        assert!(!windows.dev && find(&deps, "nix").dev);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn reads_the_packages_of_rythme() {
        let root = temp("rythme");
        std::fs::write(
            root.join("rythme.toml"),
            "name = \"shop\"\nversion = \"0.1.0\"\n\n[dependencies]\nplot = { version = \"^1.2.0\" }\nmathlib = { git = \"https://example.com/mathlib\", tag = \"v1.0.0\" }\ntools = { path = \"../tools\" }\nnew = { version = \"~0.3.1\" }\n",
        )
        .unwrap();
        std::fs::write(
            root.join("rythme.lock"),
            "[[package]]\nname = \"plot\"\nversion = \"1.2.5\"\nregistry = \"https://example.com\"\nchecksum = \"ab\"\n\n[[package]]\nname = \"mathlib\"\ngit = \"https://example.com/mathlib\"\ntag = \"v1.0.0\"\ncommit = \"0123abcd\"\n",
        )
        .unwrap();
        let deps = scan(&root);
        let all: Vec<_> = deps
            .iter()
            .map(|d| (&*d.name, &*d.wanted, d.resolved.as_deref(), d.line))
            .collect();
        // The one of a folder is the person's own.
        assert_eq!(
            all,
            [
                ("mathlib", "v1.0.0", Some("v1.0.0"), 5),
                ("new", "~0.3.1", None, 7),
                ("plot", "^1.2.0", Some("1.2.5"), 4),
            ]
        );
        assert!(deps.iter().all(|d| !d.ecosystem.is_checked()));
        assert_eq!(crate::sbom::purl(&deps[2]), "pkg:generic/plot@1.2.5");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn reads_the_manifests_of_the_folders_too() {
        let root = temp("folders");
        std::fs::create_dir_all(root.join("web/node_modules/left-pad")).unwrap();
        std::fs::create_dir_all(root.join("api")).unwrap();
        std::fs::write(
            root.join("web/package.json"),
            "{\n  \"dependencies\": {\n    \"lodash\": \"^4.17.20\"\n  }\n}\n",
        )
        .unwrap();
        // Downloaded by npm: not a manifest of the project.
        std::fs::write(
            root.join("web/node_modules/left-pad/package.json"),
            "{\"dependencies\": {\"nothing\": \"1.0.0\"}}",
        )
        .unwrap();
        std::fs::write(root.join("api/requirements.txt"), "flask==3.0.0\n").unwrap();
        let deps = scan(&root);
        let names: Vec<&str> = deps.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["flask", "lodash"], "{deps:?}");
        assert!(find(&deps, "lodash").manifest.ends_with("web/package.json"));
    }

    #[test]
    fn reads_npm_python_and_go() {
        let root = temp("others");
        std::fs::write(
            root.join("package.json"),
            r#"{
  "name": "site",
  "dependencies": { "react": "^18.2.0", "local": "file:../local", "lib": "github:me/lib" },
  "devDependencies": { "vite": "~5.0.0" }
}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("package-lock.json"),
            r#"{ "packages": { "node_modules/react": { "version": "18.3.1" } } }"#,
        )
        .unwrap();
        std::fs::write(
            root.join("requirements.txt"),
            "# web\nrequests[socks]==2.31.0 ; python_version > \"3.8\"\nflask>=2\n-r other.txt\n\nDjango_Rest.framework\n",
        )
        .unwrap();
        std::fs::write(
            root.join("pyproject.toml"),
            "[project]\nname = \"x\"\ndependencies = [\"httpx>=0.27\"]\n\n[project.optional-dependencies]\ntest = [\"pytest==8.0.0\"]\n",
        )
        .unwrap();
        std::fs::write(
            root.join("go.mod"),
            "module example.com/app\n\ngo 1.22\n\nrequire github.com/spf13/cobra v1.8.0\n\nrequire (\n\tgolang.org/x/text v0.14.0\n\tgithub.com/inconshreveable/mousetrap v1.1.0 // indirect\n)\n",
        )
        .unwrap();
        let deps = scan(&root);
        let react = find(&deps, "react");
        assert_eq!(
            (react.wanted.as_str(), react.resolved.as_deref(), react.line),
            ("^18.2.0", Some("18.3.1"), 2)
        );
        assert!(find(&deps, "vite").dev);
        assert!(!deps.iter().any(|d| d.name == "local" || d.name == "lib"));
        let requests = find(&deps, "requests");
        assert_eq!(requests.wanted, "==2.31.0");
        assert_eq!(requests.resolved.as_deref(), Some("2.31.0"));
        assert_eq!(requests.line, 1);
        assert_eq!(find(&deps, "flask").wanted, ">=2");
        assert_eq!(find(&deps, "Django_Rest.framework").wanted, "*");
        assert_eq!(find(&deps, "httpx").wanted, ">=0.27");
        assert!(find(&deps, "pytest").dev);
        let cobra = find(&deps, "github.com/spf13/cobra");
        assert_eq!((cobra.resolved.as_deref(), cobra.line), (Some("v1.8.0"), 4));
        assert_eq!(find(&deps, "golang.org/x/text").line, 7);
        assert!(
            !deps.iter().any(|d| d.name.contains("mousetrap")),
            "indirect"
        );
        assert_eq!(normalize("Django_Rest.framework"), "django-rest-framework");
    }

    /// Nothing is asked online about the packages of the person themself,
    /// and the version really used is read where the tools write it.
    #[test]
    fn what_a_project_takes_from_itself_is_left_out_in_python_and_go() {
        let root = temp("own");
        std::fs::create_dir_all(root.join("packages/cart")).unwrap();
        std::fs::write(
            root.join("requirements.txt"),
            "requests==2.31.0 \\\n    --hash=sha256:aaaa \\\n    --hash=sha256:bbbb\nflask==3.0.0 --hash=sha256:cccc\n",
        )
        .unwrap();
        std::fs::write(
            root.join("packages/cart/pyproject.toml"),
            "[project]\nname = \"cart\"\ndependencies = [\"httpx>=0.27\", \"shop_price\", \"tools\"]\n\n[tool.uv.sources]\nshop-price = { workspace = true }\ntools = { index = \"mirror\" }\n",
        )
        .unwrap();
        std::fs::write(
            root.join("pyproject.toml"),
            "[tool.uv.workspace]\nmembers = [\"packages/*\"]\n",
        )
        .unwrap();
        std::fs::write(
            root.join("uv.lock"),
            "version = 1\n\n[[package]]\nname = \"httpx\"\nversion = \"0.28.1\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("go.mod"),
            "module example.com/shop\n\nrequire (\n\texample.com/price v0.0.0\n\texample.com/stock v0.0.0\n\tgolang.org/x/text v0.14.0\n\texample.com/fork v1.0.0\n)\n\nreplace example.com/price => ./price // ours\n\nreplace (\n\texample.com/stock v0.0.0 => ../stock\n\texample.com/fork => example.com/nora/fork v1.0.1\n)\n",
        )
        .unwrap();
        let deps = scan(&root);
        let names: Vec<&str> = deps.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "requests",
                "flask",
                "golang.org/x/text",
                "example.com/fork",
                "httpx",
                "tools"
            ]
        );
        let requests = find(&deps, "requests");
        assert_eq!(requests.wanted, "==2.31.0");
        assert_eq!(requests.resolved.as_deref(), Some("2.31.0"));
        assert_eq!(find(&deps, "flask").resolved.as_deref(), Some("3.0.0"));
        assert_eq!(find(&deps, "httpx").resolved.as_deref(), Some("0.28.1"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The lock file of the root is that of the members of its workspace, and
    /// of nothing else below: another version there may have known flaws.
    #[test]
    fn a_lock_file_is_only_read_for_what_it_locks() {
        let root = temp("locks");
        let write = |file: &str, text: &str| {
            let file = root.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        let lock = |version: &str| {
            format!("version = 1\n\n[[package]]\nname = \"sphinx\"\nversion = \"{version}\"\n")
        };
        let manifest = "[project]\nname = \"x\"\ndependencies = [\"sphinx>=5\"]\n";
        write(
            "pyproject.toml",
            "[tool.uv.workspace]\nmembers = [\"libs/**\", \"./app-?\"]\nexclude = [\"libs/old\"]\n",
        );
        write("uv.lock", &lock("7.4.0"));
        write("docs/requirements.txt", "sphinx==5.0.0\n");
        for folder in ["app-1", "libs/a/b", "libs/old", "service", "libs/own"] {
            write(&format!("{folder}/pyproject.toml"), manifest);
        }
        write("libs/a/b/requirements.txt", "sphinx==5.1.0\n");
        write("libs/own/uv.lock", &lock("6.0.0"));
        let deps = scan(&root);
        let of = |file: &str| {
            let file = root.join(file);
            let found = deps.iter().find(|d| d.manifest == file);
            found.unwrap_or_else(|| panic!("{file:?}")).resolved.clone()
        };
        assert_eq!(of("docs/requirements.txt").as_deref(), Some("5.0.0"));
        assert_eq!(of("app-1/pyproject.toml").as_deref(), Some("7.4.0"));
        assert_eq!(of("libs/a/b/pyproject.toml").as_deref(), Some("7.4.0"));
        assert_eq!(of("libs/a/b/requirements.txt").as_deref(), Some("5.1.0"));
        assert_eq!(of("libs/own/pyproject.toml").as_deref(), Some("6.0.0"));
        assert_eq!(of("libs/old/pyproject.toml"), None);
        assert_eq!(of("service/pyproject.toml"), None);
        // Poetry has no workspace.
        std::fs::remove_file(root.join("uv.lock")).unwrap();
        write("poetry.lock", &lock("7.4.0"));
        let deps = scan(&root);
        let sphinx = |file: &str| {
            let file = root.join(file);
            deps.iter().find(|d| d.manifest == file).unwrap()
        };
        let docs = sphinx("docs/requirements.txt");
        assert_eq!(docs.resolved.as_deref(), Some("5.0.0"));
        assert_eq!(sphinx("app-1/pyproject.toml").resolved, None);
        let _ = std::fs::remove_dir_all(&root);
    }
}
