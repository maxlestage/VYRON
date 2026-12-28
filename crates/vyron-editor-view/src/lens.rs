//! Code lenses: what the language server offers at the end of the line of
//! a function — run it, its tests, its references, its implementations.
//! They are asked when the typing pauses, for the document shown; a click
//! does what they say.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::process::{is_for_windows, named, unmarked};
use vyron_editor::TextVersion;
use vyron_lsp::proto::CodeLens;

/// The least time between two questions, while the text changes.
pub const PAUSE: f64 = 0.8;

/// How long before asking again when no server could answer.
pub const RETRY: f64 = 2.0;

/// How long an answer is awaited before asking again.
pub const PATIENCE: f64 = 10.0;

/// How many times a version of the text is asked again after lenses
/// could not be resolved: a minute, for a server that never says it is ready.
pub const MOST_RESOLVE_RETRIES: u32 = 30;

/// The commands of lenses not shown: VYRON runs them another way.
pub const HIDDEN: [&str; 1] = ["rust-analyzer.debugSingle"];

/// The lenses of a document.
#[derive(Debug, Clone, Default)]
pub struct Lenses {
    /// The lenses, in the order of the text.
    pub list: Arc<Vec<CodeLens>>,
    /// The version of the text they were worked out for.
    pub version: Option<TextVersion>,
    /// When they were last asked, and for which version.
    pub asked: Option<(TextVersion, f64)>,
    /// An answer is awaited.
    pub waiting: bool,
    /// The server said it knows more: asked again, the answer shown meanwhile.
    pub refresh: bool,
    /// No server could answer the last time.
    pub failed: bool,
    /// How many times lenses could not be resolved, for a version of the text.
    pub resolve_failures: (Option<TextVersion>, u32),
}

impl Lenses {
    /// The lenses of a line that say something.
    pub fn of_line(&self, line: usize) -> impl Iterator<Item = (usize, &CodeLens)> {
        let from = self.list.partition_point(|l| l.range.start.line < line);
        self.list[from..]
            .iter()
            .take_while(move |l| l.range.start.line == line)
            .enumerate()
            .map(move |(i, l)| (from + i, l))
            .filter(|(_, l)| l.command.as_ref().is_some_and(|c| !c.title.is_empty()))
    }

    /// The answer for a version of the text. A lens still to be resolved
    /// keeps the title it had at its line meanwhile, so that nothing
    /// blinks while one types. Returns the lenses to resolve.
    pub fn answered(&mut self, version: TextVersion, mut list: Vec<CodeLens>) -> Vec<usize> {
        list.retain(|l| {
            l.command
                .as_ref()
                .is_none_or(|c| !HIDDEN.contains(&c.command.as_str()))
        });
        let mut unresolved = Vec::new();
        let mut kept = std::collections::HashMap::<usize, usize>::new();
        for (i, l) in list.iter_mut().enumerate() {
            if l.command.is_some() {
                continue;
            }
            unresolved.push(i);
            let line = l.range.start.line;
            let nth = kept.entry(line).or_default();
            let before = self
                .list
                .iter()
                .filter(|o| o.range.start.line == line && o.raw.get("data").is_some())
                .nth(*nth);
            *nth += 1;
            l.command = before.and_then(|o| o.command.clone());
        }
        self.list = Arc::new(list);
        self.version = Some(version);
        self.waiting = false;
        unresolved
    }

    /// The server could not answer, busy reading the project: the lenses shown
    /// are of before. Asked again a little later: see below.
    pub fn refused(&mut self) {
        self.waiting = false;
        // Without an answer yet for this text, they are asked again anyway.
        if self.version.is_some() && self.version == self.asked.map(|(v, _)| v) {
            self.resolve_failed();
        }
    }

    /// A lens could not be resolved: the server was busy reading the
    /// project (`content modified`) or failed. Without this, the lens
    /// would stay without a title until the text changes: they are asked
    /// again a little later, a few times at most. Several refused together
    /// are one time.
    pub fn resolve_failed(&mut self) {
        if self.refresh || self.waiting {
            return;
        }
        if self.resolve_failures.0 != self.version {
            self.resolve_failures = (self.version, 0);
        }
        if self.resolve_failures.1 < MOST_RESOLVE_RETRIES {
            self.resolve_failures.1 += 1;
            self.refresh = true;
            self.failed = true;
        }
    }

    /// The server says it knows more: what it refused before does not count.
    pub fn knows_more(&mut self) {
        self.refresh = true;
        self.failed = false;
        self.resolve_failures = (None, 0);
    }

    /// Whether they are asked again by themselves, some being refused.
    pub fn asks_again(&self) -> bool {
        self.refresh && self.failed
    }

    /// A lens resolved, for a version of the text.
    pub fn resolved(&mut self, version: TextVersion, at: usize, lens: CodeLens) {
        if self.version != Some(version) {
            return;
        }
        if let Some(l) = Arc::make_mut(&mut self.list).get_mut(at) {
            l.command = lens.command;
        }
    }
}

