//! The versions of Rust, Node.js, Python and Go a project asks for, read in
//! its own files, and those of this computer.
//!
//! Told before a build rather than guessed from its failure. Nothing is
//! brought by the question itself: some of these tools download the version a
//! project asks for as soon as they start in its folder, and are told not to.

use crate::made_of::Source;
use std::path::{Path, PathBuf};
use vyron_core::process::which;

mod here;
mod range;

pub use here::{Asked, Here, answer, look};
pub use range::Range;

/// What a version is asked of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kit {
    /// Rust, with Cargo.
    Rust,
    /// Node.js.
    Node,
    /// Python.
    Python,
    /// Go.
    Go,
}

impl Kit {
    /// The one that a tool of a project needs.
    pub fn of(tool: Source) -> Option<Kit> {
        match tool {
            Source::Cargo => Some(Kit::Rust),
            // Bun runs without it.
            Source::Npm(crate::made_of::Manager::Bun) => None,
            Source::Npm(_) => Some(Kit::Node),
            Source::Python => Some(Kit::Python),
            Source::Go => Some(Kit::Go),
            Source::User
            | Source::Make
            | Source::Just
            | Source::Rythme
            | Source::Facile
            | Source::CMake
            | Source::Maven
            | Source::Gradle
            | Source::DotNet
            | Source::Composer
            | Source::Ruby
            | Source::Swift
            | Source::Dart
            | Source::Mix
            | Source::Zig
            | Source::Shell => None,
        }
    }

    /// The one that a command written by the person needs, by the program it
    /// starts.
    pub fn of_command(command: &str) -> Option<Kit> {
        match command.split_whitespace().next()? {
            "cargo" | "rustc" => Some(Kit::Rust),
            "node" | "npm" | "npx" | "pnpm" | "yarn" => Some(Kit::Node),
            "python" | "python3" | "pytest" => Some(Kit::Python),
            "go" => Some(Kit::Go),
            _ => None,
        }
    }

    /// Its name, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Kit::Rust => "Rust",
            Kit::Node => "Node.js",
            Kit::Python => "Python",
            Kit::Go => "Go",
        }
    }

    /// Where the person finds it.
    pub fn page(self) -> &'static str {
        match self {
            Kit::Rust => "https://rust-lang.org/tools/install/",
            Kit::Node => "https://nodejs.org/en/download",
            Kit::Python => "https://www.python.org/downloads/",
            Kit::Go => "https://go.dev/dl/",
        }
    }
}

/// A version a project asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    /// Of what.
    pub kit: Kit,
    /// As the project writes it: `>=22`, `1.100.1`, `nightly`.
    pub asked: String,
    /// The file that says it, from the root of the open project.
    pub file: PathBuf,
    /// The versions that fit. None for a name, as `stable`: only the tool
    /// that knows it can tell.
    range: Option<Range>,
    /// Chosen for the tool that starts the language, which brings it when it
    /// is not there: `rust-toolchain.toml` for rustup.
    chosen: bool,
}

/// All that the project in `folder` asks of a kit, the nearest file first, up
/// to the `root` of the open project.
pub fn needs(folder: &Path, root: &Path, kit: Kit) -> Vec<Need> {
    let mut found: Vec<Need> = Vec::new();
    let up = folder.ancestors().take_while(|here| here.starts_with(root));
    for here in up {
        let file = |name: &str| here.join(name).strip_prefix(root).map(Path::to_path_buf);
        let read = |name: &str| std::fs::read_to_string(here.join(name)).ok();
        let mut add = |name: &str, asked: &str, range: Option<Range>, chosen: bool| {
            let asked = asked.trim();
            if let (false, Ok(file)) = (asked.is_empty(), file(name)) {
                found.push(Need {
                    kit,
                    asked: asked.to_owned(),
                    file,
                    range,
                    chosen,
                });
            }
        };
        match kit {
            Kit::Rust => rust(&read, &mut add),
            Kit::Node => node(&read, &mut add),
            Kit::Python => python(&read, &mut add),
            Kit::Go => go(&read, &mut add),
        }
        if let Some(text) = read(".tool-versions") {
            let name = match kit {
                Kit::Rust => &["rust"][..],
                Kit::Node => &["nodejs", "node"],
                Kit::Python => &["python"],
                Kit::Go => &["golang", "go"],
            };
            let line = text.lines().find_map(|line| {
                let (tool, rest) = line.split_once(char::is_whitespace)?;
                let rest = rest.split('#').next().unwrap_or_default().trim();
                name.contains(&tool).then_some(rest)
            });
            if let Some(line) = line {
                let several = line
                    .split_whitespace()
                    .map(|one| pinned(kit, one))
                    .collect();
                add(".tool-versions", line, one_of(several), false);
            }
        }
        // A module of Go is alone; the others share what is said above.
        if kit == Kit::Go && !found.is_empty() {
            break;
        }
    }
    // The nearest of a sort goes first, and hides the same said above.
    let mut kept: Vec<Need> = Vec::new();
    for need in found {
        if !kept
            .iter()
            .any(|k| k.file.file_name() == need.file.file_name() && k.chosen == need.chosen)
        {
            kept.push(need);
        }
    }
    kept
}

