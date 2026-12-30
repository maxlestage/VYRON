//! The rules a project gives its own architecture: which of its folders may
//! use which. They are written in `.vyron/architecture.toml`, shared with the
//! code, and checked on the links that [`Graph`] reads.
//!
//! ```toml
//! format = 1
//!
//! [[rule]]
//! from = ["src/ui"]
//! never = ["src/database"]
//! why = "The window asks the services."
//! ```

use crate::architecture::is_aside;
use crate::graph::Graph;
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Where they are, from the root of the project.
pub const FILE: &str = ".vyron/architecture.toml";
/// The one format there is.
const FORMAT: u32 = 1;

/// The rules of a project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    /// Each, in the order of the file.
    pub all: Vec<Rule>,
}

/// One of them: whom it is for, and what these may use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// The folders or the files it is for, as written.
    pub from: Vec<String>,
    /// What they may never use.
    pub never: Vec<String>,
    /// What they may use besides themselves, when that is all.
    pub only: Vec<String>,
    /// Why, for the person who breaks it.
    pub why: String,
}

/// What is wrong in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// Its line, from 1.
    pub line: usize,
    /// What.
    pub what: Wrong,
}

/// Why the file cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrong {
    /// It is not TOML, or has a word that means nothing here: what the reader
    /// says.
    Unread(String),
    /// It is of a format this VYRON does not know.
    Format,
    /// A rule says neither what is never used nor what alone is, or both.
    NeverOrOnly,
    /// A place is empty, or goes out of the project.
    Place(String),
}

/// A file that uses another against a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Broken {
    /// The rule, in [`Rules::all`].
    pub rule: usize,
    /// The file that uses, from the root.
    pub from: PathBuf,
    /// The file used.
    pub to: PathBuf,
    /// The line, from 1, that most likely says so.
    pub line: Option<usize>,
}

/// What the rules say of a project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Judged {
    /// The links against a rule.
    pub broken: Vec<Broken>,
    /// The places written in a rule where no file is, with their rule: a
    /// folder that was renamed, or a slip of the pen. That rule may look
    /// kept, and not be.
    pub nowhere: Vec<(usize, String)>,
}

