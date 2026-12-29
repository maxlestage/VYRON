//! The command palette: every command, found by typing a few letters.

use std::sync::Arc;
use vyron_core::folded;
use vyron_panel::task::{Ended, Repaint, Task, Worker};

/// How well a query matches a title, if it does: higher is better.
///
/// The letters of the query must appear in the title in order; a letter at
/// the start of a word, or right after the previous one, counts more, and
/// the query found whole in the title, most. Case and accents do not
/// matter.
pub fn score(query: &str, title: &str) -> Option<i32> {
    let whole: Vec<char> = folded(query.trim()).chars().collect();
    let query: Vec<char> = (whole.iter().copied())
        .filter(|c| !c.is_whitespace())
        .collect();
    if query.is_empty() {
        return Some(0);
    }
    let title: Vec<char> = folded(title).chars().collect();
    let mut score = 0;
    let mut q = 0;
    let mut last: Option<usize> = None;
    for (i, c) in title.iter().enumerate() {
        if q < query.len() && *c == query[q] {
            let word_start = i == 0 || !title[i - 1].is_alphanumeric();
            score += 1;
            if word_start {
                score += 8;
            }
            if last.is_some_and(|l| l + 1 == i) {
                score += 5;
            }
            if i == 0 {
                score += 3;
            }
            last = Some(i);
            q += 1;
        }
    }
    if q < query.len() {
        return None;
    }
    // The query whole, at the start of a word best.
    if whole.len() > 1
        && let Some(at) = title
            .windows(whole.len())
            .position(|w| w == whole.as_slice())
    {
        score += 30 * whole.len() as i32;
        if at == 0 || !title[at - 1].is_alphanumeric() {
            score += 50;
        }
    }
    Some(score * 4 - title.len() as i32 / 4)
}

/// The items that match a query, best first.
pub fn filter<'a, T>(query: &str, items: &'a [T], title: impl Fn(&T) -> &str) -> Vec<&'a T> {
    let mut found: Vec<(i32, usize, &T)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| score(query, title(item)).map(|s| (s, i, item)))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    found.into_iter().map(|(_, _, item)| item).collect()
}

/// The commands that match a query, best first: by their title, or by the
/// name they have in English, that of the pages one reads about them. That
/// one has to hold what was typed, whole: the letters of a word are in many
/// names.
pub fn filter_named<'a, T>(
    query: &str,
    items: &'a [T],
    names: impl Fn(&T) -> (&str, Option<&str>),
) -> Vec<&'a T> {
    let whole = folded(query.trim());
    let mut found: Vec<(i32, usize, &T)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let (title, english) = names(item);
            let english = english
                .filter(|e| whole.chars().count() > 2 && folded(e).contains(&whole))
                .and_then(|e| score(query, e));
            // Between two that match as well, its own title.
            let best = score(query, title).max(english.map(|s| s - 1))?;
            Some((best, i, item))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    found.into_iter().map(|(_, _, item)| item).collect()
}

/// What the palette lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// The commands.
    #[default]
    Commands,
    /// The files of the project (Go to File).
    Files,
    /// A line of the document (Go to Line).
    Line,
    /// The tasks of the project.
    Tasks,
    /// The symbols of the document (Go to Symbol).
    Symbols,
    /// The symbols of the whole project, searched by the language server.
    ProjectSymbols,
    /// What the language server offers to do at the caret.
    Actions,
    /// The branches of the repository.
    Branches,
    /// The name of a new branch.
    NewBranch,
    /// The branch to merge in the one checked out.
    MergeBranch,
    /// The branch to delete.
    DeleteBranch,
    /// The name of changes to put aside.
    Stash,
    /// The changes put aside, to apply one again.
    Stashes,
    /// The last copies, to paste one.
    Clipboard,
    /// A folder opened before, to open again.
    Recent,
    /// A tab closed, to open again.
    Closed,
    /// The file to compare the document with.
    CompareWith,
    /// Reopen or save with an encoding.
    EncodingAction,
    /// The encoding to read the file again in.
    ReopenEncoding,
    /// The encoding to save the file in.
    SaveEncoding,
    /// The line endings of the file.
    LineEnding,
    /// The way to encode the selection in.
    EncodeAs,
    /// The value to write at each caret.
    InsertValue,
    /// The programs that run, to debug one.
    Attach,
}

