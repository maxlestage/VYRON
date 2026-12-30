//! What the assistant knows of the project besides the question.
//!
//! - The rules of the project: what its team wrote down for AI tools, in
//!   the files the usual editors and agents read (`AGENTS.md`,
//!   `.cursorrules`, `.github/copilot-instructions.md`…). They go with
//!   every question and every task of the agent, so the answers follow the
//!   conventions of the project without being told again.
//! - What the question names with `@`: a file of the project, the
//!   selection, the problems found, the changes not committed, the end of
//!   the terminal, and what the tools of the project know: the hot spots,
//!   who knows the code, what uses what, the tests, the dependencies, the
//!   history. Typing `@` proposes them.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_filesystem::Away;
use vyron_security::veil::Known;
pub use vyron_understand::brief::Fact;
use vyron_understand::rules as architecture;

/// The files of rules, in the order they are read.
pub const RULE_FILES: &[&str] = &[
    "AGENTS.md",
    "VYRON.md",
    ".vyron/rules.md",
    ".cursorrules",
    ".windsurfrules",
    ".rules",
    ".github/copilot-instructions.md",
    "GEMINI.md",
];

/// The folders whose Markdown files are rules too.
pub const RULE_FOLDERS: &[&str] = &[".vyron/rules", ".cursor/rules"];

/// The most text of rules sent with a question.
pub const RULES_LIMIT: usize = 12_000;

/// The most text of what a mention brings, besides files.
pub const MENTION_LIMIT: usize = 16_000;

/// The most problems listed by `@problems`.
pub const PROBLEMS_MOST: usize = 200;

/// How long the rules read are trusted before they are read again.
pub const RULES_FRESH: Duration = Duration::from_secs(4);

/// The rules of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    /// The files they come from, relative to the project.
    pub files: Vec<String>,
    /// Their text, for the model.
    pub text: String,
    /// The secrets they hold, hidden in it and wherever they are said again.
    pub known: Known,
}

/// Leaves out the header of a Markdown file of rules (`---` … `---`).
pub fn without_header(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("---") else {
        return text;
    };
    match rest.find("\n---") {
        Some(end) => {
            let after = &rest[end + 4..];
            after.strip_prefix('\n').unwrap_or(after)
        }
        None => text,
    }
}

/// The rules of the project at `root`, if it has some.
pub fn rules(root: &Path) -> Option<Rules> {
    let mut paths: Vec<String> = RULE_FILES.iter().map(|f| (*f).to_owned()).collect();
    for folder in RULE_FOLDERS {
        let Ok(entries) = std::fs::read_dir(root.join(folder)) else {
            continue;
        };
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".md") || n.ends_with(".mdc"))
            .collect();
        names.sort();
        paths.extend(names.into_iter().map(|n| format!("{folder}/{n}")));
    }
    let mut files = Vec::new();
    let mut known = Known::default();
    let mut text = String::new();
    for path in paths {
        if text.len() >= RULES_LIMIT {
            break;
        }
        let Ok(content) = std::fs::read_to_string(root.join(&path)) else {
            continue;
        };
        // Its secrets hidden before it is cut: one cut in two would show.
        let content = known.hide(&content, 0..content.len());
        let content = without_header(&content).trim();
        if content.is_empty() {
            continue;
        }
        let room = RULES_LIMIT - text.len();
        let mut end = content.len().min(room);
        while !content.is_char_boundary(end) {
            end -= 1;
        }
        text.push_str(&format!("## {path}\n{}\n\n", &content[..end]));
        files.push(path);
    }
    // Those of its architecture too: checked here, better kept from the start.
    if let Ok(Some(rules)) = architecture::Rules::load(root)
        && !rules.all.is_empty()
    {
        let told = rules.told();
        let told = known.hide(&told, 0..told.len());
        text.push_str(&format!("## {}\n{told}\n", architecture::FILE));
        files.push(architecture::FILE.to_owned());
    }
    (!files.is_empty()).then(|| Rules {
        files,
        known,
        text: format!(
            "The team of this project wrote these rules for AI assistants. Follow them.\n\n{}",
            text.trim_end()
        ),
    })
}

