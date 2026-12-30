//! The tasks of a project: what it already knows how to do (build, test,
//! run…), read from its own files, and those the user writes in
//! `.vyron/tasks.toml`. VYRON runs them in the terminal.
//!
//! What the project is made of is told by [`made_of`]: each of its tools has
//! its tasks here, for the open project and for those inside it. Last, the
//! scripts of a shell at the root and in `scripts`.

use crate::made_of;
pub use crate::made_of::{Manager, Source, files};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use vyron_core::process::is_for_windows;
use vyron_core::{Language, script};

mod more;
mod presets;
mod profile;

pub use profile::has_release;

/// The file of the user's own tasks, from the root of a project.
pub const USER_FILE: &str = ".vyron/tasks.toml";

/// The most tasks read from one file.
const MAX_PER_FILE: usize = 60;

/// The most scripts offered: the list is that of the whole project.
const MAX_SCRIPTS: usize = 20;

/// What a task is for: the build and test tasks have their own command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    /// Builds the project: Mod+Shift+B.
    Build,
    /// Runs its tests.
    Test,
    /// Starts the program.
    Run,
    /// Anything else.
    #[default]
    Other,
}

/// Something the project knows how to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// Its name: `build`, `test`, or that of a script, a target, a recipe.
    pub name: String,
    /// What must succeed before, one after the other.
    pub first: Vec<String>,
    /// What is typed in the terminal.
    pub command: String,
    /// The folder of the project inside that has it, from the root; empty for
    /// the root itself.
    pub folder: PathBuf,
    /// Where it comes from.
    pub source: Source,
    /// What it is for.
    pub group: Group,
}

impl Task {
    fn new(source: Source, group: Group, name: &str, command: String) -> Task {
        Task {
            name: name.to_owned(),
            first: Vec::new(),
            command,
            folder: PathBuf::new(),
            source,
            group,
        }
    }

    /// With what must succeed before.
    fn after(mut self, first: &[&str]) -> Task {
        self.first = first.iter().map(|c| (*c).to_owned()).collect();
        self
    }

    /// How it is shown: `cargo: build`, `cargo: build (services/api)` in a
    /// project inside, or the name alone for the tasks of the user.
    pub fn title(&self) -> String {
        let mut title = match self.source.label() {
            Some(label) => format!("{label}: {}", self.name),
            None => self.name.clone(),
        };
        if let Some(place) = self.place() {
            title += &format!(" ({place})");
        }
        title
    }

    /// The folder of its project, when it is one inside, with `/`.
    pub fn place(&self) -> Option<String> {
        let folder = self.folder.to_string_lossy().replace('\\', "/");
        (!folder.is_empty()).then_some(folder)
    }

    /// All it runs, one after the other, in its folder.
    pub fn commands(&self) -> impl Iterator<Item = &str> {
        self.first.iter().chain([&self.command]).map(String::as_str)
    }

    /// The line that does it all from the root of the project, for `sh` and
    /// for the `cmd` of Windows. A terminal has a folder and a shell of its
    /// own: see [`Task::commands`].
    pub fn line(&self) -> String {
        let go = self.place().map(|p| format!("cd {}", script::quote(&p)));
        let all: Vec<&str> = go.as_deref().into_iter().chain(self.commands()).collect();
        all.join(" && ")
    }
}

/// The tasks of a project, those of the user first, then those of the projects
/// inside it, and what could not be read in `.vyron/tasks.toml`.
pub fn detect(root: &Path) -> (Vec<Task>, Option<String>) {
    let mut tasks = Vec::new();
    let mut problem = None;
    for part in made_of::parts(root) {
        let folder = root.join(&part.folder);
        for tool in &part.tools {
            let mut found = match tasks_of(&folder, root, *tool) {
                Ok(found) => found,
                Err(e) => {
                    let place = part.folder.join(USER_FILE);
                    problem.get_or_insert(format!("{}: {e}", place.display()));
                    continue;
                }
            };
            for task in &mut found {
                task.folder.clone_from(&part.folder);
            }
            tasks.append(&mut found);
        }
    }
    (tasks, problem)
}

