//! What a project is made of: the tools it is built and tested with, read
//! from the files in its folder and in the projects inside it (a site, a
//! service, a package). The only place that looks for them: the tasks
//! ([`crate::tasks`]) and the tests each say what to do with a tool.

use crate::tasks::USER_FILE;
use std::path::{Path, PathBuf};
use vyron_core::{facile, python};

/// How deep the projects inside a project are looked for.
const DEPTH: usize = 4;

/// The most folders looked at, the nearest to the root first: the list is
/// read while the person waits for it.
const MOST_FOLDERS: usize = 2_000;

/// The most projects told, the root included.
const MOST_PARTS: usize = 24;

/// Folders where nobody writes a project by hand: what the tools download or
/// build, and the false projects that tests read.
const SKIPPED: [&str; 21] = [
    "node_modules",
    "target",
    "vendor",
    "third_party",
    "venv",
    "env",
    "site-packages",
    "__pycache__",
    "dist",
    "build",
    "buildSrc",
    "_build",
    "deps",
    "out",
    "bin",
    "obj",
    "Pods",
    "DerivedData",
    "coverage",
    "testdata",
    "fixtures",
];

/// What a project is built, tested or run with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    /// `.vyron/tasks.toml`.
    User,
    /// `Cargo.toml`.
    Cargo,
    /// The scripts of `package.json`, run with the package manager of the
    /// project.
    Npm(Manager),
    /// The targets of a `Makefile`.
    Make,
    /// The recipes of a `justfile`.
    Just,
    /// `go.mod`.
    Go,
    /// `pyproject.toml` and the like.
    Python,
    /// `rythme.toml`.
    Rythme,
    /// `app.ry`: a web application of Facile, the framework of Rythme.
    Facile,
    /// `CMakeLists.txt`: C and C++, most of the time.
    CMake,
    /// `pom.xml`: Java.
    Maven,
    /// `build.gradle` or `build.gradle.kts`: Java, Kotlin, Android.
    Gradle,
    /// A solution or a project of .NET: C#, F#, Visual Basic.
    DotNet,
    /// `composer.json`: PHP.
    Composer,
    /// `Gemfile` or `Rakefile`.
    Ruby,
    /// `Package.swift`.
    Swift,
    /// `pubspec.yaml`: Dart, and Flutter.
    Dart,
    /// `mix.exs`: Elixir.
    Mix,
    /// `build.zig`.
    Zig,
    /// A script of a shell, at the root or in `scripts`.
    Shell,
}

/// The package manager a JavaScript project uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Manager {
    /// npm, with `package-lock.json` or no lock file.
    Npm,
    /// pnpm, with `pnpm-lock.yaml`.
    Pnpm,
    /// Yarn, with `yarn.lock`.
    Yarn,
    /// Bun, with `bun.lock` or `bun.lockb`.
    Bun,
}

impl Manager {
    /// The program.
    pub fn program(self) -> &'static str {
        match self {
            Manager::Npm => "npm",
            Manager::Pnpm => "pnpm",
            Manager::Yarn => "yarn",
            Manager::Bun => "bun",
        }
    }

    /// The one whose lock file is in `folder`, or above it up to `root`: the
    /// packages of a workspace share theirs.
    pub(crate) fn of(folder: &Path, root: &Path) -> Manager {
        let locks = [
            ("pnpm-lock.yaml", Manager::Pnpm),
            ("yarn.lock", Manager::Yarn),
            ("bun.lock", Manager::Bun),
            ("bun.lockb", Manager::Bun),
            ("package-lock.json", Manager::Npm),
        ];
        folder
            .ancestors()
            .take_while(|here| here.starts_with(root))
            .find_map(|here| locks.iter().find(|(name, _)| here.join(name).is_file()))
            .map_or(Manager::Npm, |(_, manager)| *manager)
    }
}

impl Source {
    /// The short name shown before the task: `cargo`, `npm`…; none for the
    /// tasks of the user.
    pub fn label(self) -> Option<&'static str> {
        Some(match self {
            Source::User => return None,
            Source::Cargo => "cargo",
            Source::Npm(m) => m.program(),
            Source::Make => "make",
            Source::Just => "just",
            Source::Go => "go",
            Source::Python => "python",
            Source::Rythme => "rythme",
            Source::Facile => "facile",
            Source::CMake => "cmake",
            Source::Maven => "maven",
            Source::Gradle => "gradle",
            Source::DotNet => "dotnet",
            Source::Composer => "composer",
            Source::Ruby => "ruby",
            Source::Swift => "swift",
            Source::Dart => "dart",
            Source::Mix => "mix",
            Source::Zig => "zig",
            Source::Shell => "shell",
        })
    }
}