/// The files of rules of the project at `root` that are only online: they are
/// not followed.
pub fn rules_away(root: &Path, away: &Away) -> Vec<String> {
    let files = RULE_FILES.iter().map(|file| (*file).to_owned());
    let mut found: Vec<String> = files
        .filter(|file| away.contains(&root.join(file)))
        .collect();
    for folder in RULE_FOLDERS {
        let names = away.files_under(&root.join(folder)).filter_map(|file| {
            let name = file.to_str()?;
            // Those of the folder itself, as they are read.
            let one = file.components().count() == 1;
            let rule = name.ends_with(".md") || name.ends_with(".mdc");
            (one && rule).then(|| format!("{folder}/{name}"))
        });
        found.extend(names);
    }
    found
}

/// What a question names with `@`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mention {
    /// A file of the project, relative to it.
    File(String),
    /// The selection of the editor.
    Selection,
    /// The problems found by the language servers.
    Problems,
    /// The changes not committed.
    Diff,
    /// The end of the terminal.
    Terminal,
    /// What a tool of the project knows, about the file in view or the
    /// whole project.
    Fact(Fact),
}

/// The words of the mentions that are not files, in every language.
pub const WORDS: &[(&str, Mention)] = &[
    ("selection", Mention::Selection),
    ("sélection", Mention::Selection),
    ("seleccion", Mention::Selection),
    ("selección", Mention::Selection),
    ("problems", Mention::Problems),
    ("problemes", Mention::Problems),
    ("problèmes", Mention::Problems),
    ("problemas", Mention::Problems),
    ("diff", Mention::Diff),
    ("changes", Mention::Diff),
    ("changements", Mention::Diff),
    ("cambios", Mention::Diff),
    ("terminal", Mention::Terminal),
    ("hotspots", Mention::Fact(Fact::Hotspots)),
    ("pointschauds", Mention::Fact(Fact::Hotspots)),
    ("experts", Mention::Fact(Fact::Experts)),
    ("expertos", Mention::Fact(Fact::Experts)),
    ("graph", Mention::Fact(Fact::Graph)),
    ("graphe", Mention::Fact(Fact::Graph)),
    ("grafo", Mention::Fact(Fact::Graph)),
    ("tests", Mention::Fact(Fact::Tests)),
    ("pruebas", Mention::Fact(Fact::Tests)),
    ("dependencies", Mention::Fact(Fact::Dependencies)),
    ("dependances", Mention::Fact(Fact::Dependencies)),
    ("dépendances", Mention::Fact(Fact::Dependencies)),
    ("dependencias", Mention::Fact(Fact::Dependencies)),
    ("history", Mention::Fact(Fact::History)),
    ("historique", Mention::Fact(Fact::History)),
    ("historial", Mention::Fact(Fact::History)),
];

/// The word of a fact, as the person's language writes it.
pub fn fact_word(fact: Fact, t: &Strings) -> &'static str {
    match fact {
        Fact::Hotspots => t.ai_at_hotspots,
        Fact::Experts => t.ai_at_experts,
        Fact::Graph => t.ai_at_graph,
        Fact::Tests => t.ai_at_tests,
        Fact::Dependencies => t.ai_at_dependencies,
        Fact::History => t.ai_at_history,
    }
}

/// The file of the project a name is: the path itself, else the only file
/// with that name.
pub fn file_named<'a>(name: &str, files: &'a [String]) -> Option<&'a String> {
    let name = name.trim_start_matches("./");
    if let Some(f) = files.iter().find(|f| *f == name) {
        return Some(f);
    }
    let mut same = files
        .iter()
        .filter(|f| f.rsplit('/').next() == Some(name) || f.ends_with(&format!("/{name}")));
    let first = same.next()?;
    same.next().is_none().then_some(first)
}

/// What the question names with `@`, each once, in order.
pub fn mentions(question: &str, files: &[String]) -> Vec<Mention> {
    let mut found = Vec::new();
    for token in question.split_whitespace() {
        let Some(name) = token.strip_prefix('@') else {
            continue;
        };
        let name = name.trim_end_matches([',', '.', ';', ':', '!', '?', ')', '"', '\'', '»']);
        if name.is_empty() {
            continue;
        }
        let lower = name.to_lowercase();
        let m = WORDS
            .iter()
            .find(|(w, _)| *w == lower)
            .map(|(_, m)| m.clone())
            .or_else(|| file_named(name, files).map(|f| Mention::File(f.clone())));
        if let Some(m) = m
            && !found.contains(&m)
        {
            found.push(m);
        }
    }
    found
}

/// The name being typed after `@` at the end of the question, if any.
pub fn typing(question: &str) -> Option<&str> {
    let start = question
        .rfind(|c: char| c.is_whitespace())
        .map_or(0, |i| i + 1);
    let token = &question[start..];
    let name = token.strip_prefix('@')?;
    (!name.contains('@')).then_some(name)
}

