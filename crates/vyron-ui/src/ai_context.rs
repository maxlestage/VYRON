//! What the assistant knows of the project besides the question.
//!
//! - The rules of the project: what its team wrote down for AI tools, in
//!   the files the usual editors and agents read (`AGENTS.md`,
//!   `.cursorrules`, `.github/copilot-instructions.md`…). They go with
//!   every question and every task of the agent, so the answers follow the
//!   conventions of the project without being told again.
//! - What the question names with `@`: a file of the project, the
//!   selection, the problems found, the changes not committed, the end of
//!   the terminal. Typing `@` proposes them.

use crate::ai::{Context, around};
use crate::workbench::Workbench;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::i18n::fill;

/// The files of rules, in the order they are read.
pub(crate) const RULE_FILES: &[&str] = &[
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
pub(crate) const RULE_FOLDERS: &[&str] = &[".vyron/rules", ".cursor/rules"];

/// The most text of rules sent with a question.
pub(crate) const RULES_LIMIT: usize = 12_000;

/// The most text of what a mention brings, besides files.
const MENTION_LIMIT: usize = 16_000;

/// The most problems listed by `@problems`.
const PROBLEMS_MOST: usize = 200;

/// How long the rules read are trusted before they are read again.
const RULES_FRESH: Duration = Duration::from_secs(4);

/// The rules of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Rules {
    /// The files they come from, relative to the project.
    pub files: Vec<String>,
    /// Their text, for the model.
    pub text: String,
}

/// Leaves out the header of a Markdown file of rules (`---` … `---`).
fn without_header(text: &str) -> &str {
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
pub(crate) fn rules(root: &Path) -> Option<Rules> {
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
    let mut text = String::new();
    for path in paths {
        if text.len() >= RULES_LIMIT {
            break;
        }
        let Ok(content) = std::fs::read_to_string(root.join(&path)) else {
            continue;
        };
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
    (!files.is_empty()).then(|| Rules {
        files,
        text: format!(
            "The team of this project wrote these rules for AI assistants. Follow them.\n\n{}",
            text.trim_end()
        ),
    })
}

/// What a question names with `@`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Mention {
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
}

/// The words of the mentions that are not files, in every language.
const WORDS: &[(&str, Mention)] = &[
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
];

/// The file of the project a name is: the path itself, else the only file
/// with that name.
fn file_named<'a>(name: &str, files: &'a [String]) -> Option<&'a String> {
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
pub(crate) fn mentions(question: &str, files: &[String]) -> Vec<Mention> {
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
pub(crate) fn typing(question: &str) -> Option<&str> {
    let start = question
        .rfind(|c: char| c.is_whitespace())
        .map_or(0, |i| i + 1);
    let token = &question[start..];
    let name = token.strip_prefix('@')?;
    (!name.contains('@')).then_some(name)
}

/// A proposal for what is typed after `@`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Proposal {
    /// What replaces the name typed.
    pub insert: String,
    /// What it brings, for the person.
    pub detail: String,
}

