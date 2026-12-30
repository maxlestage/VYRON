//! What the compilers say is wrong, read line after line: each family writes
//! it its own way, most with the place first.

use super::{Problem, Weight};
use crate::observatory::shown;
use crate::pattern::fixed;
use regex::{Captures, Regex};
use std::collections::{HashSet, VecDeque};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use vyron_core::process;

/// The most problems kept of a build: the first ones cause the others.
const MOST: usize = 200;

/// The longest message kept, in characters.
const LONGEST: usize = 500;

/// A line longer than that is a program, or data: nobody says so much.
const LONGEST_LINE: usize = 4000;

/// How many of its last lines are kept, for a build that says no place.
const TAIL: usize = 30;

/// A file with its extension: no compiler writes a place without one, but for
/// the name a makefile has.
const FILE: &str = r#"(?P<f>(?:[A-Za-z]:[\\/])?[^\s:()\[\]"'<>|*?](?:[^:()\[\]"'<>|*?]*[^\s:()\[\]"'<>|*?])?\.[A-Za-z0-9_+]+|(?:[^\s:]*/)?[Mm]akefile)"#;

/// How they say how much it weighs: GCC and Clang speak the language of the
/// computer.
const WEIGHT: &str = r"(?P<w>(?:fatal )?error|(?i:warning)|Error|note|erreur(?: fatale)?|attention|avertissement|aviso|advertencia|(?:schwerwiegender )?Fehler|Warnung)";

fn with(text: &str) -> Regex {
    fixed(&text.replace("FILE", FILE).replace("WEIGHT", WEIGHT))
}