/// A proposal for what is typed after `@`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// What replaces the name typed.
    pub insert: String,
    /// What it brings, for the person.
    pub detail: String,
}

/// The proposals for a name typed after `@`: the words first, then the
/// files whose path holds it, those whose name starts with it first.
pub fn proposals(name: &str, files: &[String], t: &Strings, most: usize) -> Vec<Proposal> {
    let lower = name.to_lowercase();
    let mut list: Vec<Proposal> = [
        (t.ai_at_selection, t.ai_at_selection_doc),
        (t.ai_at_problems, t.ai_at_problems_doc),
        (t.ai_at_diff, t.ai_at_diff_doc),
        (t.ai_at_terminal, t.ai_at_terminal_doc),
        (t.ai_at_hotspots, t.ai_at_hotspots_doc),
        (t.ai_at_experts, t.ai_at_experts_doc),
        (t.ai_at_graph, t.ai_at_graph_doc),
        (t.ai_at_tests, t.ai_at_tests_doc),
        (t.ai_at_dependencies, t.ai_at_dependencies_doc),
        (t.ai_at_history, t.ai_at_history_doc),
    ]
    .iter()
    .filter(|(w, _)| w.starts_with(&lower))
    .map(|(w, d)| Proposal {
        insert: (*w).to_owned(),
        detail: (*d).to_owned(),
    })
    .collect();
    if !lower.is_empty() || list.is_empty() || files.len() <= most {
        let mut matching: Vec<(u8, usize, &String)> = files
            .iter()
            .filter_map(|f| {
                let path = f.to_lowercase();
                let base = path.rsplit('/').next().unwrap_or(&path);
                let rank = if base.starts_with(&lower) {
                    0
                } else if base.contains(&lower) {
                    1
                } else if path.contains(&lower) {
                    2
                } else {
                    return None;
                };
                Some((rank, f.len(), f))
            })
            .collect();
        matching.sort();
        list.extend(matching.into_iter().map(|(_, _, f)| Proposal {
            insert: f.clone(),
            detail: t.ai_at_file_doc.to_owned(),
        }));
    }
    list.truncate(most);
    list
}

/// The question with the name typed after `@` replaced by `insert`, and a
/// space after it.
pub fn complete(question: &str, insert: &str) -> String {
    let start = question.rfind('@').map_or(question.len(), |i| i + 1);
    format!("{}{insert} ", &question[..start])
}