/// What a lens of Rythme runs, from the words of
/// [`vyron_lsp::proto::rythme_runnable`]: the title of its terminal, and
/// the command line. The files of an application of Facile run with
/// `facile`, from its folder; `find` says where `rythme` is when the
/// terminal would not find it.
pub fn rythme_line(
    words: &[String],
    root: Option<&Path>,
    find: impl Fn(&str) -> Option<PathBuf>,
) -> Option<(String, String)> {
    let testing = words.get(1).is_some_and(|w| w == "test");
    let file = Path::new(words.get(if testing { 2 } else { 1 })?);
    // The server names a file as a person does, the project as the disk.
    let root = root.map(unmarked);
    let root = root.as_deref();
    let shown = |from: Option<&Path>| {
        let path = from.and_then(|f| file.strip_prefix(f).ok()).unwrap_or(file);
        path.to_string_lossy().replace('\\', "/")
    };
    let app = vyron_core::facile::app_folder(file, root)
        .filter(|folder| testing || file == folder.join("app.ry"));
    let program = if app.is_some() { "facile" } else { "rythme" };
    // Two files never share a terminal: running one would stop the other.
    let title = match words.get(4) {
        Some(test) => format!("{test} ({})", shown(root)),
        None if testing => format!("{program} test: {}", shown(root)),
        None => format!("{program}: {}", shown(root)),
    };
    let mut line = words.to_vec();
    line[0] = find(program).map_or_else(
        || program.to_owned(),
        |path| path.to_string_lossy().into_owned(),
    );
    match &app {
        Some(folder) if testing => line[2] = shown(Some(folder)),
        Some(_) => line[1] = "dev".to_owned(),
        None => {}
    }
    Some((title, shell_line(app.as_deref(), &line)))
}

/// What starts once the files are saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Starts {
    /// A command, in a terminal: its title and its line.
    Terminal(String, String),
    /// A test, in Test Radar.
    Test {
        /// Its file, from the project.
        file: std::path::PathBuf,
        /// Its class, or its file.
        suite: String,
        /// Its name.
        name: String,
    },
}

/// A command line for the terminal: into a folder, then the words, each
/// quoted when it needs it, for the shell of the terminal.
pub fn shell_line(folder: Option<&Path>, words: &[String]) -> String {
    let line: Vec<String> = words.iter().map(|w| quoted(w)).collect();
    let mut line = line.join(" ");
    // PowerShell only shows a quoted path, unless told to run it.
    if is_for_windows() && line.starts_with('\'') {
        line.insert_str(0, "& ");
    }
    line_in(folder, &line)
}