/// Versions of which one is enough, when all were understood.
fn one_of(ranges: Vec<Option<Range>>) -> Option<Range> {
    ranges
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .and_then(Range::any)
}

/// What a version written whole accepts here: one that only repairs it does
/// as well, and must not raise an alarm. `20.9.0` of Node.js takes any newer
/// 20, `3.12.4` of Python any 3.12.
fn pinned(kit: Kit, text: &str) -> Option<Range> {
    match kit {
        Kit::Node => Range::same_first(text),
        Kit::Rust | Kit::Python | Kit::Go => Range::like(text),
    }
}

/// The lines of a file that say something.
fn said_in(text: &str) -> impl Iterator<Item = &str> {
    let lines = text.lines().map(str::trim);
    lines.filter(|line| !line.is_empty() && !line.starts_with('#'))
}

type Read<'a> = &'a dyn Fn(&str) -> Option<String>;
type Add<'a> = &'a mut dyn FnMut(&str, &str, Option<Range>, bool);

fn rust(read: Read, add: Add) {
    // The old name of the file may hold the channel alone.
    for name in ["rust-toolchain.toml", "rust-toolchain"] {
        let Some(text) = read(name) else { continue };
        let table: Option<toml::Table> = text.parse().ok();
        let channel = match &table {
            Some(table) => at(table, &["toolchain", "channel"]).map(str::to_owned),
            None if name == "rust-toolchain" => text.lines().next().map(str::to_owned),
            None => None,
        };
        if let Some(channel) = channel {
            add(name, &channel, pinned(Kit::Rust, &channel), true);
            break;
        }
    }
    let manifest = read("Cargo.toml").and_then(|text| text.parse::<toml::Table>().ok());
    if let Some(manifest) = manifest {
        // `rust-version.workspace = true` is said by the manifest above.
        let asked = at(&manifest, &["package", "rust-version"])
            .or_else(|| at(&manifest, &["workspace", "package", "rust-version"]));
        if let Some(asked) = asked {
            add("Cargo.toml", asked, Range::at_least(asked), false);
        }
    }
}

fn node(read: Read, add: Add) {
    for name in [".nvmrc", ".node-version"] {
        let text = read(name).unwrap_or_default();
        if let Some(line) = said_in(&text).next() {
            add(name, line, pinned(Kit::Node, line), false);
        }
    }
    let package = read("package.json");
    let package: Option<serde_json::Value> =
        package.and_then(|text| serde_json::from_str(&text).ok());
    let said = |table: &str| package.as_ref()?.get(table)?.get("node")?.as_str();
    if let Some(asked) = said("engines") {
        add("package.json", asked, Range::of_npm(asked), false);
    }
    if let Some(asked) = said("volta") {
        add("package.json", asked, pinned(Kit::Node, asked), true);
    }
}

fn python(read: Read, add: Add) {
    if let Some(text) = read(".python-version") {
        let asked: Vec<&str> = said_in(&text).collect();
        let ranges = asked.iter().map(|one| pinned(Kit::Python, one)).collect();
        add(".python-version", &asked.join(", "), one_of(ranges), false);
    }
    let settings = read("pyproject.toml").and_then(|text| text.parse::<toml::Table>().ok());
    if let Some(settings) = settings {
        let asked = at(&settings, &["project", "requires-python"])
            .or_else(|| at(&settings, &["tool", "poetry", "dependencies", "python"]));
        if let Some(asked) = asked {
            add("pyproject.toml", asked, Range::of_python(asked), false);
        }
    }
}

fn go(read: Read, add: Add) {
    let text = read("go.mod").unwrap_or_default();
    let said = |word: &str| {
        let line = text.lines().find_map(|line| line.trim().strip_prefix(word));
        line.filter(|rest| rest.starts_with(char::is_whitespace))
            .map(|rest| rest.split("//").next().unwrap_or_default().trim())
    };
    // Go changes to the one of `toolchain` when it is newer than itself.
    let asked = said("toolchain")
        .filter(|t| *t != "default")
        .or_else(|| said("go"));
    if let Some(asked) = asked {
        let asked = asked.trim_start_matches("go");
        add("go.mod", asked, Range::at_least(asked), true);
    }
}