/// The tasks of one tool in the folder of a project.
pub fn of_tool(folder: &Path, tool: Source) -> Vec<Task> {
    tasks_of(folder, folder, tool).unwrap_or_default()
}

/// What a tool does in the folder of a project, open (`root`) or inside.
fn tasks_of(folder: &Path, root: &Path, tool: Source) -> Result<Vec<Task>, String> {
    let read = |tool| {
        made_of::manifest(folder, tool)
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default()
    };
    Ok(match tool {
        Source::User => user_tasks(folder)?,
        Source::Cargo => cargo(),
        Source::Npm(manager) => npm(folder, manager),
        Source::Make => make(&read(tool)),
        Source::Just => just(&read(tool)),
        Source::Go => go(folder),
        Source::Python => python(folder, root),
        Source::Rythme => rythme(),
        Source::Facile => facile(),
        Source::CMake => more::cmake(folder),
        Source::Maven => more::maven(folder),
        Source::Gradle => more::gradle(folder),
        Source::DotNet => more::dotnet(folder),
        Source::Composer => more::composer(folder),
        Source::Ruby => more::ruby(folder),
        Source::Swift => more::swift(folder),
        Source::Dart => more::dart(folder),
        Source::Mix => more::mix(folder),
        Source::Zig => more::zig(folder),
        Source::Shell => shell(folder),
    })
}

/// The task of a group to run first: that of the user, then the one the
/// project names after the group (`build`, `test`), then the first one. The
/// open project goes before those inside it.
pub fn default_for(tasks: &[Task], group: Group) -> Option<&Task> {
    default_in(tasks, group, Path::new(""))
}

/// The task of a group to run first in one project, by its folder.
fn default_in<'a>(tasks: &'a [Task], group: Group, folder: &Path) -> Option<&'a Task> {
    let of_group = || (tasks.iter()).filter(|t| t.group == group && t.folder == folder);
    of_group()
        .find(|t| t.source == Source::User)
        .or_else(|| {
            let name = match group {
                Group::Build => "build",
                Group::Test => "test",
                Group::Run => "run",
                Group::Other => "",
            };
            of_group().find(|t| t.name == name)
        })
        .or_else(|| of_group().next())
}

/// Which task of a group to run, when the person says only which group.
#[derive(Debug, PartialEq, Eq)]
pub enum Likely<'a> {
    /// This one.
    One(&'a Task),
    /// Several projects inside have one: the person says which.
    Several,
    /// No project has any.
    None,
}

/// The task of a group to run first: that of the open project, else that of
/// the project that holds the file being written (from the root), else that
/// of the only project inside that has one.
pub fn default_near<'a>(tasks: &'a [Task], group: Group, file: Option<&Path>) -> Likely<'a> {
    let mut folders: Vec<&Path> = Vec::new();
    for task in tasks.iter().filter(|t| t.group == group) {
        if !folders.contains(&task.folder.as_path()) {
            folders.push(&task.folder);
        }
    }
    let holds = |folder: &&&Path| file.is_some_and(|file| file.starts_with(folder));
    let root = folders.iter().find(|f| f.as_os_str().is_empty());
    let near = || (folders.iter().filter(holds)).max_by_key(|f| f.components().count());
    let chosen = match (root.or_else(near), folders.as_slice()) {
        (Some(folder), _) | (None, [folder]) => folder,
        (None, []) => return Likely::None,
        (None, _) => return Likely::Several,
    };
    default_in(tasks, group, chosen).map_or(Likely::None, Likely::One)
}

// ── Each kind of project ────────────────────────────────────────────────