/// A word for the shell of the terminal.
fn quoted(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_alphanumeric() || "-_./:=+,@%".contains(c));
    if plain {
        word.to_owned()
    } else if is_for_windows() {
        format!("'{}'", word.replace('\'', "''"))
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// A command line for the terminal, into a folder first.
pub fn line_in(folder: Option<&Path>, line: &str) -> String {
    match folder {
        // `;` goes in every shell the terminal opens.
        Some(folder) => format!("cd {}; {line}", quoted(&named(folder))),
        None => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use vyron_lsp::proto;

    fn v(n: u64) -> TextVersion {
        TextVersion::for_tests(n)
    }

    #[test]
    fn a_lens_of_rythme_runs_with_the_right_program() {
        let top = std::env::temp_dir().join(format!("vyron-lens-ry-{}", std::process::id()));
        std::fs::create_dir_all(top.join("site/tests")).unwrap();
        std::fs::write(top.join("site/app.ry"), "app(\"a\")\n").unwrap();
        // The project has the path of the disk, a file of the server has not.
        let root = top.canonicalize().unwrap();
        let top = vyron_core::process::plain(&root);
        let run = |words: &[&str]| {
            let words: Vec<String> = words.iter().map(|w| (*w).to_owned()).collect();
            rythme_line(&words, Some(&root), |_| None).unwrap()
        };
        let path = |p: &str| top.join(p).to_string_lossy().into_owned();
        let quoted = |p: &str| {
            shell_line(None, &[path(p)])
                .trim_start_matches("& ")
                .to_owned()
        };

        let (a, b) = (path("src/a.ry"), path("b.ry"));
        assert_eq!(
            run(&["rythme", &a]),
            (
                "rythme: src/a.ry".into(),
                format!("rythme {}", quoted("src/a.ry"))
            )
        );
        assert_eq!(
            run(&["rythme", "test", &b]),
            (
                "rythme test: b.ry".into(),
                format!("rythme test {}", quoted("b.ry"))
            )
        );
        assert_eq!(
            run(&["rythme", "test", &b, "--filter", "adds"]).0,
            "adds (b.ry)"
        );
        // An application of Facile, from its folder.
        let site = quoted("site");
        assert_eq!(
            run(&["rythme", &path("site/app.ry")]),
            (
                "facile: site/app.ry".into(),
                format!("cd {site}; facile dev")
            )
        );
        assert_eq!(
            run(&[
                "rythme",
                "test",
                &path("site/tests/a.ry"),
                "--filter",
                "home"
            ]),
            (
                "home (site/tests/a.ry)".into(),
                format!("cd {site}; facile test tests/a.ry --filter home")
            )
        );
        // A tool next to it is a program of its own.
        assert_eq!(
            run(&["rythme", &path("site/tool.ry")]).0,
            "rythme: site/tool.ry"
        );
        // Installed where the terminal does not look.
        let found = rythme_line(&["rythme".to_owned(), a.clone()], Some(&root), |p| {
            Some(PathBuf::from(format!("/home/nora/.local/bin/{p}")))
        });
        assert!(found.unwrap().1.contains("/home/nora/.local/bin/rythme "));
        std::fs::remove_dir_all(&top).ok();
    }

    fn lens(line: usize, title: Option<&str>, command: &str) -> CodeLens {
        let pos = proto::Position { line, character: 0 };
        CodeLens {
            range: proto::Range {
                start: pos,
                end: pos,
            },
            command: title.map(|t| proto::LensCommand {
                title: t.into(),
                command: command.into(),
                arguments: Vec::new(),
            }),
            raw: if title.is_none() {
                json!({ "data": 1 })
            } else {
                json!({})
            },
        }
    }

    #[test]
    fn lenses_keep_their_title_while_resolved_again() {
        let mut l = Lenses::default();
        let todo = l.answered(
            v(1),
            vec![
                lens(2, Some("▶︎ Run"), "rust-analyzer.runSingle"),
                lens(2, Some("Debug"), "rust-analyzer.debugSingle"),
                lens(5, None, ""),
            ],
        );
        assert_eq!(l.list.len(), 2, "the debugger lens is not shown");
        assert_eq!(todo, [1]);
        assert_eq!(l.of_line(5).count(), 0, "nothing to say yet");
        let mut done = lens(5, Some("3 implementations"), "rust-analyzer.showReferences");
        done.raw = json!({ "data": 1 });
        l.resolved(v(1), 1, done);
        assert_eq!(l.of_line(5).count(), 1);
        assert_eq!(l.of_line(2).next().unwrap().0, 0);
        // Typed: asked again, the title stays until resolved.
        let todo = l.answered(v(2), vec![lens(6, None, "")]);
        assert_eq!(todo, [0]);
        assert_eq!(l.of_line(6).count(), 0, "another line");
        let todo = l.answered(v(3), vec![lens(6, None, "")]);
        assert_eq!(todo, [0]);
        let mut l = Lenses::default();
        l.answered(v(1), vec![lens(5, None, "")]);
        let mut done = lens(5, Some("3 implementations"), "x");
        done.raw = json!({ "data": 1 });
        l.resolved(v(1), 0, done);
        l.answered(v(2), vec![lens(5, None, "")]);
        let shown: Vec<_> = l.of_line(5).collect();
        assert_eq!(
            shown[0].1.command.as_ref().unwrap().title,
            "3 implementations"
        );
        l.resolved(v(1), 0, lens(5, Some("old"), "x"));
        let shown: Vec<_> = l.of_line(5).collect();
        assert_eq!(
            shown[0].1.command.as_ref().unwrap().title,
            "3 implementations",
            "too late"
        );
    }

    #[test]
    fn a_lens_not_resolved_is_asked_again_a_few_times() {
        let mut lenses = Lenses::default();
        lenses.answered(v(3), vec![lens(1, None, "")]);
        assert!(!lenses.refresh);
        lenses.resolve_failed();
        assert!(lenses.refresh && lenses.failed);
        for _ in 0..MOST_RESOLVE_RETRIES + 5 {
            lenses.refresh = false;
            lenses.resolve_failed();
        }
        // Not for ever, for the same text.
        assert!(!lenses.refresh);
        // Unless the server says it is ready.
        lenses.knows_more();
        assert!(lenses.refresh && !lenses.failed);
        lenses.refresh = false;
        lenses.resolve_failed();
        assert!(lenses.asks_again());
        // A new text: again.
        lenses.answered(v(4), vec![lens(1, None, "")]);
        lenses.resolve_failed();
        assert!(lenses.refresh);
    }

    #[test]
    fn lenses_refused_together_are_one_try() {
        let mut lenses = Lenses::default();
        lenses.answered(v(3), vec![lens(1, None, ""), lens(2, None, "")]);
        for _ in 0..2 * MOST_RESOLVE_RETRIES {
            lenses.resolve_failed();
        }
        assert_eq!(lenses.resolve_failures, (Some(v(3)), 1));
        // Asked again: what was refused of the time before says nothing.
        lenses.refresh = false;
        lenses.waiting = true;
        lenses.resolve_failed();
        assert_eq!(lenses.resolve_failures.1, 1);
        assert!(!lenses.refresh);
    }

    #[test]
    fn a_command_line_for_the_terminal() {
        let words: Vec<String> = ["cargo", "test", "--", "tests::it works", "--exact"]
            .map(String::from)
            .into();
        let line = shell_line(Some(Path::new("/home/nora/my app")), &words);
        assert_eq!(
            line,
            "cd '/home/nora/my app'; cargo test -- 'tests::it works' --exact"
        );
        assert_eq!(shell_line(None, &words[..2]), "cargo test");
    }
}
