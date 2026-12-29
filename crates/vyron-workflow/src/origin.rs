//! Where what a step makes comes from: the commit of the project, what was
//! in no commit, the commands, and the programs they name.

use crate::file::{Act, Step};
use crate::print::Files;
use crate::run::With;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_artifacts::{MOST_NAMED, Origin, Ran, Tool};
use vyron_core::process::find;
use vyron_filesystem::toolchain;
use vyron_git::Repo;
use vyron_git::apart::Apart;

/// The most programs told of the commands that led to some files.
const MOST_TOOLS: usize = 20;
/// The longest a program is, to be known by its content.
const LARGEST: u64 = 512 * 1024 * 1024;
/// How much of what a program says of its version is kept.
const LONGEST: usize = 100;

/// Where the project is before a step starts.
pub(crate) struct Ground {
    repo: Repo,
    apart: Apart,
}

/// Looks at it; nothing outside of a repository, or when Git is not there.
pub(crate) fn ground(root: &Path) -> Option<Ground> {
    let repo = Repo::discover(root)?;
    let apart = repo.apart().ok()?;
    Some(Ground { repo, apart })
}

/// Where what the last of these steps just made comes from. `steps`: those
/// that led there, in their order.
pub(crate) fn origin(
    steps: &[&Step],
    with: &With,
    before: Option<Ground>,
    stop: &AtomicBool,
) -> Origin {
    let root = with.root;
    let commands: Vec<Ran> = steps
        .iter()
        .filter_map(|step| match &step.act {
            Act::Command(command) => Some(Ran {
                step: step.id.clone(),
                command: command.clone(),
            }),
            Act::Check(_) | Act::Extension(_) => None,
        })
        .collect();
    let (commit, unsaved) = before.map_or_else(Default::default, |ground| {
        let after = ground.repo.apart().ok();
        // Changed while the step ran: nobody knows what it read.
        let still = after
            .as_ref()
            .is_some_and(|a| a.commit == ground.apart.commit);
        let mut files = ground.apart.files;
        files.extend(after.into_iter().flat_map(|after| after.files));
        files.sort();
        files.dedup();
        let project = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let above = ground.repo.relative(&project).unwrap_or_default();
        let above = above.to_string_lossy().replace('\\', "/");
        let mut unsaved = Vec::new();
        for file in files {
            // From the project, which may be a folder of the repository.
            let inside = match &*above {
                "" => Some(&*file),
                above => file.strip_prefix(above).and_then(|f| f.strip_prefix('/')),
            };
            match inside {
                Some(inside) if steps.iter().any(|step| makes(step, inside)) => {}
                Some(inside) => unsaved.push(inside.to_owned()),
                None => unsaved.push(file),
            }
        }
        (ground.apart.commit.filter(|_| still), unsaved)
    });
    let tools = tools(&commands, with, stop);
    Origin {
        commit,
        unsaved_in_all: unsaved.len(),
        unsaved: unsaved.into_iter().take(MOST_NAMED).collect(),
        commands,
        tools,
        system: match &with.room {
            Some(room) => room.name(),
            None => format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        },
    }
}

/// Whether a step says it writes this.
fn makes(step: &Step, file: &str) -> bool {
    let inside = step.inside.iter().map(|i| Files::new(i.writes.clone()));
    step.makes.holds(file) || step.keep.holds(file) || inside.into_iter().any(|f| f.holds(file))
}

/// Whether this was made elsewhere than on a computer: its system is then the
/// name of that place.
pub(crate) fn is_elsewhere(origin: &Origin) -> bool {
    origin.system.starts_with("container ")
}

/// The programs that the commands name, where they run, each once.
fn tools(commands: &[Ran], with: &With, stop: &AtomicBool) -> Vec<Tool> {
    let With { root, may, .. } = *with;
    // The files of another place cannot be read from here.
    let here = with.room.is_none();
    let mut all: Vec<Tool> = Vec::new();
    for program in commands.iter().flat_map(|ran| programs(&ran.command)) {
        let program = named(&program);
        let mut add = |name: &str, version: &dyn Fn() -> Option<String>| {
            let known = all.iter().any(|tool| tool.name == name);
            if !known && all.len() < MOST_TOOLS && !stop.load(Ordering::Relaxed) && may() {
                all.push(Tool {
                    name: name.to_owned(),
                    version: version(),
                });
            }
        };
        if program.contains(['/', '\\']) {
            // One of the project is known by its commit.
            let path = Path::new(&program);
            if path.is_absolute() && !path.starts_with(root) {
                add(&program, &|| here.then(|| content(path, stop)).flatten());
            }
            continue;
        }
        let asked = questions(&program);
        for (name, question) in asked {
            add(name, &|| {
                toolchain::answer(question, root, &QUIET, with.room.clone(), stop, may)
                    .and_then(|said| version_in(name, &said))
            });
        }
        if asked.is_empty() && !SMALL.contains(&&*program) {
            match find(&program).filter(|_| here) {
                Some(path) => add(&program, &|| content(&path, stop)),
                None if !here => add(&program, &|| None),
                None => {}
            }
        }
    }
    all
}