/// A text inside tables.
fn at<'a>(table: &'a toml::Table, path: &[&str]) -> Option<&'a str> {
    let (last, tables) = path.split_last()?;
    let mut table = table;
    for name in tables {
        table = table.get(*name)?.as_table()?;
    }
    table.get(*last)?.as_str()
}

/// What a need meets on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// It is there.
    Yes,
    /// It is not.
    No,
    /// Nothing tells: no alarm.
    Unknown,
}

impl Need {
    /// The version as it is shown: `≥ 22` for that one or a newer one, else
    /// as the project writes it.
    pub fn shown(&self) -> String {
        let least = self.range.as_ref().and_then(Range::least);
        least.map_or_else(|| self.asked.clone(), |least| format!("≥ {least}"))
    }

    /// Whether what is here fits.
    pub fn fits(&self, here: &Here) -> Fit {
        if (self.chosen && here.refused) || here.absent {
            return Fit::No;
        }
        let Some(version) = &here.version else {
            return Fit::Unknown;
        };
        match self.range.as_ref().map(|range| range.holds(version)) {
            Some(Some(true)) => Fit::Yes,
            Some(Some(false)) => Fit::No,
            // Its tool took it for the one asked for.
            _ if self.chosen && here.by.is_some() => Fit::Yes,
            _ => Fit::Unknown,
        }
    }

    /// The command that brings the version asked for, when a tool of this
    /// computer can and the next build would then use it: none for a manager
    /// that leaves the choice to each terminal. Its words are ours, but for
    /// numbers and names with no sign of a shell.
    pub fn install(&self, here: &Here) -> Option<String> {
        let pinned = [".python-version", ".tool-versions"]
            .iter()
            .any(|f| self.is_in(f));
        let version = if self.chosen || pinned {
            self.asked.clone()
        } else {
            self.range.as_ref()?.wanted()?
        };
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-';
        if version.starts_with('-') || !version.chars().all(plain) {
            return None;
        }
        match (self.kit, here.by) {
            (Kit::Rust, Some(By::Rustup)) if self.chosen => {
                Some(format!("rustup toolchain install {version}"))
            }
            // Any newer one does.
            (Kit::Rust, Some(By::Rustup)) => Some("rustup update".to_owned()),
            (Kit::Node, Some(By::Volta)) => Some(format!("volta install node@{version}")),
            // These follow the files of the project they know.
            (Kit::Python, Some(By::Pyenv)) if self.is_in(".python-version") => {
                Some(format!("pyenv install {version}"))
            }
            (kit, Some(By::Mise)) if self.is_in(".tool-versions") => {
                let tool = match kit {
                    Kit::Rust => "rust",
                    Kit::Node => "node",
                    Kit::Python => "python",
                    Kit::Go => "go",
                };
                Some(format!("mise install {tool}@{version}"))
            }
            _ => None,
        }
    }

    fn is_in(&self, name: &str) -> bool {
        self.file.file_name().is_some_and(|file| file == name)
    }

    /// The tool that would download the version by itself as soon as the
    /// task starts, unasked.
    pub fn comes_alone(&self, here: &Here) -> Option<&'static str> {
        match here.by {
            Some(By::Rustup) if self.chosen => Some("rustup"),
            Some(By::Volta) if self.chosen => Some("Volta"),
            Some(By::GoItself) => Some("Go"),
            _ => None,
        }
    }
}

/// The tool that chooses which version starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// rustup, for Rust.
    Rustup,
    /// Volta, for Node.js.
    Volta,
    /// pyenv, for Python.
    Pyenv,
    /// mise, for all of them.
    Mise,
    /// Go, that brings a newer one since 1.21.
    GoItself,
}

/// Which tool answers to the name of a program, from where it is.
fn by(program: &str) -> Option<By> {
    let path = which(program)?;
    let inside = |folder: &[&str]| {
        let names: Vec<_> = path.iter().filter_map(|n| n.to_str()).collect();
        names.windows(folder.len()).any(|names| names == folder)
    };
    if inside(&["mise", "shims"]) {
        Some(By::Mise)
    } else if inside(&[".volta", "bin"]) || inside(&["Volta"]) {
        Some(By::Volta)
    } else if inside(&[".pyenv", "shims"]) || inside(&["pyenv-win", "shims"]) {
        Some(By::Pyenv)
    } else if matches!(program, "cargo" | "rustc") && which("rustup").is_some() {
        // Its programs are links to itself, in one folder.
        let beside = path.parent().map(|folder| {
            folder.join(if cfg!(windows) {
                "rustup.exe"
            } else {
                "rustup"
            })
        });
        beside.filter(|rustup| rustup.is_file()).map(|_| By::Rustup)
    } else {
        None
    }
}