/// The best files for a query, being looked for by a task.
#[derive(Debug)]
pub struct Scoring {
    /// What was typed.
    query: String,
    /// Which list it is looked for in.
    turn: usize,
    job: Task<Vec<usize>>,
}

/// The state of the palette while it is open.
#[derive(Debug)]
pub struct PaletteState {
    /// What it lists.
    pub mode: Mode,
    /// What was typed.
    pub query: String,
    /// The highlighted line.
    pub selected: usize,
    /// The files found for the query, best first, and what they were found
    /// in: the query and which list.
    pub found_files: Option<(String, usize, Vec<usize>)>,
    /// Those of a large project are looked for by a task: the ones found
    /// before stay meanwhile.
    pub scoring: Option<Scoring>,
    /// Enter was pressed before they were found.
    pub enter_waits: bool,
    /// Which opening of the palette this is: each one gets a window of its
    /// own, so the size of a short list typed before is not kept.
    pub opening: u64,
}

impl Default for PaletteState {
    fn default() -> Self {
        static OPENINGS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self {
            mode: Mode::default(),
            query: String::new(),
            selected: 0,
            found_files: None,
            scoring: None,
            enter_waits: false,
            opening: OPENINGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }
}

/// How many paths are scored while the window waits: more take longer than an
/// image lasts.
const MOST_AT_ONCE: usize = 20_000;

impl PaletteState {
    /// The id of its window.
    pub(crate) fn window(&self) -> egui::Id {
        egui::Id::unique(("vyron-palette", self.opening))
    }

    /// Finds the best files for what is typed, among those of two lists that
    /// follow each other; `turn` tells which lists they are. Says whether the
    /// ones found are for these words: a task can still look for them.
    pub fn find_files(
        &mut self,
        lists: [&Arc<Vec<String>>; 2],
        turn: usize,
        repaint: &Repaint,
    ) -> bool {
        if let Some(scoring) = &mut self.scoring
            && let Some(ended) = scoring.job.poll()
        {
            if let Ended::Done(best) = ended {
                self.found_files = Some((scoring.query.clone(), scoring.turn, best));
            } else {
                // Nothing would come any more.
                self.found_files = Some((self.query.clone(), turn, Vec::new()));
            }
            self.scoring = None;
        }
        // Their places are those of another list.
        self.found_files.take_if(|(_, known, _)| *known != turn);
        if (self.found_files.as_ref()).is_some_and(|(query, ..)| *query == self.query) {
            self.scoring = None;
            return true;
        }
        let count = lists[0].len() + lists[1].len();
        if self.query.trim().is_empty() || count <= MOST_AT_ONCE {
            let best = match self.query.trim().is_empty() {
                true => (0..count.min(MAX_SHOWN_FILES)).collect(),
                false => best_paths(&self.query, lists.into_iter().flat_map(|l| l.iter())),
            };
            self.found_files = Some((self.query.clone(), turn, best));
            self.scoring = None;
            return true;
        }
        let is_it = |s: &Scoring| s.query == self.query && s.turn == turn;
        if !self.scoring.as_ref().is_some_and(is_it) {
            let query = self.query.clone();
            let lists = lists.map(Arc::clone);
            let find = move |w: &Worker<()>| {
                let paths = lists.iter().flat_map(|list| list.iter());
                // Another letter was typed: nobody waits for these.
                best_paths(&query, paths.take_while(|_| !w.stopped()))
            };
            self.scoring = Some(Scoring {
                query: self.query.clone(),
                turn,
                job: Task::spawn("vyron-go-to-file", repaint, find),
            });
        }
        false
    }
}

/// The most files the palette shows: all 500 `f1.rs` of a large project are
/// among them.
pub const MAX_SHOWN_FILES: usize = 1000;

/// How well a query matches a path: its file name counts most.
pub fn score_path(query: &str, path: &str) -> Option<i32> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let whole = score(query, path)?;
    Some(match score(query, name) {
        Some(n) => whole.max(n * 2 + 40),
        None => whole,
    })
}

/// The best files for a query, as indexes into `paths`.
pub fn best_files(query: &str, paths: &[String]) -> Vec<usize> {
    best_paths(query, paths.iter())
}