#[derive(Deserialize)]
struct UserFile {
    #[serde(default)]
    task: Vec<UserTask>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UserTask {
    name: String,
    command: String,
    #[serde(default)]
    group: Group,
}

/// The tasks of `.vyron/tasks.toml`:
///
/// ```toml
/// [[task]]
/// name = "Serve"
/// command = "cargo run -p server"
/// group = "run"   # build, test, run or other
/// ```
fn user_tasks(root: &Path) -> Result<Vec<Task>, String> {
    let path = root.join(USER_FILE);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(Vec::new());
    };
    let file: UserFile = toml::from_str(&text).map_err(|e| e.to_string())?;
    Ok(file
        .task
        .into_iter()
        .filter(|t| !t.name.trim().is_empty() && !t.command.trim().is_empty())
        .take(MAX_PER_FILE)
        .map(|t| Task::new(Source::User, t.group, t.name.trim(), t.command))
        .collect())
}

fn cargo() -> Vec<Task> {
    let c = |group, name: &str, command: &str| {
        Task::new(Source::Cargo, group, name, command.to_owned())
    };
    vec![
        c(Group::Build, "build", "cargo build"),
        c(Group::Build, "build --release", "cargo build --release"),
        c(Group::Build, "check", "cargo check"),
        c(Group::Test, "test", "cargo test"),
        c(Group::Run, "run", "cargo run"),
        c(Group::Other, "clippy", "cargo clippy"),
        c(Group::Other, "fmt", "cargo fmt"),
    ]
}

#[derive(Deserialize)]
struct Package {
    #[serde(default)]
    scripts: serde_json::Map<String, serde_json::Value>,
}

/// The scripts of `package.json`, in their order.
fn npm(folder: &Path, manager: Manager) -> Vec<Task> {
    let text = std::fs::read_to_string(folder.join("package.json")).unwrap_or_default();
    let Ok(package) = serde_json::from_str::<Package>(&text) else {
        return Vec::new();
    };
    package
        .scripts
        .keys()
        .take(MAX_PER_FILE)
        .map(|name| {
            let group = match name.as_str() {
                "build" | "compile" => Group::Build,
                "test" | "check" => Group::Test,
                "start" | "dev" | "serve" | "preview" => Group::Run,
                _ => Group::Other,
            };
            let command = format!("{} run {}", manager.program(), quote(name));
            Task::new(Source::Npm(manager), group, name, command)
        })
        .collect()
}

/// The group a target or a recipe belongs to, after its name.
fn group_of(name: &str) -> Group {
    match name {
        "build" | "all" | "compile" => Group::Build,
        "test" | "tests" | "check" => Group::Test,
        "run" | "start" | "serve" | "dev" => Group::Run,
        _ => Group::Other,
    }
}

/// The targets of a Makefile that can be asked for by name: not the special
/// ones (`.PHONY`), not the patterns (`%.o`), not the variables.
fn make(text: &str) -> Vec<Task> {
    let mut seen = Vec::new();
    for line in text.lines() {
        if line.starts_with(['\t', ' ', '#', '.']) {
            continue;
        }
        let Some(colon) = line.find(':') else {
            continue;
        };
        if line[colon..].starts_with(":=") || line[..colon].contains('=') {
            continue;
        }
        for name in line[..colon].split_whitespace() {
            let plain = name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/'));
            if plain && !seen.iter().any(|s: &String| s == name) {
                seen.push(name.to_owned());
            }
        }
        if seen.len() >= MAX_PER_FILE {
            break;
        }
    }
    seen.iter()
        .map(|name| Task::new(Source::Make, group_of(name), name, format!("make {name}")))
        .collect()
}