/// The rules of the project, read again when they may have changed.
#[derive(Default)]
pub struct RulesCache {
    /// The folder the rules were read for, when, and what was read.
    pub read: Option<(PathBuf, Instant, Option<Rules>)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<String> {
        [
            "src/main.rs",
            "src/lib.rs",
            "crates/a/src/lib.rs",
            "README.md",
            "docs/guide.md",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
    }

    /// Those of the architecture are told too; a file of them that cannot be
    /// read says nothing, and keeps nothing from the others.
    #[test]
    fn the_rules_of_the_architecture_are_told() {
        let root = std::env::temp_dir().join(format!("vyron-arch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".vyron")).unwrap();
        let file = root.join(architecture::FILE);
        let text = "format = 1\n[[rule]]\nfrom = [\"ui\"]\nnever = [\"base\"]\nwhy = \"No.\"\n";
        std::fs::write(&file, text).unwrap();
        let told = rules(&root).unwrap();
        assert_eq!(told.files, [architecture::FILE]);
        assert!(
            told.text.contains("- ui never uses base: No."),
            "{}",
            told.text
        );
        std::fs::write(root.join("AGENTS.md"), "Be short.\n").unwrap();
        std::fs::write(&file, "format = 1\n[[rules]]\n").unwrap();
        assert_eq!(rules(&root).unwrap().files, ["AGENTS.md"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_rules_that_are_only_online_are_known() {
        let root = std::env::temp_dir().join("shop");
        let files = [
            "AGENTS.md",
            ".vyron/rules.md",
            ".vyron/rules/a.md",
            ".vyron/rules/deep/b.md",
            ".vyron/rules/notes.txt",
            "docs/AGENTS.md",
        ];
        let files: Vec<_> = files.iter().map(std::path::PathBuf::from).collect();
        let away = Away::new(&root, &files, false, |s| std::borrow::Cow::Borrowed(s));
        assert_eq!(
            rules_away(&root, &away),
            ["AGENTS.md", ".vyron/rules.md", ".vyron/rules/a.md"]
        );
    }

    #[test]
    fn a_question_names_files_and_words() {
        let q = "Why does @main.rs fail? Look at @problèmes, @diff and @src/lib.rs.";
        assert_eq!(
            mentions(q, &files()),
            vec![
                Mention::File("src/main.rs".into()),
                Mention::Problems,
                Mention::Diff,
                Mention::File("src/lib.rs".into()),
            ]
        );
    }

    #[test]
    fn a_name_two_files_have_is_not_guessed() {
        assert!(mentions("see @lib.rs", &files()).is_empty());
        assert_eq!(
            mentions("see @a/src/lib.rs", &files()),
            vec![Mention::File("crates/a/src/lib.rs".into())]
        );
    }

    #[test]
    fn mentions_in_every_language_and_once() {
        let q = "@Selección @selection @terminal @cambios @nora@example.com";
        assert_eq!(
            mentions(q, &files()),
            vec![Mention::Selection, Mention::Terminal, Mention::Diff]
        );
        assert!(mentions("write to nora@example.com", &files()).is_empty());
    }

    #[test]
    fn what_is_typed_after_the_at_sign() {
        assert_eq!(typing("look at @ma"), Some("ma"));
        assert_eq!(typing("@"), Some(""));
        assert_eq!(typing("look at @main.rs now"), None);
        assert_eq!(typing("nora@example"), None);
        assert_eq!(
            complete("look at @ma", "src/main.rs"),
            "look at @src/main.rs "
        );
    }

    #[test]
    fn proposals_put_words_then_the_closest_files() {
        let t = vyron_core::Locale::En.strings();
        let p = proposals("", &files(), t, 20);
        assert_eq!(p[0].insert, "selection");
        assert_eq!(p.len(), 10 + files().len());
        let p = proposals("ma", &files(), t, 8);
        assert_eq!(p[0].insert, "src/main.rs");
        let p = proposals("pro", &files(), t, 8);
        assert_eq!(p[0].insert, "problems");
        let p = proposals("lib", &files(), t, 8);
        assert_eq!(p[0].insert, "src/lib.rs");
        assert_eq!(p[1].insert, "crates/a/src/lib.rs");
    }

    #[test]
    fn the_rules_of_a_project_are_read_in_order_without_headers() {
        let dir = std::env::temp_dir().join(format!("vyron-rules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".cursor/rules")).unwrap();
        assert_eq!(rules(&dir), None);
        std::fs::write(dir.join("AGENTS.md"), "Use tabs.\n").unwrap();
        std::fs::write(dir.join(".cursorrules"), "   \n").unwrap();
        std::fs::write(
            dir.join(".cursor/rules/style.mdc"),
            "---\ndescription: style\nglobs: *.rs\n---\nNo unwrap.\n",
        )
        .unwrap();
        let r = rules(&dir).unwrap();
        assert_eq!(r.files, vec!["AGENTS.md", ".cursor/rules/style.mdc"]);
        assert!(r.text.contains("## AGENTS.md\nUse tabs."));
        assert!(r.text.contains("## .cursor/rules/style.mdc\nNo unwrap."));
        assert!(!r.text.contains("globs"));
        std::fs::write(dir.join("AGENTS.md"), "é".repeat(RULES_LIMIT)).unwrap();
        let r = rules(&dir).unwrap();
        assert!(r.text.len() < RULES_LIMIT + 200);
        assert_eq!(r.files, vec!["AGENTS.md"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_tools_of_the_project_are_named_in_every_language() {
        let q = "Safe? @hotspots, @experts @graphe @pruebas @dependencias @historique @history.";
        assert_eq!(
            mentions(q, &files()),
            vec![
                Mention::Fact(Fact::Hotspots),
                Mention::Fact(Fact::Experts),
                Mention::Fact(Fact::Graph),
                Mention::Fact(Fact::Tests),
                Mention::Fact(Fact::Dependencies),
                Mention::Fact(Fact::History),
            ]
        );
        let t = vyron_core::Locale::Fr.strings();
        let p = proposals("hi", &files(), t, 7);
        assert_eq!(p[0].insert, "historique");
        let p = proposals("dep", &files(), t, 7);
        assert_eq!(p[0].insert, "dependances");
        assert_eq!(fact_word(Fact::Graph, t), "graphe");
    }
}