impl Judged {
    /// Whether every rule is kept, and says something.
    pub fn is_fine(&self) -> bool {
        self.broken.is_empty() && self.nowhere.is_empty()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    format: toml::Spanned<u32>,
    #[serde(default)]
    rule: Vec<toml::Spanned<WrittenRule>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenRule {
    from: Vec<String>,
    #[serde(default)]
    never: Vec<String>,
    #[serde(default)]
    only: Vec<String>,
    #[serde(default)]
    why: String,
}

/// Whether a place stays in the project and names something.
fn is_place(place: &str) -> bool {
    let mut parts = place.trim_end_matches('/').split('/');
    !place.contains(['\\', ':']) && parts.all(|part| !matches!(part, "" | "." | ".."))
}

impl Rules {
    /// Reads the text of the file.
    pub fn read(text: &str) -> Result<Rules, Fault> {
        let line = |at: usize| {
            let before = text.get(..at).unwrap_or(text);
            before.matches('\n').count() + 1
        };
        let written: Written = toml::from_str(text).map_err(|e| Fault {
            line: line(e.span().map_or(0, |span| span.start)),
            what: Wrong::Unread(e.message().to_owned()),
        })?;
        let fault = |at: usize, what| Fault {
            line: line(at),
            what,
        };
        if *written.format.get_ref() != FORMAT {
            return Err(fault(written.format.span().start, Wrong::Format));
        }
        let mut all = Vec::new();
        for rule in written.rule {
            let at = rule.span().start;
            let rule = rule.into_inner();
            if rule.never.is_empty() == rule.only.is_empty() {
                return Err(fault(at, Wrong::NeverOrOnly));
            }
            let places = [&rule.from, &rule.never, &rule.only];
            let odd = places.into_iter().flatten().find(|place| !is_place(place));
            if let Some(odd) = odd {
                return Err(fault(at, Wrong::Place(odd.clone())));
            }
            if rule.from.is_empty() {
                return Err(fault(at, Wrong::Place(String::new())));
            }
            all.push(Rule {
                from: rule.from,
                never: rule.never,
                only: rule.only,
                why: rule.why.trim().to_owned(),
            });
        }
        Ok(Rules { all })
    }

    /// Those of a project; none when it has no such file.
    pub fn load(root: &Path) -> Result<Option<Rules>, Fault> {
        match std::fs::read_to_string(root.join(FILE)) {
            Ok(text) => Rules::read(&text).map(Some),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Fault {
                line: 1,
                what: Wrong::Unread(e.to_string()),
            }),
        }
    }

    /// What they say of the project in `root`, whose links are these. The
    /// tests are left out, those at the end of a Rust file too: they may use
    /// everything. Blocks: run it on a thread.
    pub fn check(&self, root: &Path, graph: &Graph) -> Judged {
        let mut judged = self.judge(graph);
        let mut last: Option<(PathBuf, String)> = None;
        judged.broken.retain_mut(|one| {
            if last.as_ref().is_none_or(|(file, _)| *file != one.from) {
                let text = std::fs::read_to_string(root.join(&one.from)).unwrap_or_default();
                last = Some((one.from.clone(), text));
            }
            let text = last.as_ref().map_or("", |(_, text)| text);
            let (code, tests) = without_tests(&one.from, text);
            one.line = line_of(code, &one.to);
            one.line.is_some() || line_of(tests, &one.to).is_none()
        });
        judged
    }

    /// The same, by the links only.
    fn judge(&self, graph: &Graph) -> Judged {
        let files: Vec<Option<String>> = graph
            .nodes
            .iter()
            .map(|node| (!is_aside(&node.file)).then(|| written(&node.file)))
            .collect();
        let mut judged = Judged::default();
        for (n, rule) in self.all.iter().enumerate() {
            for place in rule.from.iter().chain(&rule.never).chain(&rule.only) {
                let there = |file: &Option<String>| file.as_ref().is_some_and(|f| holds(place, f));
                if !files.iter().any(there) {
                    judged.nowhere.push((n, place.clone()));
                }
            }
            for &(a, b) in &graph.edges {
                let (Some(from), Some(to)) = (&files[a], &files[b]) else {
                    continue;
                };
                if rule.forbids(from, to) {
                    judged.broken.push(Broken {
                        rule: n,
                        from: graph.nodes[a].file.clone(),
                        to: graph.nodes[b].file.clone(),
                        line: None,
                    });
                }
            }
        }
        judged
            .broken
            .sort_by(|a, b| (a.rule, &a.from, &a.to).cmp(&(b.rule, &b.from, &b.to)));
        judged
    }

    /// The rules as a model is told them, a line each.
    pub fn told(&self) -> String {
        let list = |places: &[String]| places.join(", ");
        let mut out = String::new();
        for rule in &self.all {
            let from = list(&rule.from);
            let mut line = match rule.never.is_empty() {
                false => format!("- {from} never uses {}", list(&rule.never)),
                true => format!("- {from} uses only {}, and itself", list(&rule.only)),
            };
            if !rule.why.is_empty() {
                line.push_str(&format!(": {}", rule.why));
            }
            out.push_str(&line);
            out.push('\n');
        }
        out
    }
}

impl Rule {
    /// Whether the first file may not use the second.
    fn forbids(&self, from: &str, to: &str) -> bool {
        let any = |places: &[String], file: &str| places.iter().any(|place| holds(place, file));
        if !any(&self.from, from) {
            return false;
        }
        match self.only.is_empty() {
            true => any(&self.never, to),
            false => !any(&self.only, to) && !any(&self.from, to),
        }
    }
}

/// A file as the rules name it: from the root, with `/`.
fn written(file: &Path) -> String {
    let parts = file.components();
    let parts: Vec<_> = parts
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    parts.join("/")
}

/// Whether a place is this file, or a folder it is in. A `*` stands for
/// anything inside one name: `crates/*/src`.
fn holds(place: &str, file: &str) -> bool {
    let mut names = file.split('/');
    let mut wanted = place.trim_end_matches('/').split('/');
    wanted.all(|wanted| names.next().is_some_and(|name| is_like(wanted, name)))
}

fn is_like(wanted: &str, name: &str) -> bool {
    let mut parts = wanted.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else {
        return rest.is_empty();
    };
    for part in parts {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// The code of a file, and the tests that a Rust one has at its end.
fn without_tests<'a>(file: &Path, text: &'a str) -> (&'a str, &'a str) {
    let rust = file.extension().is_some_and(|ext| ext == "rs");
    let tests = text.find("\n#[cfg(test)]").filter(|_| rust);
    text.split_at(tests.unwrap_or(text.len()))
}

/// The line, from 1, where a file most likely names another it uses: the
/// first that imports something of its name.
fn line_of(text: &str, to: &Path) -> Option<usize> {
    let stem = |path: &Path| path.file_stem().map(|s| s.to_string_lossy().into_owned());
    // One that stands for its folder is named by it.
    let own =
        stem(to).filter(|s| !matches!(s.as_str(), "lib" | "mod" | "index" | "__init__" | "main"));
    let folder = || {
        let above = to.ancestors().skip(1).filter_map(Path::file_name);
        let mut above = above.map(|name| name.to_string_lossy().into_owned());
        above.find(|name| name != "src")
    };
    let name = own.or_else(folder)?;
    let names = [name.clone(), name.replace('-', "_")];
    let is_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let has = |line: &str| {
        names.iter().any(|name| {
            line.match_indices(name.as_str()).any(|(at, _)| {
                let after = &line[at + name.len()..];
                !is_word(line[..at].chars().next_back()) && !is_word(after.chars().next())
            })
        })
    };
    let brings = |line: &str| {
        let line = line.trim_start();
        let words = [
            "use ", "pub use ", "mod ", "pub mod ", "import ", "from ", "#include", "require",
            "using ",
        ];
        words.iter().any(|word| line.starts_with(word))
            || line.contains("require(")
            || line.contains(" from ")
            || line.contains("import(")
    };
    let line = |ok: &dyn Fn(&str) -> bool| text.lines().position(ok).map(|at| at + 1);
    line(&|one| brings(one) && has(one)).or_else(|| line(&has))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Node;

    fn graph(files: &[&str], edges: &[(usize, usize)]) -> Graph {
        Graph {
            nodes: files
                .iter()
                .map(|file| Node {
                    file: PathBuf::from(file),
                    lines: 1,
                })
                .collect(),
            edges: edges.to_vec(),
            left_out: 0,
        }
    }

    const RULES: &str = r#"
format = 1

[[rule]]
from = ["src/ui"]
never = ["src/database"]
why = "The window asks the services."

[[rule]]
from = ["src/core"]
only = ["src/text"]
"#;

    #[test]
    fn each_link_against_a_rule_is_told_once() {
        let rules = Rules::read(RULES).unwrap();
        let files = [
            "src/ui/window.py",
            "src/ui/tests/test_window.py",
            "src/database/base.py",
            "src/core/cart.py",
            "src/core/line.py",
            "src/text/words.py",
            "src/ui_old/a.py",
        ];
        let links = [(0, 2), (1, 2), (0, 3), (3, 4), (3, 5), (3, 0), (6, 2)];
        let judged = rules.judge(&graph(&files, &links));
        let broken = |rule, from: &str, to: &str| Broken {
            rule,
            from: from.into(),
            to: to.into(),
            line: None,
        };
        // Neither its tests nor a folder whose name starts the same.
        assert_eq!(
            judged.broken,
            [
                broken(0, "src/ui/window.py", "src/database/base.py"),
                broken(1, "src/core/cart.py", "src/ui/window.py"),
            ]
        );
        assert_eq!(judged.nowhere, []);
        assert!(!judged.is_fine());
        // A folder that was renamed: its rule says nothing any more.
        let judged = rules.judge(&graph(&["src/ui/window.py", "src/base/base.py"], &[(0, 1)]));
        assert_eq!(judged.broken, []);
        let nowhere: Vec<&str> = judged
            .nowhere
            .iter()
            .map(|(_, place)| place.as_str())
            .collect();
        assert_eq!(nowhere, ["src/database", "src/core", "src/text"]);
    }

    #[test]
    fn a_place_is_a_folder_a_file_or_names_alike() {
        for (place, file, wanted) in [
            ("src/ui", "src/ui/a.rs", true),
            ("src/ui/", "src/ui/a.rs", true),
            ("src/ui/a.rs", "src/ui/a.rs", true),
            ("src/ui", "src/ui.rs", false),
            ("src/ui", "lib/src/ui/a.rs", false),
            ("crates/*/src", "crates/core/src/a.rs", true),
            ("crates/shop-*", "crates/shop-ui/src/a.rs", true),
            ("crates/shop-*", "crates/shop/src/a.rs", false),
            ("src/*.sql.ts", "src/cart.sql.ts", true),
            ("src/*_*_test.py", "src/a_b_test.py", true),
            ("src/*_*_test.py", "src/a_test.py", false),
        ] {
            assert_eq!(holds(place, file), wanted, "{place} {file}");
        }
    }

    /// A slip of the pen is said, with its line: a rule that is not read
    /// would seem kept.
    #[test]
    fn what_is_wrong_is_said_with_its_line() {
        let fault = |text: &str| Rules::read(text).unwrap_err();
        assert_eq!(
            fault("format = 2\n"),
            Fault {
                line: 1,
                what: Wrong::Format
            }
        );
        let start = "format = 1\n\n[[rule]]\n";
        let both = format!("{start}from = [\"a\"]\nnever = [\"b\"]\nonly = [\"c\"]\n");
        assert_eq!(fault(&both).what, Wrong::NeverOrOnly);
        assert_eq!(
            fault(&format!("{start}from = [\"a\"]\n")).what,
            Wrong::NeverOrOnly
        );
        let typo = fault(&format!("{start}from = [\"a\"]\nnevr = [\"b\"]\n"));
        assert_eq!(typo.line, 5);
        assert!(matches!(typo.what, Wrong::Unread(why) if why.contains("nevr")));
        for odd in ["../a", "/a", "a//b", "", "C:/a", "a\\\\b"] {
            let text = format!("{start}from = [\"{odd}\"]\nnever = [\"b\"]\n");
            assert!(matches!(fault(&text).what, Wrong::Place(_)), "{odd}");
        }
        assert_eq!(Rules::read("format = 1\n").unwrap(), Rules::default());
        assert!(Rules::load(Path::new("/nowhere/at/all")).unwrap().is_none());
    }

    /// The tests at the end of a Rust file may use what its code may not.
    #[test]
    fn what_only_the_tests_of_a_file_use_breaks_nothing() {
        let root = std::env::temp_dir().join(format!("vyron-rules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src/ui")).unwrap();
        let write = |file: &str, text: &str| std::fs::write(root.join(file), text).unwrap();
        let tests = "#[cfg(test)]\nmod tests {\n    use crate::base::Row;\n}\n";
        write("src/ui/a.rs", &format!("fn a() {{}}\n\n{tests}"));
        write("src/ui/b.rs", &format!("use crate::base::Row;\n\n{tests}"));
        write("src/ui/c.rs", "fn c() {}\n");
        let files = ["src/ui/a.rs", "src/ui/b.rs", "src/ui/c.rs", "src/base.rs"];
        let links = graph(&files, &[(0, 3), (1, 3), (2, 3)]);
        let text = "format = 1\n[[rule]]\nfrom = [\"src/ui\"]\nnever = [\"src/base.rs\"]\n";
        let judged = Rules::read(text).unwrap().check(&root, &links);
        let told: Vec<_> = judged
            .broken
            .iter()
            .map(|b| (b.from.clone(), b.line))
            .collect();
        // One whose line is not found is told all the same.
        assert_eq!(
            told,
            [
                ("src/ui/b.rs".into(), Some(1)),
                ("src/ui/c.rs".into(), None)
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_model_is_told_the_rules_in_a_line_each() {
        let told = Rules::read(RULES).unwrap().told();
        assert_eq!(
            told,
            "- src/ui never uses src/database: The window asks the services.\n\
             - src/core uses only src/text, and itself\n"
        );
    }

    #[test]
    fn the_line_that_uses_a_file_is_found() {
        let text = "# database here\nimport os\nfrom shop.database import base\nbase()\n";
        let line = |to: &str| line_of(text, Path::new(to));
        assert_eq!(line("shop/database/base.py"), Some(3));
        assert_eq!(line("shop/database/__init__.py"), Some(3));
        assert_eq!(line("shop/data.py"), None);
        let rust = "//! shop_core\nuse shop_core::Cart;\n";
        assert_eq!(
            line_of(rust, Path::new("crates/shop-core/src/lib.rs")),
            Some(2)
        );
    }
}
