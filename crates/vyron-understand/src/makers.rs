//! Which commands of a project try, build or check one of its files: read
//! from their words, without running any. A command that names a package is
//! about it and about the packages it uses; one that names none, about all
//! that its tool reads.

use crate::graph::Graph;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// What a command does with the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Does {
    /// It makes something of it.
    Builds,
    /// It runs its tests.
    Tries,
    /// It reads it: analysis, format.
    Checks,
}

/// The part of the project a command is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    /// What it does there.
    pub does: Does,
    /// The languages its tool reads, by their extensions; any without one.
    reads: &'static [&'static str],
    /// The packages it names; all of them without one.
    named: Vec<String>,
    /// The packages it leaves out.
    but: Vec<String>,
    /// The folder it works in, from the root.
    within: PathBuf,
}

const RUST: &[&str] = &["rs"];
const GO: &[&str] = &["go"];
const PYTHON: &[&str] = &["py"];
const RYTHME: &[&str] = &["ry"];
const WEB: &[&str] = &[
    "js", "jsx", "ts", "tsx", "mjs", "cjs", "vue", "svelte", "css", "html",
];
const C: &[&str] = &["c", "h", "cc", "cpp", "hpp", "cxx"];
const SHELL: &[&str] = &["sh", "bash", "bats"];
const ANY: &[&str] = &[];

/// The tools that do several things: the word that follows says which.
const WORDED: &[(&str, &[&str])] = &[
    ("cargo", RUST),
    ("cross", RUST),
    ("go", GO),
    ("npm", WEB),
    ("pnpm", WEB),
    ("yarn", WEB),
    ("bun", WEB),
    ("deno", WEB),
    ("vite", WEB),
    ("next", WEB),
    ("facile", RYTHME),
    ("rythme", RYTHME),
    ("uv", PYTHON),
    ("poetry", PYTHON),
    ("hatch", PYTHON),
    ("cmake", C),
    ("make", ANY),
    ("just", ANY),
    ("task", ANY),
    ("rake", ANY),
    ("gradle", ANY),
    ("gradlew", ANY),
    ("mvn", ANY),
    ("mvnw", ANY),
    ("dotnet", ANY),
    ("swift", ANY),
    ("zig", ANY),
    ("mix", ANY),
    ("flutter", ANY),
    ("dart", ANY),
    ("bazel", ANY),
    ("docker", ANY),
    ("composer", ANY),
];

/// The tools that do one thing.
const SINGLE: &[(&str, Does, &[&str])] = &[
    ("pytest", Does::Tries, PYTHON),
    ("unittest", Does::Tries, PYTHON),
    ("tox", Does::Tries, PYTHON),
    ("nox", Does::Tries, PYTHON),
    ("ruff", Does::Checks, PYTHON),
    ("mypy", Does::Checks, PYTHON),
    ("vitest", Does::Tries, WEB),
    ("jest", Does::Tries, WEB),
    ("mocha", Does::Tries, WEB),
    ("eslint", Does::Checks, WEB),
    ("tsc", Does::Builds, WEB),
    ("webpack", Does::Builds, WEB),
    ("esbuild", Does::Builds, WEB),
    ("ctest", Does::Tries, C),
    ("bats", Does::Tries, SHELL),
    ("shellcheck", Does::Checks, SHELL),
    ("phpunit", Does::Tries, ANY),
    ("rspec", Does::Tries, ANY),
];

/// What a word asks of a tool that does several things.
fn asked(word: &str) -> Option<Does> {
    // `:app:assembleRelease` of Gradle, `test:unit` of npm.
    let word = word.trim_start_matches(':');
    let word = match word.rsplit_once(':') {
        Some((_, last)) if asked_plain(last).is_some() => last,
        _ => word,
    };
    asked_plain(word)
}

fn asked_plain(word: &str) -> Option<Does> {
    const BUILDS: &[&str] = &[
        "build", "assemble", "package", "bundle", "dist", "pack", "publish", "compile", "release",
        "install",
    ];
    const TRIES: &[&str] = &["test", "tests", "nextest", "miri", "verify"];
    const CHECKS: &[&str] = &[
        "clippy",
        "check",
        "lint",
        "fmt",
        "format",
        "vet",
        "analyze",
        "typecheck",
    ];
    let lower = word.to_ascii_lowercase();
    // `testDebug`, `build-all`: the word, then something else.
    let is = |known: &&str| {
        lower.strip_prefix(*known).is_some_and(|rest| {
            let next = word[known.len()..].chars().next();
            rest.is_empty() || next.is_some_and(|c| c.is_ascii_uppercase() || "-_:/".contains(c))
        })
    };
    [
        (Does::Builds, BUILDS),
        (Does::Tries, TRIES),
        (Does::Checks, CHECKS),
    ]
    .into_iter()
    .find_map(|(does, words)| words.iter().any(is).then_some(does))
}