/// The recipes of a justfile: a name at the start of a line, its arguments,
/// then a colon; not the settings, the aliases, the imports, the variables.
fn just(text: &str) -> Vec<Task> {
    let mut seen: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.starts_with([' ', '\t', '#', '[']) {
            continue;
        }
        let Some(colon) = line.find(':') else {
            continue;
        };
        if line[colon..].starts_with(":=") {
            continue;
        }
        let head = line[..colon].trim_start_matches('@');
        let Some(name) = head.split_whitespace().next() else {
            continue;
        };
        let keyword = matches!(
            name,
            "set" | "alias" | "export" | "import" | "mod" | "unexport"
        );
        let plain = name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
        if !keyword && plain && !seen.iter().any(|s| s == name) {
            seen.push(name.to_owned());
        }
        if seen.len() >= MAX_PER_FILE {
            break;
        }
    }
    seen.iter()
        .map(|name| Task::new(Source::Just, group_of(name), name, format!("just {name}")))
        .collect()
}

fn go(root: &Path) -> Vec<Task> {
    let g =
        |group, name: &str, command: &str| Task::new(Source::Go, group, name, command.to_owned());
    let mut tasks = vec![
        g(Group::Build, "build", "go build ./..."),
        g(Group::Test, "test", "go test ./..."),
    ];
    if is_go_program(root) {
        tasks.push(g(Group::Run, "run", "go run ."));
    }
    // The usual place of the programs of a module that has several.
    let mut names: Vec<String> = std::fs::read_dir(root.join("cmd"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| is_go_program(&e.path()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for name in names.iter().take(MAX_PER_FILE) {
        let command = format!("go run {}", quote(&format!("./cmd/{name}")));
        tasks.push(g(Group::Run, &format!("run {name}"), &command));
    }
    tasks.push(g(Group::Other, "vet", "go vet ./..."));
    tasks.push(g(Group::Other, "fmt", "go fmt ./..."));
    tasks
}

/// Whether a folder holds a program in Go: a file of its `package main`.
fn is_go_program(dir: &Path) -> bool {
    use vyron_core::go;
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "go"))
            .filter(|p| !p.to_string_lossy().ends_with("_test.go"))
            .any(|p| go::package(&go::head(&p)) == Some(("main", false)))
    })
}

/// What a Python project does with the Python of its environment: its tests,
/// and its program when its name says it is one. The environment may be that
/// of the whole project.
fn python(folder: &Path, top: &Path) -> Vec<Task> {
    use vyron_core::python::{self, Tests};
    use vyron_core::ruff;
    let own = python::command_in(folder, top);
    let p = |group, name: &str, line: &str| {
        Task::new(Source::Python, group, name, format!("{own} {line}"))
    };
    let mut tasks = Vec::new();
    match python::tests_of(folder) {
        (Tests::Unittest, tests) => {
            let words = python::unittest_words(folder, tests, None, None);
            tasks.push(p(Group::Test, "test", &words.join(" ")));
        }
        (Tests::Pytest, _) if python::is_tested(folder) => {
            tasks.push(p(Group::Test, "test", "-m pytest"));
        }
        _ => {}
    }
    // Django writes this one.
    if folder.join("manage.py").is_file() {
        tasks.push(p(Group::Run, "run", "manage.py runserver"));
    } else if folder.join("main.py").is_file() {
        tasks.push(p(Group::Run, "run", "main.py"));
    }
    if ruff::is_asked_for(folder) {
        let ruff = ruff::command_for(folder);
        let r = |name: &str, line: &str| {
            Task::new(Source::Python, Group::Other, name, format!("{ruff} {line}"))
        };
        tasks.push(r("format", "format"));
        tasks.push(r("lint", "check"));
    }
    tasks
}

fn rythme() -> Vec<Task> {
    let r = |group, name: &str, command: &str| {
        Task::new(Source::Rythme, group, name, command.to_owned())
    };
    vec![
        r(Group::Build, "check", "rythme check"),
        r(Group::Test, "test", "rythme test"),
        r(Group::Run, "run", "rythme run"),
        r(Group::Other, "fmt", "rythme fmt"),
        r(Group::Other, "fix", "rythme fix"),
        r(Group::Other, "install", "rythme install"),
    ]
}