macro_rules! ways {
    ($($(#[$doc:meta])* $name:ident = $text:expr;)*) => {
        $($(#[$doc])* static $name: LazyLock<Regex> = LazyLock::new(|| with($text));)*
    };
}

ways! {
    /// `a.c:2:31: error: …` of GCC, Clang, Swift, Zig, Dart; `A.java:3: error:
    /// …` of Java; `a.ts:1:7 - error TS2322: …` of TypeScript.
    PLACE_FIRST = r"^\s*(?:\d+>)?FILE:(?P<l>\d+)(?:[:.](?P<c>\d+))?(?:-[\d:]+)?\s*(?::|-)\s*WEIGHT\b\s*(?P<k>\[[\w-]+\]|[A-Z]{1,6}[-_]?\d+)?\s*:?\s*(?P<m>.*)$";
    /// `ruby: a.rb:3: syntax error, unexpected …`.
    OF_RUBY = r"^(?:ruby: )?FILE:(?P<l>\d+)(?:[:.](?P<c>\d+))?(?:-[\d.]+)?: (?P<m>syntax errors?\b.*)$";
    /// `a.ts(1,7): error TS2322: …` of TypeScript, `Program.cs(2,9): error
    /// CS0029: … [shop.csproj]` of .NET and of Visual C++.
    IN_BRACKETS = r"^\s*(?:\d+>)?FILE\((?P<l>\d+)(?:,(?P<c>\d+))?(?:,\d+,\d+)?\)\s*:\s*WEIGHT\b\s*(?P<k>[A-Za-z]+\d+)?\s*:\s*(?P<m>.*?)(?:\s+\[[^\[\]]+proj\])?$";
    /// `./main.go:7:14: undefined: total`.
    OF_GO = r"^(?:vet: )?(?P<f>[^\s:][^:]*\.go):(?P<l>\d+)(?::(?P<c>\d+))?: (?P<m>.+)$";
    /// `[ERROR] /shop/Till.java:[3,24] …` of Maven.
    OF_MAVEN = r"^\[(?P<w>ERROR|WARNING)\] (?:file://)?FILE:\[(?P<l>\d+)(?:,(?P<c>\d+))?\] (?P<m>.+)$";
    /// `[error] /shop/Till.scala:3:24: …` of sbt.
    OF_SBT = r"^\[(?P<w>error|warn)\] FILE:(?P<l>\d+)(?::(?P<c>\d+))?: (?P<m>.+)$";
    /// `e: file:///shop/Till.kt:3:24 …` of Kotlin.
    OF_KOTLIN = r"^(?P<w>[ew]): (?:file://)?FILE:(?:(?P<l>\d+):(?P<c>\d+):?| \((?P<l2>\d+), (?P<c2>\d+)\):) (?P<m>.+)$";
    /// `  error - bin/a.dart:2:11 - … - unused_import` of the Dart analyzer.
    OF_DART = r"^\s*(?P<w>error|warning) [-•] FILE:(?P<l>\d+):(?P<c>\d+) [-•] (?P<m>.+) [-•] (?P<k>\w+)$";
    /// `src/a.ts (3:8): …` of Rollup, after `[!] RollupError: ` or not.
    OF_ROLLUP = r"^(?:\[!\] (?:\w+: )?)?FILE \((?P<l>\d+):(?P<c>\d+)\): (?P<m>.+)$";
    /// `a.sh: line 3: …`.
    OF_SHELL = r"^FILE: (?:line|ligne|línea) (?P<l>\d+): (?P<m>.+)$";
    /// `PHP Parse error:  … in a.php on line 2`.
    OF_PHP = r"^(?:PHP )?(?P<w>Parse error|Fatal error|Warning): +(?P<m>.+) in FILE on line (?P<l>\d+)$";
    /// `** (CompileError) lib/shop.ex:4: …` of Elixir.
    OF_ELIXIR = r"^\*\* \((?P<k>\w+)\) FILE:(?P<l>\d+)(?::(?P<c>\d+))?: (?P<m>.+)$";

    /// `error[E0308]: mismatched types`: its place comes below.
    HEAD = r"^ {0,4}(?P<w>error|warning)(?:\[(?P<k>[\w-]+)\])?: (?P<m>.+)$";
    /// `✘ [ERROR] …` of esbuild: its place comes below.
    HEAD_OF_ESBUILD = r"^\S \[(?P<w>ERROR|WARNING)\] (?P<m>.+)$";
    /// `  --> src/main.rs:3:9` of Rust and Rythme, `└─ lib/shop.ex:4:9` of
    /// Elixir, `╭─[ src/a.js:2:21 ]` of Vite, or the place alone on its line.
    BELOW = r"^\s*(?:(?:-->|└─|┌─|╭─\[)\s*|\s)FILE:(?P<l>\d+)(?::(?P<c>\d+))?(?: ?\]|:.*)?$";
    /// `[UNRESOLVED_IMPORT] Could not resolve …` of Rolldown, that builds for
    /// Vite: its place is on the next line, or it is something else.
    CODED = r"^ {0,4}\[(?P<k>[A-Z][A-Z_]{2,})\] (?P<m>.+)$";
    /// ``F401 [*] `os` imported but unused`` of Ruff, and its place below too.
    CODED_OF_RUFF = r"^(?P<k>[A-Z]{1,5}\d{2,5}|invalid-syntax):?(?: \[\*\])? (?P<m>.+)$";
    /// `src/a.js:2:5 lint/suspicious/noDebugger  FIXABLE  ━━━` of Biome: what
    /// is wrong is below.
    OF_BIOME = r"^FILE:(?P<l>\d+):(?P<c>\d+) (?P<k>[a-z]+(?:/\w+)*)(?: +FIXABLE)? +━+$";
    /// `1798600273054 ERROR "src/A.svelte" 1:23 "…"` of svelte-check.
    OF_SVELTE = r#"^\d+ (?P<w>ERROR|WARNING) "FILE" (?P<l>\d+):(?P<c>\d+) "(?P<m>.+)"$"#;
    /// `ERROR in ./src/a.js` of Rspack: the reasons come, then `╭─[2:13]`.
    OF_RSPACK = r"^(?P<w>ERROR|WARNING) in FILE$";
    REASON = r"^\s*(?:╰─▶\s*)?(?P<w>[×⚠!])\s+(?P<m>.+)$";
    PLACE_ALONE = r"^\s*╭─\[(?P<l>\d+):(?P<c>\d+)\]$";

    /// `  File "a.py", line 2`: what is wrong comes below, last.
    ABOVE_OF_PYTHON = r#"^\s*File "(?P<f>[^"<>]+)", lines? (?P<l>\d+)(?:-\d+)?(?:, characters (?P<c>\d+)-\d+:)?"#;
    /// `SyntaxError: invalid syntax`.
    END_OF_PYTHON = r"^(?P<k>\w*(?:Error|Exception|Warning))\b[^:]*: (?P<m>.+)$";
    /// `CMake Error at CMakeLists.txt:4 (message):`: what is wrong is below.
    OF_CMAKE = r"^CMake (?P<w>Error|Warning|Deprecation Warning)(?: \(dev\))? at FILE:(?P<l>\d+) .*:$";
    /// `ERROR in ./src/a.ts 3:8` of webpack, which now has a code too: what is
    /// wrong is below.
    OF_WEBPACK = r"^(?P<w>ERROR|WARNING)(?:\[\w+\])? in FILE[ :](?P<l>\d+):(?P<c>\d+)(?:-[\d:]+)?$";
    /// `[tsl] ERROR in /shop/src/a.ts(3,8)` of its TypeScript.
    OF_TS_LOADER = r"^\[tsl\] (?P<w>ERROR|WARNING) in FILE\((?P<l>\d+),(?P<c>\d+)\)$";

    /// A file alone on its line, above its problems, of ESLint.
    FILE_ALONE = r"^FILE$";
    /// `  3:5  error  'x' is not defined  no-undef`; a sign for Stylelint.
    ROW_OF_ESLINT = r"^\s+(?P<l>\d+):(?P<c>\d+)\s+(?P<w>error|warning|[×✖⚠])\s+(?P<m>.+?)(?:\s{2,}(?P<k>\S+))?$";

    /// Where `make` goes: what it says next is written from there.
    ENTERS = r#"^\S*make(?:\.exe)?(?:\[\d+\])?\s?: (?:Entering directory|on entre dans le répertoire|se entra en el directorio|(?P<out>Leaving directory|on quitte le répertoire|se sale del directorio)) [`'"«]\s*(?P<f>.+?)\s*['"»]\.?$"#;
    /// `undefined reference to …` of the linker, whose place is a program.
    OF_LINKER = r"undefined reference to|undefined symbols? |unresolved external symbol|cannot find -l";
}

/// Those that say all on one line.
static WHOLE: [&LazyLock<Regex>; 13] = [
    &OF_SVELTE,
    &OF_RUBY,
    &PLACE_FIRST,
    &IN_BRACKETS,
    &OF_GO,
    &OF_MAVEN,
    &OF_SBT,
    &OF_KOTLIN,
    &OF_DART,
    &OF_ROLLUP,
    &OF_SHELL,
    &OF_PHP,
    &OF_ELIXIR,
];

/// What a build that failed says of itself: the reasons are elsewhere.
const ABOUT_ITSELF: [&str; 7] = [
    "could not compile",
    "aborting due to",
    "emit-module command failed",
    "generated ",
    "build failed",
    "fatalError",
    "Recipe `",
];

/// Reads what a build says, line after line.
#[derive(Default)]
pub struct Reader {
    problems: Vec<Found>,
    seen: HashSet<(Weight, String, String, usize, usize)>,
    more: usize,
    /// What is wrong, its place not said yet.
    head: Option<Problem>,
    /// A place, what is wrong there not said yet.
    place: Option<Problem>,
    /// Whether that place is one of Python, whose reason comes last.
    of_python: bool,
    /// What Rolldown says is wrong, when the line before was so.
    coded: Option<Problem>,
    /// The file Rspack says something of.
    named: Option<Problem>,
    /// It said that the build failed: what it said before was not why.
    failed: bool,
    /// The file the rows that come are about.
    file: Option<String>,
    /// Where `make` is, and where it goes back to.
    entered: Vec<PathBuf>,
    tail: VecDeque<String>,
}

struct Found {
    problem: Problem,
    /// Where `make` was.
    from: Option<PathBuf>,
}

impl Reader {
    /// Reads a line.
    pub fn line(&mut self, line: &str) {
        let line = shown(line);
        let line = line.trim_end();
        if line.trim().is_empty() {
            return;
        }
        if self.tail.len() == TAIL {
            self.tail.pop_front();
        }
        self.tail.push_back(line.chars().take(LONGEST).collect());
        if line.len() > LONGEST_LINE {
            return;
        }
        self.failed |= line.contains("Build failed");
        if let Some(mut coded) = self.coded.take()
            && let Some(c) = BELOW.captures(line)
        {
            let place = problem(&c);
            (coded.file, coded.line, coded.column) = (place.file, place.line, place.column);
            return self.found(coded);
        }
        if let Some(mut problem) = self.place.take() {
            if !self.of_python {
                match REASON.captures(line) {
                    None => problem.message = line.trim().to_owned(),
                    Some(c) => {
                        problem.message = text(&c, "m").to_owned();
                        if text(&c, "w") == "!" {
                            problem.weight = Weight::Warning;
                        }
                    }
                }
                return self.found(problem);
            }
            if let Some(c) = END_OF_PYTHON.captures(line) {
                problem.message = format!("{}: {}", &c["k"], &c["m"]);
                return self.found(problem);
            }
            self.place = Some(problem);
        }
        if let Some(c) = WHOLE.iter().find_map(|way| way.captures(line)) {
            self.let_go();
            // What leads to a problem is not another one.
            if text(&c, "w") == "note" {
                return;
            }
            let problem = problem(&c);
            // GHC says it on the next line.
            if problem.message.is_empty() {
                self.of_python = false;
                self.place = Some(problem);
                return;
            }
            return self.found(problem);
        }
        if let Some(c) = HEAD
            .captures(line)
            .or_else(|| HEAD_OF_ESBUILD.captures(line))
        {
            self.let_go();
            self.head = Some(problem(&c));
            return;
        }
        if let Some(c) = OF_CMAKE
            .captures(line)
            .or_else(|| OF_WEBPACK.captures(line))
            .or_else(|| OF_TS_LOADER.captures(line))
            .or_else(|| OF_BIOME.captures(line))
        {
            self.let_go();
            self.of_python = false;
            self.place = Some(problem(&c));
            return;
        }
        if let Some(c) = ABOVE_OF_PYTHON.captures(line) {
            self.of_python = true;
            self.place = Some(problem(&c));
            return;
        }
        if self.head.is_some()
            && let Some(c) = BELOW.captures(line)
            && let Some(mut head) = self.head.take()
        {
            let place = problem(&c);
            (head.file, head.line, head.column) = (place.file, place.line, place.column);
            return self.found(head);
        }
        if let Some(c) = CODED_OF_RUFF.captures(line) {
            self.coded = Some(problem(&c));
            return;
        }
        if let Some(c) = CODED.captures(line) {
            let mut coded = problem(&c);
            if !self.failed {
                coded.weight = Weight::Warning;
            }
            self.coded = Some(coded);
            return;
        }
        if let Some(c) = OF_RSPACK.captures(line) {
            self.named = Some(problem(&c));
            return;
        }
        if let Some(named) = &mut self.named {
            if let Some(c) = REASON.captures(line) {
                named.message = text(&c, "m").to_owned();
                return;
            }
            if let Some(c) = PLACE_ALONE.captures(line) {
                let place = problem(&c);
                let named = Problem {
                    line: place.line,
                    column: place.column,
                    ..named.clone()
                };
                self.named = None;
                return self.found(named);
            }
        }
        if let Some(c) = ENTERS.captures(line) {
            match c.name("out") {
                Some(_) => drop(self.entered.pop()),
                None => self.entered.push(PathBuf::from(&c["f"])),
            }
        } else if FILE_ALONE.is_match(line) {
            self.file = Some(line.to_owned());
        } else if let Some(file) = &self.file
            && let Some(c) = ROW_OF_ESLINT.captures(line)
        {
            let file = file.clone();
            self.found(Problem {
                file,
                ..problem(&c)
            });
        } else if OF_LINKER.is_match(line) {
            self.found(Problem {
                weight: Weight::Error,
                code: String::new(),
                message: line.trim().to_owned(),
                file: String::new(),
                line: 0,
                column: 0,
            });
        }
    }

    /// The problem whose place never came has none.
    fn let_go(&mut self) {
        if let Some(head) = self.head.take() {
            self.found(head);
        }
    }

    fn found(&mut self, mut problem: Problem) {
        let message = &problem.message;
        if problem.file.is_empty() && ABOUT_ITSELF.iter().any(|a| message.contains(a)) {
            return;
        }
        if problem.message.chars().count() > LONGEST {
            problem.message = problem.message.chars().take(LONGEST).collect::<String>() + "…";
        }
        let place = (problem.file.clone(), problem.line, problem.column);
        let message = problem.message.clone();
        if !(self.seen).insert((problem.weight, message, place.0, place.1, place.2)) {
            return;
        }
        // An error has its place even after two hundred warnings.
        let of_weight = |f: &&Found| f.problem.weight == problem.weight;
        if self.problems.iter().filter(of_weight).count() >= MOST {
            self.more += 1;
            return;
        }
        let from = self.entered.last().cloned();
        self.problems.push(Found { problem, from });
    }

    /// How many errors it said until now.
    pub fn errors(&self) -> usize {
        let errors = self.problems.iter();
        errors.filter(|f| f.problem.weight == Weight::Error).count()
    }

    /// What it said last.
    pub fn last_lines(&self) -> impl Iterator<Item = &str> {
        self.tail.iter().map(String::as_str)
    }

    /// The problems, errors first, how many more there were, and the last
    /// lines when the build failed without a word on where. `folder` is where
    /// it ran, in the project `root`.
    pub fn finish(mut self, folder: &Path, root: &Path, ok: bool) -> (Vec<Problem>, usize, String) {
        self.let_go();
        let placed = |f: &Found| f.problem.weight == Weight::Error && f.problem.line > 0;
        let has_place = self.problems.iter().any(placed);
        let mut problems: Vec<Problem> = Vec::new();
        for Found { mut problem, from } in self.problems {
            // One without a place says what the others did, or is about the
            // build itself.
            if problem.line == 0 && (has_place || problem.weight == Weight::Warning) {
                continue;
            }
            if !problem.file.is_empty() {
                let from = from.as_deref().unwrap_or(folder);
                problem.file = in_project(&problem.file, from, folder, root);
            }
            problems.push(problem);
        }
        // `a.c` and `/shop/a.c` were the same place.
        let mut seen = HashSet::new();
        problems.retain(|p| {
            let place = (p.file.clone(), p.line, p.column);
            seen.insert((p.weight, p.message.clone(), place))
        });
        problems.sort_by_key(|p| p.weight == Weight::Warning);
        let tail = Vec::from(self.tail).join("\n");
        let silent = !ok
            && !problems
                .iter()
                .any(|p| p.weight == Weight::Error && p.line > 0);
        (
            problems,
            self.more,
            if silent { tail } else { String::new() },
        )
    }
}

fn text<'a>(c: &Captures<'a>, name: &str) -> &'a str {
    c.name(name).map_or("", |m| m.as_str())
}

fn problem(c: &Captures<'_>) -> Problem {
    let number = |name: &str| text(c, name).parse().unwrap_or(0);
    let weight = match text(c, "w").to_lowercase().as_str() {
        "warning"
        | "warn"
        | "w"
        | "attention"
        | "avertissement"
        | "aviso"
        | "advertencia"
        | "warnung"
        | "deprecation warning"
        | "⚠"
        | "!" => Weight::Warning,
        _ => Weight::Error,
    };
    Problem {
        weight,
        code: text(c, "k").trim_matches(['[', ']']).to_owned(),
        message: text(c, "m").trim().to_owned(),
        file: text(c, "f").to_owned(),
        line: number("l").max(number("l2")),
        column: number("c").max(number("c2")),
    }
}

/// A file as a tool wrote it, from the root of the project when it is one of
/// its own. A tool writes it from where it runs, from the folder it builds in,
/// or from the root of what holds the project.
fn in_project(written: &str, from: &Path, folder: &Path, root: &Path) -> String {
    let path = Path::new(written);
    // On Windows the root may start with `\\?\`, which no program writes.
    let plain = process::plain(root);
    let (mut folders, whole) = (vec![from.to_path_buf()], path.is_absolute());
    if !whole {
        folders.push(folder.join("build"));
        let above = folder.ancestors().take_while(|a| a.starts_with(root));
        folders.extend(above.map(Path::to_path_buf));
    }
    for folder in folders {
        let there = without_dots(&if whole {
            path.to_path_buf()
        } else {
            folder.join(path)
        });
        let inside = there
            .strip_prefix(root)
            .or_else(|_| there.strip_prefix(&plain));
        let Ok(inside) = inside else { continue };
        if root.join(inside).is_file() {
            return inside.to_string_lossy().replace('\\', "/");
        }
    }
    written.to_owned()
}

/// Without `.` and `..`, which the names of a project do not have.
fn without_dots(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}
