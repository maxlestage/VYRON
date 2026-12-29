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

use crate::ai::{Context, around_range};
use crate::workbench::Workbench;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use vyron_agent::index::Index;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_git::online::Pointer;
pub use vyron_panels::ai_context::*;
use vyron_security::veil::Known;

/// The tools of the project at work for a question.
pub(crate) struct Asked {
    /// The work: each summary when it is made, with its place among the
    /// mentions. Forgetting it stops the tools.
    pub done: vyron_panel::task::Task<(), (usize, String)>,
    /// How many are awaited.
    pub left: usize,
}

/// A problem of a file, as the AI is told: the place, how serious, what, and
/// who says so.
pub(crate) fn problem_line(file: &str, d: &vyron_lsp::proto::Diagnostic) -> String {
    use vyron_lsp::proto::Severity;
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
    format!(
        "{file}:{}:{}: {kind}: {}{by}",
        d.range.start.line + 1,
        d.range.start.character + 1,
        d.message.replace('\n', " ")
    )
}

impl Workbench {
    /// The rules of the project open, if it has some.
    pub(crate) fn project_rules(&mut self) -> Option<Rules> {
        let root = self
            .explorer
            .tree
            .as_ref()
            .map(|t| t.root().to_path_buf())?;
        let cache = &mut self.ai.assistant.rules;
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

    /// The files of rules that are only online, relative to the project.
    pub(crate) fn project_rules_away(&self) -> Vec<String> {
        match (self.explorer.tree.as_ref(), self.away()) {
            (Some(tree), Some(away)) => rules_away(tree.root(), away),
            _ => Vec::new(),
        }
    }

    /// The texts open and not saved yet, by path from `root`, with `/`: the
    /// project is read as it is in the editor.
    pub(crate) fn unsaved_in(&self, root: &Path) -> HashMap<String, String> {
        let dirty = self.docs.iter().filter(|d| d.is_dirty());
        dirty
            .filter_map(|d| {
                let rel = vyron_understand::memory::key(root, d.path.as_ref()?)?;
                Some((rel, d.buffer.text()))
            })
            .collect()
    }

    /// The index of the project at `root`, for all who look for what a name
    /// means there.
    pub(crate) fn names_index(&mut self, root: &Path) -> Arc<Index> {
        if let Some(index) = self.ai.index.as_ref().filter(|i| i.root() == root) {
            return index.clone();
        }
        let project = self.identity_now(root);
        let data = self.paths.as_ref().and_then(|p| p.history.parent());
        let folder = data.map(|data| data.join("index"));
        let file = move || {
            let folder = folder?;
            let project = project.wait()?;
            Some(vyron_agent::index::file_for(&folder, &project))
        };
        let index = Arc::new(Index::new(root).kept(file));
        self.ai.index = Some(index.clone());
        self.ai.indexing = None;
        index
    }

    /// The files of the project, if they were listed, else none.
    pub(crate) fn mention_files(&self) -> Vec<String> {
        self.project_file_names()
            .map(|f| f.as_ref().clone())
            .unwrap_or_default()
    }

    /// Runs aside the tools the question names (`@hotspots`…), about the
    /// file it names or the file in view, and their summaries come in the
    /// places of `mentions`. None when it names none.
    pub(crate) fn gather_facts(
        &mut self,
        list: &[Mention],
        mentions: &mut [Context],
    ) -> Option<Asked> {
        let facts: Vec<(usize, Fact)> = list
            .iter()
            .enumerate()
            .filter_map(|(i, m)| match m {
                Mention::Fact(f) => Some((i, *f)),
                _ => None,
            })
            .collect();
        if facts.is_empty() {
            return None;
        }
        let root = self
            .explorer
            .tree
            .as_ref()
            .map(|t| t.root().to_path_buf())?;
        // The file the question is about: the one it names, else the one
        // in view.
        let focus: Option<std::path::PathBuf> = list
            .iter()
            .find_map(|m| match m {
                Mention::File(p) => Some(std::path::PathBuf::from(p)),
                _ => None,
            })
            .or_else(|| {
                let doc = self.active.and_then(|i| self.docs.get(i))?;
                doc.path
                    .as_ref()?
                    .strip_prefix(&root)
                    .ok()
                    .map(|p| p.to_path_buf())
            });
        if let Some(f) = &focus {
            for (i, _) in &facts {
                if let Some(m) = mentions.get_mut(*i) {
                    m.label = format!("{} · {}", m.label, f.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        let sources = self.fact_sources(&root);
        let exclude = vyron_filesystem::Exclude::new(&self.config.settings.files.exclude);
        let left = facts.len();
        let done = vyron_panel::task::Task::spawn("vyron-ai-facts", &self.repaint, move |w| {
            let sources = sources();
            for (i, fact) in facts {
                if w.stopped() {
                    return;
                }
                let text = vyron_understand::brief::gather(
                    fact,
                    &root,
                    &exclude,
                    focus.as_deref(),
                    &sources,
                    w.stop_flag(),
                );
                w.send((i, text));
            }
        });
        Some(Asked { done, left })
    }

    /// What the tools of the project read besides it: the runs of the
    /// tests kept by Test Radar, what the Dependency Guardian found, now or
    /// the last time it checked. They are read when it is called, on a thread.
    pub(crate) fn fact_sources(
        &mut self,
        root: &std::path::Path,
    ) -> impl FnOnce() -> vyron_understand::brief::Sources + Send + 'static + use<> {
        use vyron_understand::last_check::LastCheck;
        use vyron_understand::test_radar::History;
        let project = self.identity_now(root);
        let kept_in = |name| {
            let paths = self.paths.as_ref();
            paths.map(|p| p.state.with_file_name(name))
        };
        let dir = kept_in("test-radar");
        let checks = kept_in(vyron_tools::guardian::LAST_CHECKS);
        let root = root.to_path_buf();
        let findings = self.understand.guardian.findings.clone();
        let (away, elsewhere) = (self.away().cloned(), self.is_ssh());
        let read_only = self.read_only_files();
        move || {
            let project = project.wait();
            let kept = dir.zip(project.as_ref());
            let history = kept.map(|(dir, project)| History::of_project(&dir, project));
            let last = checks.zip(project.as_ref());
            let last = last.map(|(dir, project)| LastCheck::of_project(&dir, project));
            // The files of another computer are not read for that.
            let last = last.filter(|_| !elsewhere);
            let findings = findings.or_else(|| last?.findings(&root));
            let runs = history.as_ref().and_then(|h| h.read().ok());
            vyron_understand::brief::Sources {
                runs: runs.unwrap_or_default(),
                findings,
                history,
                away,
                elsewhere,
                read_only,
            }
        }
    }

    /// What the mentions of a question bring, their secrets hidden, and
    /// `known` from then on.
    pub(crate) fn mention_contexts(&self, list: &[Mention], known: &mut Known) -> Vec<Context> {
        let t = self.strings();
        list.iter()
            .map(|m| self.mention_context(m, t, known))
            .collect()
    }

    fn mention_context(&self, m: &Mention, t: &'static Strings, known: &mut Known) -> Context {
        let nothing = |label: String, why: &str| Context {
            label,
            language: String::new(),
            text: format!("({why})"),
            caret: None,
            file: None,
        };
        match m {
            Mention::File(path) => {
                let label = format!("@{path}");
                let Some(root) = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf()) else {
                    return nothing(label, t.ai_at_unreadable);
                };
                let full = root.join(path);
                let language = vyron_core::Language::from_path(&full).name().to_lowercase();
                // As the editor shows it, when it is open.
                let text = self
                    .docs
                    .iter()
                    .find(|d| d.path.as_deref() == Some(full.as_path()))
                    .map(|d| d.buffer.rope().text())
                    .or_else(|| std::fs::read_to_string(&full).ok());
                // What stands for a large file is not its text.
                let pointer = text.as_ref().and_then(|t| Pointer::read(t.as_bytes()));
                if let Some(pointer) = pointer {
                    let why = fill(t.ob_page, &[&t.size(pointer.size())]);
                    return nothing(label, &why);
                }
                match text {
                    Some(text) => Context {
                        label,
                        language,
                        text: known.hide(&text, around_range(&text, 0, self.context_limit() / 2).1),
                        caret: None,
                        file: Some(full),
                    },
                    None if self.is_away(&full) => nothing(label, self.only_elsewhere()),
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
                    text: doc_piece(doc, &text, MENTION_LIMIT, known),
                    caret: None,
                    file: doc.path.clone(),
                }
            }
            Mention::Problems => {
                let label = format!("@{}", t.ai_at_problems);
                let text = self.problems_text();
                let text = known.hide(&text, 0..text.len());
                if text.is_empty() {
                    return nothing(label, t.no_problems);
                }
                Context {
                    label,
                    language: String::new(),
                    text,
                    caret: None,
                    file: None,
                }
            }
            Mention::Diff => {
                let label = format!("@{}", t.ai_at_diff);
                match self.changes_text() {
                    Some(text) if !text.trim().is_empty() => Context {
                        label,
                        language: "diff".to_owned(),
                        // Hidden, then cut: a secret cut in two would show.
                        text: crate::ai_tools::cut(
                            &known.hide(&text, 0..text.len()),
                            MENTION_LIMIT,
                        ),
                        caret: None,
                        file: None,
                    },
                    Some(_) => nothing(label, t.git_clean),
                    None => nothing(label, &self.git_no_repo(t.ax_no_repo)),
                }
            }
            // Filled aside by the tool (`gather_facts`).
            Mention::Fact(fact) => Context {
                label: format!("@{}", fact_word(*fact, t)),
                language: String::new(),
                text: String::new(),
                caret: None,
                file: None,
            },
            Mention::Terminal => {
                let label = format!("@{}", t.ai_at_terminal);
                match self.terminal_tail(known) {
                    Some(text) => Context {
                        label,
                        language: String::new(),
                        text,
                        caret: None,
                        file: None,
                    },
                    None => nothing(label, t.ai_at_no_terminal),
                }
            }
        }
    }

    /// The problems found, one by line: the file, the line, how serious,
    /// what.
    fn problems_text(&self) -> String {
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        let mut files: Vec<_> = self.language.lsp.diagnostics.iter().collect();
        files.sort_by(|a, b| a.0.cmp(b.0));
        let mut lines = Vec::new();
        for (path, list) in files {
            let shown = vyron_core::paths::shown(path, root.as_deref());
            let mut sorted: Vec<_> = list.iter().collect();
            sorted.sort_by_key(|d| (d.severity, d.range.start));
            for d in sorted {
                lines.push(problem_line(&shown.to_string(), d));
            }
        }
        for p in self.problems() {
            lines.push(format!("settings: warning: {p}"));
        }
        lines.truncate(PROBLEMS_MOST);
        lines.join("\n")
    }

    /// The changes not committed, as Git writes them, with the new files;
    /// the lines of the private files are left out.
    /// None outside a repository.
    fn changes_text(&self) -> Option<String> {
        let root = self
            .explorer
            .tree
            .as_ref()
            .map(|t| t.root().to_path_buf())?;
        let repo = vyron_git::Repo::discover(&root)?;
        let mut diff = repo.changes(&["HEAD"]).unwrap_or_default();
        if diff.trim().is_empty() {
            diff = repo.changes(&[]).unwrap_or_default();
        }
        let new = repo.new_files().unwrap_or_default();
        if !new.trim().is_empty() {
            diff.push_str("\nNew files, not yet in Git:\n");
            diff.push_str(new.trim_end());
        }
        Some(vyron_agent::door::without_private(&diff))
    }
}

/// The text selected in a document, `limit` characters at most, its secrets
/// hidden: those it cuts in two as well, as the document tells them.
pub(crate) fn doc_piece(
    doc: &crate::document::Document,
    selected: &str,
    limit: usize,
    known: &mut Known,
) -> String {
    let whole = doc.buffer.rope().text();
    let place = crate::ai::bytes_of(&whole, doc.buffer.selection().range());
    let (_, piece) = around_range(selected, 0, limit);
    if whole.get(place.clone()) == Some(selected) {
        known.hide(&whole, place.start + piece.start..place.start + piece.end)
    } else {
        // Several selections: their text alone.
        known.hide(selected, piece)
    }
}