fn facile() -> Vec<Task> {
    let f = |group, name: &str, command: &str| {
        Task::new(Source::Facile, group, name, command.to_owned())
    };
    vec![
        f(Group::Build, "check", "facile check"),
        f(Group::Test, "test", "facile test"),
        f(Group::Run, "dev", "facile dev"),
        f(Group::Other, "routes", "facile routes"),
        f(Group::Other, "fix", "facile fix"),
    ]
}

/// The scripts of a shell that say what runs them, when that is on the
/// computer: one without this line is read by others. In `scripts` a script
/// may have no ending; at the root, those are the ones of other tools
/// (`configure`, `gradlew`). Their name is that of the file: the task `build`
/// of the project stays the first one.
fn shell(root: &Path) -> Vec<Task> {
    let mut tasks = Vec::new();
    for folder in ["", "scripts"] {
        let entries = std::fs::read_dir(root.join(folder));
        let mut names: Vec<String> = (entries.into_iter().flatten().flatten())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| match name.rsplit_once('.') {
                Some((_, ending)) => matches!(ending, "sh" | "bash" | "zsh" | "ksh"),
                None => !folder.is_empty(),
            })
            .filter(|name| {
                name.starts_with(|c: char| c.is_alphanumeric() || c == '_')
                    && (name.chars()).all(|c| c.is_alphanumeric() || "-_. ".contains(c))
            })
            .collect();
        names.sort();
        for name in names {
            if tasks.len() == MAX_SCRIPTS {
                return tasks;
            }
            let shown = match folder {
                "" => name.clone(),
                _ => format!("{folder}/{name}"),
            };
            let start = script_start(&root.join(folder).join(&name));
            if let Some(start) = start {
                let stem = name.split('.').next().unwrap_or_default();
                let command = format!("{start} {}", quote(&shown));
                tasks.push(Task::new(Source::Shell, group_of(stem), &shown, command));
            }
        }
    }
    tasks
}

/// What starts a script, as a terminal reads it; `None` when it does not say
/// so, or when the program is not on the computer.
fn script_start(file: &Path) -> Option<String> {
    use std::io::Read;
    if !file.is_file() {
        return None;
    }
    let mut head = Vec::new();
    let read = std::fs::File::open(file).ok()?;
    read.take(300).read_to_end(&mut head).ok()?;
    let head = String::from_utf8_lossy(&head);
    let runner = script::runner(&head)?;
    let program = runner.program();
    if runner.language() != Some(Language::Shell) || script::place(program).is_none() {
        return None;
    }
    let mut words = vec![match script::hidden(program) {
        // PowerShell only shows a path in quotes, unless told to run it.
        Some(place) if is_for_windows() => format!("& {}", quoted_path(&place)),
        Some(place) => quoted_path(&place),
        None => program.to_owned(),
    }];
    for option in &runner.words[1..] {
        if quote(option) != *option {
            return None;
        }
        words.push((*option).to_owned());
    }
    Some(words.join(" "))
}

/// A path between quotes, for the shell of this system.
fn quoted_path(path: &Path) -> String {
    let own = if is_for_windows() { "''" } else { r"'\''" };
    format!("'{}'", path.to_string_lossy().replace('\'', own))
}