/// The proposals for a name typed after `@`: the words first, then the
/// files whose path holds it, those whose name starts with it first.
pub(crate) fn proposals(name: &str, files: &[String], t: &Strings, most: usize) -> Vec<Proposal> {
    let lower = name.to_lowercase();
    let mut list: Vec<Proposal> = [
        (t.ai_at_selection, t.ai_at_selection_doc),
        (t.ai_at_problems, t.ai_at_problems_doc),
        (t.ai_at_diff, t.ai_at_diff_doc),
        (t.ai_at_terminal, t.ai_at_terminal_doc),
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
pub(crate) fn complete(question: &str, insert: &str) -> String {
    let start = question.rfind('@').map_or(question.len(), |i| i + 1);
    format!("{}{insert} ", &question[..start])
}

/// The rules of the project, read again when they may have changed.
#[derive(Default)]
pub(crate) struct RulesCache {
    read: Option<(PathBuf, Instant, Option<Rules>)>,
}

impl Workbench {
    /// The rules of the project open, if it has some.
    pub(crate) fn project_rules(&mut self) -> Option<Rules> {
        let root = self.tree.as_ref().map(|t| t.root().to_path_buf())?;
        let cache = &mut self.assistant.rules;
        let fresh = cache
            .read
            .as_ref()
            .is_some_and(|(r, at, _)| *r == root && at.elapsed() < RULES_FRESH);
        if !fresh {
            let found = rules(&root);
            cache.read = Some((root, Instant::now(), found));
        }
        cache.read.as_ref().and_then(|(_, _, r)| r.clone())
    }

    /// The files of the project, if they were listed, else none.
    pub(crate) fn mention_files(&self) -> Vec<String> {
        self.project_file_names()
            .map(|f| f.as_ref().clone())
            .unwrap_or_default()
    }

    /// What the mentions of a question bring.
    pub(crate) fn mention_contexts(&self, list: &[Mention]) -> Vec<Context> {
        let t = self.strings();
        list.iter().map(|m| self.mention_context(m, t)).collect()
    }

    fn mention_context(&self, m: &Mention, t: &'static Strings) -> Context {
        let nothing = |label: String, why: &str| Context {
            label,
            language: String::new(),
            text: format!("({why})"),
            caret: None,
        };
        match m {
            Mention::File(path) => {
                let label = format!("@{path}");
                let Some(root) = self.tree.as_ref().map(|t| t.root().to_path_buf()) else {
                    return nothing(label, t.ai_at_unreadable);
                };
                let full = root.join(path);
                let language = vyron_core::Language::from_path(&full).name().to_lowercase();
                // As the editor shows it, when it is open.
                let text = self
                    .docs
                    .iter()
                    .find(|d| d.path.as_deref() == Some(full.as_path()))
                    .map(|d| d.buffer.rope().to_string())
                    .or_else(|| std::fs::read_to_string(&full).ok());
                match text {
                    Some(text) => Context {
                        label,
                        language,
                        text: around(&text, 0, self.context_limit() / 2).1,
                        caret: None,
                    },
                    None => nothing(label, t.ai_at_unreadable),
                }
            }
            Mention::Selection => {
                let label = format!("@{}", t.ai_at_selection);
                let Some(doc) = self.active.and_then(|i| self.docs.get(i)) else {
                    return nothing(label, t.ai_at_no_selection);
                };
                let text = doc.buffer.selected_text();
                if text.trim().is_empty() {
                    return nothing(label, t.ai_at_no_selection);
                }
                let range = doc.buffer.selection().range();
                let (first, _) = doc.buffer.position_of(range.start);
                let (last, _) = doc.buffer.position_of(range.end);
                Context {
                    label: fill(t.ai_lines, &[&doc.title(), &(first + 1), &(last + 1)]),
                    language: doc.language.name().to_lowercase(),
                    text: around(&text, 0, MENTION_LIMIT).1,
                    caret: None,
                }
            }
            Mention::Problems => {
                let label = format!("@{}", t.ai_at_problems);
                let text = self.problems_text();
                if text.is_empty() {
                    return nothing(label, t.no_problems);
                }
                Context {
                    label,
                    language: String::new(),
                    text,
                    caret: None,
                }
            }
            Mention::Diff => {
                let label = format!("@{}", t.ai_at_diff);
                match self.changes_text() {
                    Some(text) if !text.trim().is_empty() => Context {
                        label,
                        language: "diff".to_owned(),
                        text,
                        caret: None,
                    },
                    Some(_) => nothing(label, t.git_clean),
                    None => nothing(label, t.ax_no_repo),
                }
            }
            Mention::Terminal => {
                let label = format!("@{}", t.ai_at_terminal);
                match self.terminal_tail() {
                    Some(text) => Context {
                        label,
                        language: String::new(),
                        text,
                        caret: None,
                    },
                    None => nothing(label, t.ai_at_no_terminal),
                }
            }
        }
    }

    /// The problems found, one by line: the file, the line, how serious,
    /// what.
    fn problems_text(&self) -> String {
        use vyron_lsp::proto::Severity;
        let root = self.tree.as_ref().map(|t| t.root().to_path_buf());
        let mut files: Vec<_> = self.lsp.diagnostics.iter().collect();
        files.sort_by(|a, b| a.0.cmp(b.0));
        let mut lines = Vec::new();
        for (path, list) in files {
            let shown = root
                .as_ref()
                .and_then(|r| path.strip_prefix(r).ok())
                .unwrap_or(path);
            let mut sorted: Vec<_> = list.iter().collect();
            sorted.sort_by_key(|d| (d.severity, d.range.start));
            for d in sorted {
                let kind = match d.severity {
                    Severity::Error => "error",
                    Severity::Warning => "warning",
                    Severity::Info => "info",
                    Severity::Hint => "hint",
                };
                let by = match (&d.source, &d.code) {
                    (Some(s), Some(c)) => format!(" ({s} {c})"),
                    (Some(s), None) => format!(" ({s})"),
                    (None, Some(c)) => format!(" ({c})"),
                    (None, None) => String::new(),
                };
                lines.push(format!(
                    "{}:{}:{}: {kind}: {}{by}",
                    shown.display(),
                    d.range.start.line + 1,
                    d.range.start.character + 1,
                    d.message.replace('\n', " ")
                ));
            }
        }
        for p in self.problems() {
            lines.push(format!("settings: warning: {p}"));
        }
        lines.truncate(PROBLEMS_MOST);
        lines.join("\n")
    }

    /// The changes not committed, as Git writes them, with the new files.
    /// None outside a repository.
    fn changes_text(&self) -> Option<String> {
        let root = self.tree.as_ref().map(|t| t.root().to_path_buf())?;
        let repo = vyron_git::Repo::discover(&root)?;
        let text = |args: &[&str]| {
            repo.output(args)
                .map(|o| String::from_utf8_lossy(&o).into_owned())
                .unwrap_or_default()
        };
        let mut diff = text(&["diff", "HEAD", "--no-color"]);
        if diff.trim().is_empty() {
            diff = text(&["diff", "--no-color"]);
        }
        let new = text(&["ls-files", "--others", "--exclude-standard"]);
        if !new.trim().is_empty() {
            diff.push_str("\nNew files, not yet in Git:\n");
            diff.push_str(new.trim_end());
        }
        Some(crate::ai_tools::cut(&diff, MENTION_LIMIT))
    }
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
        assert_eq!(p.len(), 4 + files().len());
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
}