/// What the commands of a step do with the code; `started`: the folder they
/// start in, from the root.
pub fn of_commands(text: &str, started: &str) -> Vec<About> {
    let started = folder(Path::new(""), started);
    let joined = text.replace("\\\r\n", " ").replace("\\\n", " ");
    let mut found = Vec::new();
    for line in joined.lines() {
        if line.trim_start().starts_with('#') {
            continue;
        }
        // `cd site && …` holds for the rest of the line.
        let mut within = started.clone();
        for command in line.split(['&', ';', '|', '(', ')']) {
            let words: Vec<&str> = command
                .split_whitespace()
                .map(|word| word.trim_matches(['"', '\'']))
                .collect();
            if let ["cd", to, ..] = words[..] {
                within = folder(&within, to);
            } else if let Some(about) = of_words(&words, &within)
                && !found.contains(&about)
            {
                found.push(about);
            }
        }
    }
    found
}

/// A folder named from another one; the same when it leads out of the project.
fn folder(from: &Path, to: &str) -> PathBuf {
    let to = Path::new(to);
    let mut at = from.to_path_buf();
    for part in to.components() {
        match part {
            std::path::Component::Normal(name) => at.push(name),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                at.pop();
            }
            _ => return from.to_path_buf(),
        }
    }
    at
}

/// The name of a program, without its folder nor what Windows adds.
fn program(word: &str) -> &str {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let known = [".exe", ".cmd", ".bat"];
    known
        .iter()
        .find_map(|end| name.strip_suffix(end))
        .unwrap_or(name)
}

fn of_words(words: &[&str], within: &Path) -> Option<About> {
    let at = words.iter().position(|word| {
        let name = program(word);
        WORDED.iter().any(|(tool, _)| *tool == name) || SINGLE.iter().any(|(t, ..)| *t == name)
    })?;
    // What is before is what runs it (`xvfb-run -a`, `nice`, `python -m`), or
    // the words of another command: `echo cargo build`.
    const LEADS: &[&str] = &[
        "env", "sudo", "nice", "time", "xvfb-run", "npx", "bunx", "python", "python3", "py", "uv",
        "uvx", "poetry", "bundle", "exec", "run", "timeout", "if", "then", "!",
    ];
    let leads = |word: &&str| {
        LEADS.contains(&program(word))
            || word.starts_with('-')
            || word.contains('=')
            || word.chars().all(|c| c.is_ascii_digit() || c == 'm')
    };
    if !words[..at].iter().all(leads) {
        return None;
    }
    let rest = &words[at + 1..];
    let name = program(words[at]);
    if let Some((_, does, reads)) = SINGLE.iter().find(|(tool, ..)| *tool == name) {
        return Some(About {
            does: *does,
            reads,
            named: Vec::new(),
            but: Vec::new(),
            within: within.to_path_buf(),
        });
    }
    let (_, reads) = WORDED.iter().find(|(tool, _)| *tool == name)?;
    // What it asks for comes before what it gives to the program it runs.
    let mut own = rest.iter().take_while(|word| **word != "--");
    let mut words_of_it = rest
        .iter()
        .take_while(|word| **word != "--")
        .filter(|word| !word.starts_with(['-', '+']));
    let does = match name {
        "cargo" | "cross" => match *words_of_it.next()? {
            "b" => Does::Builds,
            "t" | "llvm-cov" => Does::Tries,
            word => asked(word)?,
        },
        "go" => match *words_of_it.next()? {
            "build" | "install" => Does::Builds,
            "test" => Does::Tries,
            "vet" => Does::Checks,
            _ => return None,
        },
        // `npm install` and `pnpm install` get what others wrote.
        "npm" | "pnpm" | "yarn" | "bun" | "composer" | "uv" | "poetry" | "flutter" | "dart" => {
            words_of_it
                .filter(|word| !matches!(**word, "install" | "publish"))
                .find_map(|word| asked(word))?
        }
        "make" | "just" | "task" | "rake" => match words_of_it.next() {
            None if name == "make" => Does::Builds,
            None => return None,
            Some(word) => asked(word)?,
        },
        // `cmake --build out`.
        "cmake" => rest.contains(&"--build").then_some(Does::Builds)?,
        "docker" => (words_of_it.any(|word| *word == "build")).then_some(Does::Builds)?,
        _ => words_of_it.find_map(|word| asked(word))?,
    };
    let mut about = About {
        does,
        reads,
        named: Vec::new(),
        but: Vec::new(),
        within: within.to_path_buf(),
    };
    while let Some(word) = own.next() {
        let (option, given) = match word.split_once('=') {
            Some((option, given)) if option.starts_with('-') => (option, Some(given)),
            _ => (*word, None),
        };
        let mut value = || given.or_else(|| own.next().copied());
        match (name, option) {
            ("cargo" | "cross", "-p" | "--package")
            | ("npm" | "yarn", "-w" | "--workspace" | "workspace")
            | ("pnpm", "--filter" | "-F") => about.named.extend(value().map(named)),
            ("cargo" | "cross", "--exclude") => about.but.extend(value().map(named)),
            ("cargo" | "cross", "--manifest-path") => {
                let folder_of = value().and_then(|file| Path::new(file).parent());
                if let Some(to) = folder_of.and_then(Path::to_str) {
                    about.within = folder(within, to);
                }
            }
            ("npm", "--prefix") | ("pnpm" | "make", "-C") | ("yarn" | "bun", "--cwd") => {
                if let Some(to) = value() {
                    about.within = folder(within, to);
                }
            }
            _ => {}
        }
    }
    Some(about)
}