/// A word as a shell reads it: quoted when it holds more than letters,
/// digits and `-_:./`.
fn quote(word: &str) -> String {
    if !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.' | '/'))
    {
        word.to_owned()
    } else {
        format!("\"{}\"", word.replace(['"', '\\', '$', '`'], ""))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-tasks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn titles(tasks: &[Task]) -> Vec<String> {
        tasks.iter().map(Task::title).collect()
    }

    #[test]
    fn a_rust_project_builds_tests_and_runs() {
        let dir = project("cargo", &[("Cargo.toml", "[package]\nname = \"a\"\n")]);
        let (tasks, problem) = detect(&dir);
        assert!(problem.is_none());
        assert!(titles(&tasks).contains(&"cargo: clippy".to_owned()));
        assert_eq!(
            default_for(&tasks, Group::Build).unwrap().command,
            "cargo build"
        );
        assert_eq!(
            default_for(&tasks, Group::Test).unwrap().command,
            "cargo test"
        );
        assert_eq!(
            default_for(&tasks, Group::Run).unwrap().command,
            "cargo run"
        );
    }

    #[test]
    fn a_rythme_project_and_a_facile_application_have_their_tasks() {
        let dir = project("rythme", &[("rythme.toml", "name = \"a\"\n")]);
        let (tasks, problem) = detect(&dir);
        assert!(problem.is_none());
        let command = |group| default_for(&tasks, group).unwrap().command.as_str();
        assert_eq!(command(Group::Build), "rythme check");
        assert_eq!(command(Group::Test), "rythme test");
        assert_eq!(command(Group::Run), "rythme run");
        assert!(titles(&tasks).contains(&"rythme: fmt".to_owned()));

        let dir = project(
            "facile",
            &[("app.ry", "app(\"a\")\n  |> on_get(\"/\" home)\n")],
        );
        let (tasks, _) = detect(&dir);
        assert_eq!(
            default_for(&tasks, Group::Run).unwrap().title(),
            "facile: dev"
        );
        assert_eq!(
            default_for(&tasks, Group::Test).unwrap().command,
            "facile test"
        );
        // A program that is only called so.
        let dir = project("not-facile", &[("app.ry", "print(\"hi\")\n")]);
        assert!(detect(&dir).0.is_empty());
    }

    #[test]
    fn a_python_project_tests_and_runs_with_its_own_python() {
        let own = vyron_core::python::python_in(Path::new(".venv"));
        let own = own.to_string_lossy();
        let files = [
            ("pyproject.toml", "[project]\nname = \"shop\"\n"),
            ("main.py", "print(1)\n"),
            (&*own, ""),
        ];
        let dir = project("python", &files);
        let (tasks, problem) = detect(&dir);
        assert!(problem.is_none());
        let test = default_for(&tasks, Group::Test).unwrap();
        assert_eq!(test.title(), "python: test");
        assert_eq!(test.command, format!("{own} -m pytest"));
        let run = default_for(&tasks, Group::Run).unwrap();
        assert_eq!(run.command, format!("{own} main.py"));

        let dir = project("django", &[("manage.py", ""), ("main.py", "")]);
        let (tasks, _) = detect(&dir);
        assert_eq!(tasks.len(), 1, "nothing says how it is tested");
        assert!(tasks[0].command.ends_with(" manage.py runserver"));
        // A script in a folder is not a project.
        let dir = project("script", &[("main.py", "")]);
        assert!(detect(&dir).0.is_empty());
    }

    #[test]
    fn python_tests_run_with_what_the_project_uses() {
        let cases =
            "import unittest\n\nclass T(unittest.TestCase):\n    def test_a(self):\n        pass\n";
        let files = [("pyproject.toml", ""), ("tests/test_shop.py", cases)];
        let dir = project("unittest", &files);
        let (tasks, _) = detect(&dir);
        let test = &default_for(&tasks, Group::Test).unwrap().command;
        assert!(
            test.ends_with(" -m unittest discover -v -s tests"),
            "{test}"
        );
        assert!(!titles(&tasks).contains(&"python: format".to_owned()));

        // Formatted with ruff only when the project says so.
        let files = [("pyproject.toml", "[tool.ruff]\nline-length = 100\n")];
        let (tasks, _) = detect(&project("ruff", &files));
        let format = tasks.iter().find(|t| t.name == "format").unwrap();
        assert_eq!(format.command, "ruff format");
        let check = tasks.iter().find(|t| t.name == "lint").unwrap();
        assert_eq!(check.command, "ruff check");
    }

    #[test]
    fn a_go_module_runs_the_programs_it_has() {
        let main = "// Shop.\npackage main\n\nfunc main() {}\n";
        let runs = |dir: &Path| -> Vec<String> {
            let (tasks, _) = detect(dir);
            tasks
                .into_iter()
                .filter(|t| t.group == Group::Run)
                .map(|t| t.command)
                .collect()
        };
        let dir = project("go-root", &[("go.mod", "module a\n"), ("main.go", main)]);
        assert_eq!(runs(&dir), ["go run ."]);
        assert!(titles(&detect(&dir).0).contains(&"go: fmt".to_owned()));
        let files = [
            ("go.mod", "module a\n"),
            ("shop.go", "package shop\n"),
            ("cmd/web/main.go", main),
            ("cmd/tool/tool.go", main),
            ("cmd/shared/names.go", "package shared\n"),
        ];
        let dir = project("go-cmd", &files);
        assert_eq!(runs(&dir), ["go run ./cmd/tool", "go run ./cmd/web"]);
        // A library, and a file kept out of the build.
        let ignored = format!("//go:build ignore\n\n{main}");
        let files = [
            ("go.mod", "module a\n"),
            ("shop.go", "package shop\n"),
            ("gen.go", &ignored),
        ];
        assert!(runs(&project("go-library", &files)).is_empty());
    }

    #[test]
    fn scripts_run_with_the_manager_of_the_lock_file() {
        let package = r#"{"name": "a", "scripts": {"dev": "vite", "build": "vite build", "lint:fix": "eslint --fix", "a b": "x"}}"#;
        let dir = project("npm", &[("package.json", package)]);
        let (tasks, _) = detect(&dir);
        assert_eq!(
            tasks.iter().map(|t| t.command.as_str()).collect::<Vec<_>>(),
            [
                "npm run dev",
                "npm run build",
                "npm run lint:fix",
                "npm run \"a b\""
            ]
        );
        assert_eq!(default_for(&tasks, Group::Build).unwrap().name, "build");
        assert_eq!(default_for(&tasks, Group::Run).unwrap().name, "dev");
        let dir = project("pnpm", &[("package.json", package), ("pnpm-lock.yaml", "")]);
        assert_eq!(detect(&dir).0[0].command, "pnpm run dev");
        assert_eq!(detect(&dir).0[0].title(), "pnpm: dev");
        let dir = project("broken", &[("package.json", "{ not json")]);
        assert!(
            detect(&dir).0.is_empty(),
            "a broken package.json gives nothing"
        );
    }

    #[test]
    fn make_targets_without_the_special_ones() {
        let text = ".PHONY: all test\nCC := gcc\nall: main.o\n\tgcc -o app main.o\n%.o: %.c\n\t$(CC) -c $<\ntest:\n\t./run-tests\nclean install: \n\trm -f app\nVAR = a:b\n# note: not a target\n";
        let tasks = make(text);
        assert_eq!(
            tasks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["all", "test", "clean", "install"]
        );
        assert_eq!(
            default_for(&tasks, Group::Build).unwrap().command,
            "make all"
        );
        assert_eq!(
            default_for(&tasks, Group::Test).unwrap().command,
            "make test"
        );
    }

    /// Those the person starts: with the first line that says what runs them,
    /// at the root or in `scripts`; after the tasks of the project's tools.
    #[test]
    fn the_scripts_of_a_project_are_offered_after_the_rest() {
        let own = "#!/usr/bin/env bash\necho Nora\n";
        let files = [
            ("Makefile", "all:\n\ttrue\n"),
            ("setup.sh", own),
            ("configure", own),
            ("notes.txt", own),
            ("scripts/build.sh", own),
            ("scripts/deploy", "#!/usr/bin/env -S bash -eu\n"),
            ("scripts/lib.sh", "total() { :; }\n"),
            ("scripts/tool.py", "#!/usr/bin/env python3\n"),
            ("scripts/none.sh", "#!/usr/bin/env nora-shell\n"),
            ("scripts/a;b.sh", own),
            ("scripts/$(id).sh", own),
            ("scripts/-c.sh", own),
            ("scripts/two words.sh", own),
            ("scripts/deep/other.sh", own),
        ];
        let dir = project("shell", &files);
        let (tasks, problem) = detect(&dir);
        assert!(problem.is_none());
        let build = default_for(&tasks, Group::Build).unwrap();
        assert_eq!(build.command, "make all", "what it did before");
        if vyron_core::script::place("bash").is_none() {
            // Nothing that would only fail, as on most Windows.
            assert_eq!(titles(&tasks), ["make: all"]);
            return;
        }
        assert_eq!(
            titles(&tasks),
            [
                "make: all",
                "shell: setup.sh",
                "shell: scripts/build.sh",
                "shell: scripts/deploy",
                "shell: scripts/two words.sh",
            ]
        );
        let ends = [
            " setup.sh",
            " scripts/build.sh",
            " -eu scripts/deploy",
            " \"scripts/two words.sh\"",
        ];
        for (task, end) in tasks[1..].iter().zip(ends) {
            assert!(task.command.ends_with(end), "{}", task.command);
            let start = task.command.strip_suffix(end).unwrap();
            assert!(cfg!(windows) || start == "bash", "{start}");
        }
        assert_eq!(tasks[2].group, Group::Build);

        // Many of them: a list to read, not to search.
        let many: Vec<String> = (0..50).map(|n| format!("scripts/s{n:02}.sh")).collect();
        let files: Vec<(&str, &str)> = many.iter().map(|name| (name.as_str(), own)).collect();
        assert_eq!(detect(&project("shells", &files)).0.len(), MAX_SCRIPTS);
    }

    #[test]
    fn just_recipes_without_settings_nor_variables() {
        let text = "set shell := [\"bash\", \"-c\"]\nversion := \"1.0\"\nalias b := build\n\n# Build it\nbuild:\n    cargo build\n@test filter='':\n    cargo test {{filter}}\n[private]\nhelper:\n    echo\nserve port=\"8000\": build\n    ./serve\n";
        let tasks = just(text);
        assert_eq!(
            tasks.iter().map(|t| t.command.as_str()).collect::<Vec<_>>(),
            ["just build", "just test", "just helper", "just serve"]
        );
        assert_eq!(default_for(&tasks, Group::Run).unwrap().name, "serve");
    }

    #[test]
    fn the_tasks_of_the_user_come_first_and_win() {
        let user = "[[task]]\nname = \"Everything\"\ncommand = \"cargo build --workspace\"\ngroup = \"build\"\n\n[[task]]\nname = \"Docs\"\ncommand = \"cargo doc --open\"\n";
        let dir = project(
            "user",
            &[
                ("Cargo.toml", "[package]\n"),
                (USER_FILE, user),
                ("go.mod", "module a\n"),
            ],
        );
        let (tasks, problem) = detect(&dir);
        assert!(problem.is_none());
        assert_eq!(titles(&tasks)[..2], ["Everything", "Docs"]);
        assert_eq!(tasks[1].group, Group::Other);
        assert_eq!(
            default_for(&tasks, Group::Build).unwrap().command,
            "cargo build --workspace"
        );
        assert!(titles(&tasks).contains(&"go: vet".to_owned()));
    }

    #[test]
    fn a_wrong_task_file_is_reported_and_the_rest_still_found() {
        let dir = project(
            "wrong",
            &[
                ("Cargo.toml", "[package]\n"),
                (USER_FILE, "[[task]]\nname = \"x\"\ncomand = \"y\"\n"),
            ],
        );
        let (tasks, problem) = detect(&dir);
        assert!(problem.unwrap().starts_with(USER_FILE));
        assert_eq!(tasks[0].title(), "cargo: build");
    }

    #[test]
    fn nothing_to_do_in_an_empty_folder() {
        let dir = project("empty", &[]);
        let (tasks, problem) = detect(&dir);
        assert!(tasks.is_empty() && problem.is_none());
        assert!(default_for(&tasks, Group::Build).is_none());
    }
}