/// They bring nothing, even when they would before they answer.
const QUIET: [(&str, &str); 4] = [
    ("RUSTUP_AUTO_INSTALL", "0"),
    ("MISE_AUTO_INSTALL", "false"),
    ("GOPROXY", "off"),
    ("COREPACK_ENABLE_NETWORK", "0"),
];

/// The words of a shell, and the small programs of every system: what they
/// do does not change from a version to the next.
const SMALL: [&str; 45] = [
    ".", ":", "[", "call", "cat", "cd", "chmod", "copy", "cp", "del", "do", "done", "echo", "elif",
    "else", "exit", "export", "false", "fi", "find", "for", "grep", "if", "ln", "ls", "md",
    "mkdir", "move", "mv", "printf", "rd", "rem", "ren", "rm", "rmdir", "sed", "set", "sleep",
    "test", "then", "touch", "true", "type", "while", "xcopy",
];

/// What to ask to know the version of a program, and of those it runs; none
/// for one that is not known: it is not run to see.
fn questions(program: &str) -> &'static [(&'static str, &'static str)] {
    match program {
        "cargo" => &[("rustc", "rustc --version"), ("cargo", "cargo --version")],
        "rustc" => &[("rustc", "rustc --version")],
        "node" => &[("node", "node --version")],
        "npm" | "npx" => &[("node", "node --version"), ("npm", "npm --version")],
        "pnpm" => &[("node", "node --version"), ("pnpm", "pnpm --version")],
        "yarn" => &[("node", "node --version"), ("yarn", "yarn --version")],
        "bun" | "bunx" => &[("bun", "bun --version")],
        "deno" => &[("deno", "deno --version")],
        "python" => &[("python", "python --version")],
        "python3" => &[("python3", "python3 --version")],
        "pip" => &[("pip", "pip --version")],
        "pip3" => &[("pip3", "pip3 --version")],
        "uv" => &[("uv", "uv --version")],
        "go" => &[("go", "go version")],
        "cc" => &[("cc", "cc --version")],
        "gcc" => &[("gcc", "gcc --version")],
        "c++" => &[("c++", "c++ --version")],
        "g++" => &[("g++", "g++ --version")],
        "clang" => &[("clang", "clang --version")],
        "clang++" => &[("clang++", "clang++ --version")],
        "make" => &[("make", "make --version"), ("cc", "cc --version")],
        "ninja" => &[("ninja", "ninja --version")],
        "cmake" => &[("cmake", "cmake --version")],
        "java" => &[("java", "java -version")],
        "javac" => &[("javac", "javac -version")],
        "mvn" => &[("java", "java -version"), ("mvn", "mvn --version")],
        "gradle" => &[("java", "java -version"), ("gradle", "gradle --version")],
        "dotnet" => &[("dotnet", "dotnet --version")],
        "ruby" => &[("ruby", "ruby --version")],
        "bundle" => &[("ruby", "ruby --version"), ("bundle", "bundle --version")],
        "php" => &[("php", "php --version")],
        "composer" => &[("php", "php --version"), ("composer", "composer --version")],
        "swift" => &[("swift", "swift --version")],
        "dart" => &[("dart", "dart --version")],
        "flutter" => &[("flutter", "flutter --version")],
        "mix" | "elixir" => &[("elixir", "elixir --version")],
        "zig" => &[("zig", "zig version")],
        "rythme" => &[("rythme", "rythme --version")],
        "facile" => &[("facile", "facile --version")],
        "docker" => &[("docker", "docker --version")],
        _ => &[],
    }
}

/// The version in what a program says of itself: its first line that has a
/// number, without its name.
fn version_in(name: &str, said: &str) -> Option<String> {
    let line = said.lines().map(str::trim);
    let line = line
        .into_iter()
        .find(|l| l.contains(|c: char| c.is_ascii_digit()))?;
    let rest = line.strip_prefix(name).unwrap_or(line).trim_start();
    Some(rest.chars().take(LONGEST).collect())
}