/// The name of a package, as those of the project are kept.
fn named(word: &str) -> String {
    let word = word.trim_matches(['"', '\'']);
    // `name@1.2` of Cargo, but not `@shop/cart` of npm.
    match word.rfind('@') {
        Some(at) if at > 0 => word[..at].to_owned(),
        _ => word.to_owned(),
    }
}

/// The packages of a project, and which uses which.
#[derive(Debug, Clone, Default)]
pub struct Packages {
    /// The folder of each, by its name.
    folders: BTreeMap<String, PathBuf>,
    /// Those each one reaches, itself first.
    reached: BTreeMap<String, HashSet<String>>,
}

impl Packages {
    /// Those of a graph by file. Reads their manifests: run it on a thread.
    pub fn of(root: &Path, graph: &Graph) -> Packages {
        let mut packages = Packages::default();
        let mut looked = HashSet::new();
        for node in &graph.nodes {
            for folder in node.file.ancestors().skip(1) {
                if looked.insert(folder)
                    && let Some(name) = name_in(&root.join(folder))
                {
                    packages.folders.insert(name, folder.to_path_buf());
                }
            }
        }
        let of: Vec<Option<&str>> = graph
            .nodes
            .iter()
            .map(|node| packages.of_file(&node.file))
            .collect();
        let links: HashSet<(&str, &str)> = graph
            .edges
            .iter()
            .filter_map(|&(a, b)| Some((of[a]?, of[b]?)))
            .collect();
        let mut all = BTreeMap::new();
        for name in packages.folders.keys() {
            let mut reached = HashSet::from([name.clone()]);
            let mut next = vec![name.as_str()];
            while let Some(from) = next.pop() {
                for (_, to) in links.iter().filter(|(a, _)| *a == from) {
                    if reached.insert((*to).to_owned()) {
                        next.push(to);
                    }
                }
            }
            all.insert(name.clone(), reached);
        }
        packages.reached = all;
        packages
    }

    /// The package a file is in: that of the nearest folder.
    fn of_file(&self, file: &Path) -> Option<&str> {
        let mut found: Option<(&str, usize)> = None;
        for (name, folder) in &self.folders {
            let deep = folder.components().count();
            if file.starts_with(folder) && found.is_none_or(|(_, before)| deep > before) {
                found = Some((name, deep));
            }
        }
        found.map(|(name, _)| name)
    }
}

/// The name of the package whose manifest is in this folder.
fn name_in(folder: &Path) -> Option<String> {
    let read = |name: &str| std::fs::read_to_string(folder.join(name)).ok();
    let cargo = read("Cargo.toml").and_then(|text| crate::graph::crate_name(&text));
    cargo.or_else(|| {
        let value: serde_json::Value = serde_json::from_str(&read("package.json")?).ok()?;
        Some(value.get("name")?.as_str()?.to_owned())
    })
}