/// The same, for paths of several lists that follow each other.
pub fn best_paths<'a>(query: &str, paths: impl Iterator<Item = &'a String>) -> Vec<usize> {
    let mut found: Vec<(i32, usize)> = paths
        .enumerate()
        .filter_map(|(i, p)| score_path(query, p).map(|s| (s, i)))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    found.truncate(MAX_SHOWN_FILES);
    found.into_iter().map(|(_, i)| i).collect()
}

/// A line, and maybe a column, from what was typed: `12` or `12:5`, from 1.
pub fn parse_line(query: &str) -> Option<(usize, Option<usize>)> {
    let mut parts = query.trim().trim_start_matches(':').splitn(2, [':', ',']);
    let line = parts
        .next()?
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|l| *l > 0)?;
    let column = parts
        .next()
        .and_then(|c| c.trim().parse::<usize>().ok())
        .filter(|c| *c > 0);
    Some((line, column))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_letters_in_order() {
        assert!(score("sv", "Save").is_some());
        assert!(score("vs", "Save").is_none());
        assert!(score("", "anything").is_some());
        assert!(
            score("prefs", "Préférences").is_some(),
            "accents do not matter"
        );
        assert!(score("OPEN", "open folder").is_some());
    }

    #[test]
    fn a_command_is_found_by_its_name_in_english_too() {
        let items = [
            ("Enchaînements", Some("Workflows")),
            ("Ouvrir un dossier", Some("Open Folder")),
            ("Work flottant", None),
        ];
        let found = |query| {
            let found = filter_named(query, &items, |(title, english)| (*title, *english));
            found.into_iter().map(|i| i.0).collect::<Vec<_>>()
        };
        assert_eq!(found("workflow"), ["Enchaînements"]);
        assert_eq!(found("enchainement"), ["Enchaînements"]);
        // Its letters are in « Open Folder », but not together.
        assert_eq!(found("opfo"), Vec::<&str>::new());
        assert_eq!(found("work").len(), 2);
    }

    #[test]
    fn word_starts_come_first() {
        let items = [
            "Close folder",
            "Open folder",
            "Open file",
            "Toggle bottom panel",
        ];
        let found = filter("of", &items, |s| s);
        assert_eq!(found[..2], [&"Open folder", &"Open file"]);
        assert!(!found.contains(&&"Toggle bottom panel"));
        let found = filter("save all", &["Save", "Save as…", "Save all"], |s| s);
        assert_eq!(found[0], &"Save all");
        // A word typed whole comes before letters scattered in order.
        let items = [
            "Go: Next Change",
            "Give the Agent a Task",
            "Reload Configuration",
        ];
        assert_eq!(filter("agent", &items, |s| s)[0], &"Give the Agent a Task");
        let items = ["Aller au changement suivant", "Confier une tâche à l'agent"];
        assert_eq!(
            filter("agent", &items, |s| s)[0],
            &"Confier une tâche à l'agent"
        );
    }

    #[test]
    fn file_names_count_most() {
        let paths: Vec<String> = ["src/main.rs", "crates/maintenance/lib.rs", "docs/domain.md"]
            .map(String::from)
            .to_vec();
        let best = best_files("main", &paths);
        assert_eq!(best[0], 0, "main.rs, its name, comes first");
        assert!(best.contains(&1));
        assert!(best_files("zz", &paths).is_empty());
    }

    #[test]
    fn every_file_with_the_name_is_found_among_fifty_thousand() {
        let mut paths = Vec::new();
        for d in 0..500 {
            for f in 0..100 {
                paths.push(format!("d{d}/f{f}.rs"));
            }
        }
        let started = std::time::Instant::now();
        let best = best_files("f1.rs", &paths);
        let took = started.elapsed();
        // The 500 files named f1.rs come first, before f10.rs and the others.
        assert!(best.len() >= 500);
        assert!(best[..500].iter().all(|&i| paths[i].ends_with("/f1.rs")));
        // Ranked at each key typed: well under a second, even unoptimized.
        assert!(took.as_secs_f32() < 1.5, "ranked in {took:?}");
    }

    #[test]
    fn reads_a_line_and_a_column() {
        assert_eq!(parse_line("12"), Some((12, None)));
        assert_eq!(parse_line(":12:5"), Some((12, Some(5))));
        assert_eq!(parse_line("0"), None);
        assert_eq!(parse_line("abc"), None);
    }
}