/// What a program is, by its content: the first digits of its print.
fn content(path: &Path, stop: &AtomicBool) -> Option<String> {
    let mut file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > LARGEST {
        return None;
    }
    let mut sum = Sha256::new();
    let mut some = vec![0; 128 * 1024];
    loop {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        match std::io::Read::read(&mut file, &mut some) {
            Ok(0) => break,
            Ok(read) => sum.update(&some[..read]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    let print = sum.finalize();
    let print: String = print[..8].iter().map(|b| format!("{b:02x}")).collect();
    Some(format!("sha256 {print}"))
}

/// A program as it is known: without what Windows writes after its name.
fn named(program: &str) -> String {
    let low = program.to_ascii_lowercase();
    let short = [".exe", ".cmd", ".bat"]
        .iter()
        .find_map(|e| low.strip_suffix(e));
    match short.filter(|_| cfg!(windows)) {
        Some(short) => program[..short.len()].to_owned(),
        None => program.to_owned(),
    }
}

/// The programs that a command for the shell starts, as far as its text says
/// them: the first word of each of its parts.
fn programs(command: &str) -> Vec<String> {
    let mut all = Vec::new();
    let mut first = true;
    for word in words(command) {
        let Some(word) = word else {
            first = true;
            continue;
        };
        if !first {
            continue;
        }
        // A variable for it, or what only starts another one.
        let sets = word.split_once('=').is_some_and(|(name, _)| {
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        });
        if sets || STARTERS.contains(&&*word) {
            continue;
        }
        first = false;
        all.push(word);
    }
    all
}

/// They start the program that comes after them, or are followed by a
/// command of their own.
const STARTERS: [&str; 14] = [
    "!", "command", "do", "elif", "else", "env", "exec", "if", "nice", "sudo", "then", "time",
    "until", "while",
];

/// The words of a command, and none where another command begins.
fn words(command: &str) -> Vec<Option<String>> {
    let mut all = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some(_), c) => word.get_or_insert_default().push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, '\\') if !cfg!(windows) => {
                // The end of a line is taken away with it.
                if let Some(next) = chars.next().filter(|c| *c != '\n') {
                    word.get_or_insert_default().push(next);
                }
            }
            (None, '&' | '|' | ';' | '\n' | '(' | ')' | '{' | '}') => {
                all.extend(word.take().map(Some));
                all.push(None);
            }
            (None, c) if c.is_whitespace() => all.extend(word.take().map(Some)),
            (None, c) => word.get_or_insert_default().push(c),
        }
    }
    all.extend(word.map(Some));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_programs_of_a_command_are_named() {
        for (command, programs_are) in [
            ("cargo build --release", vec!["cargo"]),
            ("mkdir -p dist && cc -o dist/a a.c", vec!["mkdir", "cc"]),
            (
                "CC=clang make -j4; ./dist/a | tee log",
                vec!["make", "./dist/a", "tee"],
            ),
            ("cd web && (npm ci || exit 1)", vec!["cd", "npm", "exit"]),
            ("time nice env A=1 go build ./...", vec!["go"]),
            ("\"my tool\" 'a && b' x", vec!["my tool"]),
            ("if test -f a; then zip a; fi", vec!["test", "zip", "fi"]),
            ("", vec![]),
            ("&&", vec![]),
        ] {
            assert_eq!(programs(command), programs_are, "{command}");
        }
    }

    #[test]
    fn a_program_says_its_version_without_its_name() {
        for (name, said, version) in [
            (
                "rustc",
                "rustc 1.100.1 (a 2026-11-01)\n",
                "1.100.1 (a 2026-11-01)",
            ),
            ("node", "v24.1.0\n", "v24.1.0"),
            ("gradle", "\n-----\nGradle 9.1\n-----", "Gradle 9.1"),
            (
                "cc",
                "cc (Ubuntu 13.3.0) 13.3.0\nCopyright",
                "(Ubuntu 13.3.0) 13.3.0",
            ),
        ] {
            assert_eq!(version_in(name, said).as_deref(), Some(version));
        }
        assert_eq!(version_in("x", "not found"), None);
        let long = "1".repeat(4_000);
        assert_eq!(version_in("x", &long).unwrap().len(), LONGEST);
    }

    #[test]
    fn one_nobody_knows_is_known_by_its_content_and_not_run() {
        let place = std::env::temp_dir().join(format!("vyron-origin-{}", std::process::id()));
        std::fs::write(&place, "a program").unwrap();
        let command = format!("\"{}\" x && ./inside && echo done", place.display());
        let ran = Ran {
            step: "a".into(),
            command,
        };
        let go = AtomicBool::new(false);
        let root = std::env::temp_dir().join("shop");
        let with = With {
            root: &root,
            exclude: &Default::default(),
            may: &|| true,
            keys: &Default::default(),
            answers: None,
            passed: None,
            shelf: None,
            wall: None,
            room: None,
            checks: None,
            told: &[],
        };
        let all = tools(&[ran.clone(), ran], &with, &go);
        assert_eq!(all.len(), 1, "{all:?}");
        let print = "sha256 8a7fa3e9a3e2a5d8";
        assert_eq!(all[0].version.as_deref().map(str::len), Some(print.len()));
        std::fs::remove_file(&place).unwrap();
    }
}