/// The files that say what a folder is made of, in the order their tasks are
/// offered. `*.sln` is any file with this ending. The manager of `Npm` is
/// that of the folder.
const MANIFESTS: [(Source, &[&str]); 18] = [
    (Source::Cargo, &["Cargo.toml"]),
    (Source::Npm(Manager::Npm), &["package.json"]),
    (Source::Make, &["Makefile", "makefile", "GNUmakefile"]),
    (Source::Just, &["justfile", "Justfile", ".justfile"]),
    (Source::Go, &["go.mod"]),
    (
        Source::Python,
        // What makes a folder a project in Python. A script alone does not.
        &[
            "pyproject.toml",
            "requirements.txt",
            "setup.py",
            "setup.cfg",
            "pytest.ini",
            "tox.ini",
            "manage.py",
        ],
    ),
    (Source::Rythme, &["rythme.toml"]),
    (Source::Facile, &["app.ry"]),
    (Source::CMake, &["CMakeLists.txt"]),
    (Source::Maven, &["pom.xml"]),
    (
        Source::Gradle,
        &[
            "settings.gradle",
            "settings.gradle.kts",
            "build.gradle",
            "build.gradle.kts",
        ],
    ),
    (
        Source::DotNet,
        &["*.sln", "*.slnx", "*.csproj", "*.fsproj", "*.vbproj"],
    ),
    (Source::Composer, &["composer.json"]),
    (Source::Ruby, &["Gemfile", "Rakefile"]),
    (Source::Swift, &["Package.swift"]),
    (Source::Dart, &["pubspec.yaml"]),
    (Source::Mix, &["mix.exs"]),
    (Source::Zig, &["build.zig"]),
];

/// The files read at the root of a project, but for [`USER_FILE`]: a folder
/// that holds one has something to run. Not the scripts: a folder that groups
/// projects may hold one too.
pub fn files() -> impl Iterator<Item = &'static str> {
    MANIFESTS
        .iter()
        .flat_map(|(_, names)| names.iter().copied())
}

/// The file of `folder` that says it is made with this tool, the first of its
/// names.
pub(crate) fn manifest(folder: &Path, source: Source) -> Option<PathBuf> {
    let same = |other: &Source| match source {
        Source::Npm(_) => matches!(other, Source::Npm(_)),
        _ => *other == source,
    };
    let (_, names) = MANIFESTS.iter().find(|(other, _)| same(other))?;
    let mut all = names.iter().map(|name| folder.join(name));
    all.find(|path| path.is_file())
}

/// A project: the open one, or one inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// Its folder, from the root; empty for the root.
    pub folder: PathBuf,
    /// What it is made with.
    pub tools: Vec<Source>,
}

/// What `folder` is made with, itself: the projects inside are in [`parts`].
pub fn tools(folder: &Path) -> Vec<Source> {
    let mut tools = tools_of(folder, folder, &listed(folder));
    // Tests in Python are enough for their tool, without a project.
    if !tools.contains(&Source::Python) && python::is_tested(folder) {
        tools.push(Source::Python);
    }
    tools.push(Source::Shell);
    tools
}

/// The open project, always first, then those inside it, the nearest first,
/// each with the tools that are its own: `cargo test` at the root of a
/// workspace already tests its packages. A folder that Git keeps apart is
/// another project, to open by itself.
pub fn parts(root: &Path) -> Vec<Part> {
    let mut found = vec![Part {
        folder: PathBuf::new(),
        tools: tools(root),
    }];
    let mut level = vec![PathBuf::new()];
    let mut seen = 0;
    for _ in 0..DEPTH {
        let mut next = Vec::new();
        for above in &level {
            for name in listed(&root.join(above)).folders {
                if seen == MOST_FOLDERS || found.len() == MOST_PARTS {
                    return found;
                }
                seen += 1;
                let folder = above.join(name);
                let whole = root.join(&folder);
                let names = listed(&whole);
                if names.apart {
                    continue;
                }
                let mut tools = tools_of(&whole, root, &names);
                tools.retain(|tool| {
                    let above = found.iter().filter(|part| folder.starts_with(&part.folder));
                    !above
                        .into_iter()
                        .any(|part| holds(root, part, *tool, &folder))
                });
                if !tools.is_empty() {
                    let folder = folder.clone();
                    found.push(Part { folder, tools });
                }
                next.push(folder);
            }
        }
        level = next;
    }
    found
}