impl About {
    /// Whether it is about this file of the project.
    pub fn covers(&self, file: &Path, packages: &Packages) -> bool {
        let ext = file.extension().and_then(|e| e.to_str());
        if !self.reads.is_empty() && !ext.is_some_and(|e| self.reads.contains(&e)) {
            return false;
        }
        let of = packages.of_file(file);
        if of.is_some_and(|of| self.but.iter().any(|name| name == of)) {
            return false;
        }
        if self.named.is_empty() {
            return file.starts_with(&self.within);
        }
        let Some(of) = of else {
            return false;
        };
        self.named.iter().any(|name| match self.does {
            Does::Builds => packages.reached.get(name).is_some_and(|r| r.contains(of)),
            // The tests of a package do not run those of what it uses.
            Does::Tries | Does::Checks => name == of,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Node;

    fn does(command: &str) -> Vec<Does> {
        of_commands(command, "").iter().map(|a| a.does).collect()
    }

    #[test]
    fn a_command_says_what_it_does() {
        use Does::{Builds, Checks, Tries};
        for (command, expected) in [
            ("cargo build --release --locked -p shop", &[Builds][..]),
            ("cargo +nightly miri test", &[Tries]),
            ("cargo clippy --workspace -- -D warnings", &[Checks]),
            ("cargo fmt --all --check", &[Checks]),
            ("cargo run -p shop -- build", &[]),
            ("cargo fetch --locked", &[]),
            ("xvfb-run -a cargo test", &[Tries]),
            ("RUST_LOG=debug timeout 10m cargo test", &[Tries]),
            ("echo cargo build", &[]),
            ("# cargo build", &[]),
            ("npm install", &[]),
            ("npm ci && npm run build && npm test", &[Builds, Tries]),
            ("npm run test:unit", &[Tries]),
            ("npx tsc", &[Builds]),
            ("python3 -m unittest discover -s scripts/tests", &[Tries]),
            ("python -m pytest -q", &[Tries]),
            ("go test ./... | tee log", &[Tries]),
            ("go mod download", &[]),
            ("./gradlew :app:assembleRelease", &[Builds]),
            ("gradlew.bat testDebugUnitTest", &[Tries]),
            ("mvn -q package", &[Builds]),
            ("make", &[Builds]),
            ("make lint", &[Checks]),
            ("make testimony", &[]),
            ("cmake -S . -B out\ncmake --build out", &[Builds]),
            ("docker build -t shop .", &[Builds]),
            ("facile test .", &[Tries]),
            ("cargo \\\n  test", &[Tries]),
            ("bats tests", &[Tries]),
            ("ls target", &[]),
        ] {
            assert_eq!(does(command), expected, "{command}");
        }
    }

    /// `app` uses `core`; `tools` uses nothing.
    fn shop() -> (PathBuf, Packages) {
        let dir = std::env::temp_dir().join(format!("vyron-makers-{}", std::process::id()));
        let graph = Graph {
            left_out: 0,
            nodes: [
                "app/src/main.rs",
                "core/src/lib.rs",
                "tools/src/lib.rs",
                "site/pages.ry",
                "scripts/size.py",
            ]
            .into_iter()
            .map(|file| Node {
                file: file.into(),
                lines: 1,
            })
            .collect(),
            edges: vec![(0, 1)],
        };
        for name in ["app", "core", "tools"] {
            std::fs::create_dir_all(dir.join(name)).unwrap();
            let text = format!("[package]\nname = \"shop-{name}\"\n");
            std::fs::write(dir.join(name).join("Cargo.toml"), text).unwrap();
        }
        let packages = Packages::of(&dir, &graph);
        (dir, packages)
    }

    #[test]
    fn a_command_is_about_the_packages_it_names_and_what_they_use() {
        let (dir, packages) = shop();
        let covered = |command: &str| {
            let about = of_commands(command, "");
            [
                "app/src/main.rs",
                "core/src/lib.rs",
                "tools/src/lib.rs",
                "site/pages.ry",
                "scripts/size.py",
            ]
            .map(|file| about.iter().any(|a| a.covers(Path::new(file), &packages)))
        };
        let build = "cargo build --release -p shop-app";
        assert_eq!(covered(build), [true, true, false, false, false]);
        let all = "cargo test --workspace --exclude shop-tools";
        assert_eq!(covered(all), [true, true, false, false, false]);
        // What it uses is not read again.
        let one = "cargo clippy --package=shop-app";
        assert_eq!(covered(one), [true, false, false, false, false]);
        let other = "cargo test --manifest-path tools/Cargo.toml";
        assert_eq!(covered(other), [false, false, true, false, false]);
        let site = "cd site && facile test .";
        assert_eq!(covered(site), [false, false, false, true, false]);
        assert_eq!(covered("cd ../.. && make"), [true; 5]);
        let there = of_commands("facile test .", "./site");
        assert!(there[0].covers(Path::new("site/pages.ry"), &packages));
        assert!(!there[0].covers(Path::new("pages.ry"), &packages));
        let tests = "cargo test -p shop-app";
        assert_eq!(covered(tests), [true, false, false, false, false]);
        let none = "cargo build -p unknown";
        assert_eq!(covered(none), [false; 5]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