/// What a folder holds, by name.
#[derive(Default)]
struct Listed {
    files: Vec<String>,
    /// Those where a project may be, sorted.
    folders: Vec<String>,
    /// Whether it is a repository of Git of its own.
    apart: bool,
}

fn listed(folder: &Path) -> Listed {
    let mut out = Listed::default();
    let Ok(entries) = std::fs::read_dir(folder) else {
        return out;
    };
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        // A folder behind a link is not followed: it may lead back here. A
        // file may be one.
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => match name.as_str() {
                ".git" => out.apart = true,
                _ if name.starts_with('.') || name.starts_with("cmake-build") => {}
                _ if SKIPPED.contains(&name.as_str()) => {}
                _ => out.folders.push(name),
            },
            // The `.git` of a submodule is a file.
            Ok(_) if name == ".git" => out.apart = true,
            Ok(_) => out.files.push(name),
            Err(_) => {}
        }
    }
    out.folders.sort();
    out
}

/// The tools whose files are in a folder of the project `root`.
fn tools_of(folder: &Path, root: &Path, names: &Listed) -> Vec<Source> {
    let is_there = |wanted: &&str| match wanted.strip_prefix('*') {
        Some(ending) => {
            (names.files.iter()).any(|name| name.ends_with(ending) && folder.join(name).is_file())
        }
        None => (names.files.iter()).any(|name| name == wanted) && folder.join(wanted).is_file(),
    };
    let mut tools = Vec::new();
    if folder.join(USER_FILE).is_file() {
        tools.push(Source::User);
    }
    for (source, wanted) in MANIFESTS {
        if !wanted.iter().any(is_there) {
            continue;
        }
        match source {
            // Another program may have an `app.ry`.
            Source::Facile if !facile::is_app_folder(folder) => {}
            Source::Npm(_) => tools.push(Source::Npm(Manager::of(folder, root))),
            _ => tools.push(source),
        }
    }
    tools
}

/// Whether what `part` runs with `tool` already does it for `folder`, inside.
fn holds(root: &Path, part: &Part, tool: Source, folder: &Path) -> bool {
    let above = root.join(&part.folder);
    let has = |other: Source| part.tools.contains(&other);
    let says = |words: &[&str]| {
        let text = manifest(&above, tool).and_then(|path| std::fs::read_to_string(path).ok());
        text.is_some_and(|text| words.iter().any(|word| text.contains(word)))
    };
    match tool {
        Source::Cargo if has(tool) => {
            let inside = folder.strip_prefix(&part.folder).unwrap_or(folder);
            let text = std::fs::read_to_string(above.join("Cargo.toml")).unwrap_or_default();
            text.contains("[workspace]") && !leaves_out(&text, inside)
        }
        Source::Maven => has(tool) && says(&["<modules>", "<subprojects>"]),
        // The folder `android` of an application of Flutter is built by it.
        Source::Gradle => has(tool) || has(Source::Dart),
        // A solution builds its projects.
        Source::DotNet => {
            let names = listed(&above).files;
            has(tool) && (names.iter()).any(|n| n.ends_with(".sln") || n.ends_with(".slnx"))
        }
        // They call each other, from the first one.
        Source::Make | Source::Just | Source::CMake | Source::Mix | Source::Zig => has(tool),
        _ => false,
    }
}

/// Whether the `exclude` of a workspace of Cargo leaves a file out.
pub fn leaves_out(manifest: &str, file: &Path) -> bool {
    let list = manifest.lines().position(|l| {
        let key = l.split_once('=').map(|(key, _)| key.trim());
        key == Some("exclude")
    });
    let Some(from) = list else {
        return false;
    };
    let text: Vec<&str> = manifest.lines().skip(from).collect();
    let text = text.join("\n");
    let list = text.split(']').next().unwrap_or_default();
    // The words between quotes, one in two.
    let words = list.split(['"', '\'']).skip(1).step_by(2);
    words.into_iter().any(|word| file.starts_with(word))
}
