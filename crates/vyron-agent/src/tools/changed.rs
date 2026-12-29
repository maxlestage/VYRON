//! What changed in the project, for the agent that reviews it: the files, and
//! the lines of each. What was shown of them is kept: an agent that says it
//! read everything is not believed.

use super::{READ_CHARS, Workspace, show};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use vyron_git::change::{ChangeSet, Side};
use vyron_git::{DiffLine, Hunk, Repo, diff_lines, unified};

/// The longest line shown: past it, the line of a file nobody writes by hand.
const LONGEST: usize = 2_000;
/// The most files named one by one.
const NAMED: usize = 200;

/// The changes under review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Which {
    /// Those that are not committed yet, new files included.
    Uncommitted,
    /// The commits of the branch, since it left the main one.
    Branch,
    /// What the agents before this one did in the same mission.
    Mission,
}

/// Where the lines of the changes come from.
enum Lines {
    /// From Git, between two commits.
    Git(Repo, ChangeSet),
    /// Those of each file, that no commit has.
    Mission(BTreeMap<String, Vec<String>>),
}

/// A file that changed.
#[derive(Debug, Clone)]
struct Changed {
    /// Its path from the root of the project, with `/`.
    path: String,
    /// The names Git knows it by: its own, then the one it had before.
    names: Vec<String>,
    added: usize,
    removed: usize,
    /// Git does not know it yet.
    new: bool,
}

impl Changed {
    fn told(&self) -> String {
        match self.new {
            true => format!("- {} (new)", show(&self.path)),
            false => format!("- {} (+{} -{})", show(&self.path), self.added, self.removed),
        }
    }
}

/// What the reviewer was shown of the changes under review.
#[derive(Debug, Clone, Default)]
pub(crate) struct Reviewed {
    which: Option<Which>,
    /// Each file, and the lines of its changes shown from the first one; none
    /// once all of them were.
    files: BTreeMap<String, Option<usize>>,
}

impl Reviewed {
    /// How many files are under review.
    pub(crate) fn files(&self) -> usize {
        self.files.len()
    }

    /// Those whose changes were not all shown.
    pub(crate) fn unread(&self) -> Vec<String> {
        let left = self.files.iter().filter(|(_, shown)| shown.is_some());
        left.map(|(path, _)| path.clone()).collect()
    }

    fn of(&mut self, which: Which, files: &[Changed]) {
        if self.which == Some(which) {
            return;
        }
        self.which = Some(which);
        let each = files.iter().map(|file| (file.path.clone(), Some(0)));
        self.files = each.collect();
    }

    /// The lines up to `end` of these were shown, from `start`: not for a
    /// page after one that was not.
    fn shown(&mut self, path: &str, start: usize, end: usize, all: usize) {
        if let Some(Some(seen)) = self.files.get(path).copied()
            && start <= seen
        {
            let seen = seen.max(end);
            let left = (seen < all).then_some(seen);
            self.files.insert(path.to_owned(), left);
        }
    }
}

/// A page of the changes of a file: its text, the line it ends before, and
/// whether each of its lines is whole.
struct Page {
    text: String,
    end: usize,
    whole: bool,
}

/// The lines from `start` that hold in `room`; at least one.
fn page(lines: &[String], start: usize, room: usize) -> Page {
    let mut page = Page {
        text: String::new(),
        end: start,
        whole: true,
    };
    for line in lines.iter().skip(start) {
        let cut: String = line.chars().take(LONGEST).collect();
        if page.end > start && page.text.len() + cut.len() > room {
            break;
        }
        page.text.push_str(&cut);
        if cut.len() < line.len() {
            page.whole = false;
            page.text.push('…');
        }
        page.text.push('\n');
        page.end += 1;
    }
    page
}

impl Workspace {
    /// The project of the person: a copy comes without its history.
    pub(super) fn reviewed_root(&self) -> &Path {
        self.copy_of.as_deref().unwrap_or(&self.root)
    }

    /// The files of these changes that are in the project, and the two
    /// commits they are between.
    fn changed(&self, which: Which) -> Result<(Lines, Vec<Changed>), String> {
        if which == Which::Mission {
            return Ok(self.of_the_mission());
        }
        let root = self.reviewed_root();
        let repo = Repo::discover(root).ok_or("The project has no history in Git: nothing says what changed. Read the files the request is about.")?;
        let set = match which {
            Which::Uncommitted | Which::Mission => repo.next_commit(false),
            Which::Branch => match repo.fork() {
                Some(fork) => repo.since_fork(&fork),
                None => return Err("This branch has no commit of its own.".into()),
            },
        };
        let set = set.map_err(|e| format!("Git does not say what changed: {e}"))?;
        let prefix = vyron_understand::inside(root, repo.root());
        let here = |path: &Path| -> Option<PathBuf> {
            let rel = path.strip_prefix(&prefix).ok()?;
            let mut parts = rel.components().map(|c| c.as_os_str().to_string_lossy());
            (!parts.any(|part| self.exclude.matches(&part))).then(|| rel.to_path_buf())
        };
        let slashed = |path: &Path| path.to_string_lossy().replace('\\', "/");
        let files = set.files.iter().filter_map(|file| {
            // One that left the project is told by the name it had here.
            let path = here(&file.path).or_else(|| here(file.from.as_deref()?))?;
            let names = [Some(&file.path), file.from.as_ref()].into_iter().flatten();
            Some(Changed {
                path: slashed(&path),
                names: names.map(|name| slashed(name)).collect(),
                added: file.added,
                removed: file.removed,
                new: file.new,
            })
        });
        let files = files.collect();
        Ok((Lines::Git(repo, set), files))
    }

    /// What the agents before this one changed, against the project as the
    /// person has it.
    fn of_the_mission(&self) -> (Lines, Vec<Changed>) {
        let mut lines = BTreeMap::new();
        let mut files = Vec::new();
        for change in self.so_far() {
            let (before, after) = crate::review::texts(&change);
            let (before, after): (Vec<_>, Vec<_>) =
                (before.lines().collect(), after.lines().collect());
            let hunks = diff_lines(&before, &after);
            let sum = |side: fn(&Hunk) -> usize| hunks.iter().map(side).sum();
            let each = unified(&hunks, before.len(), after.len(), 5);
            let each = each.into_iter().map(|line| match line {
                DiffLine::Same(_, i) => format!(" {}", after[i]),
                DiffLine::Removed(i) => format!("-{}", before[i]),
                DiffLine::Added(i) => format!("+{}", after[i]),
                DiffLine::Skipped(n) => format!("@@ {n} lines alike @@"),
            });
            let told: Vec<String> = match each.collect::<Vec<_>>() {
                // An image, or only the ends of the lines.
                none if none.is_empty() => vec!["(no line of text to show)".into()],
                told => told,
            };
            lines.insert(change.path.clone(), told);
            files.push(Changed {
                added: sum(|h| h.new.len()),
                removed: sum(|h| h.old.len()),
                new: change.made(),
                names: vec![change.path.clone()],
                path: change.path,
            });
        }
        (Lines::Mission(lines), files)
    }

    /// The changes a review is about, unless it asks for others: those of the
    /// mission, when an agent before it made some.
    pub(crate) fn reviewed_first(&self) -> Which {
        match self.legs.is_empty() || self.so_far().is_empty() {
            true => Which::Uncommitted,
            false => Which::Mission,
        }
    }

    /// The lines that changed in a file, as the model may read them.
    fn lines_changed(&self, lines: &Lines, file: &Changed) -> Vec<String> {
        if !crate::rule::may_read(self.is_private(&file.path)) {
            return vec!["(a private file: its lines are left out)".into()];
        }
        let (repo, set) = match lines {
            Lines::Git(repo, set) => (repo, set),
            Lines::Mission(each) => {
                let text = each
                    .get(&file.path)
                    .map_or_else(String::new, |l| l.join("\n"));
                return self.hidden_lines(&text, 0, usize::MAX);
            }
        };
        if file.new {
            let read = self.resolve(&file.path);
            // What a link leads to did not change with it.
            if (read.as_ref()).is_ok_and(|(full, _)| full.is_symlink()) {
                return vec!["(a link)".into()];
            }
            return match read.and_then(|(full, rel)| self.read_text(&full, &rel)) {
                Ok((text, ..)) => {
                    let lines = self.hidden_lines(&text, 0, usize::MAX);
                    lines.into_iter().map(|line| format!("+{line}")).collect()
                }
                Err(why) => vec![format!("({why})")],
            };
        }
        let mut args = vec!["--unified=5".to_owned(), "-M".to_owned()];
        for side in [&set.before, &set.after] {
            if let Side::Commit(commit) = side {
                args.push(commit.clone());
            }
        }
        args.push("--".into());
        let names = file.names.iter();
        args.extend(names.map(|name| format!(":(top,literal){name}")));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        match repo.changes(&args) {
            Ok(text) => {
                // One of its names may be private, and not the other.
                let text = crate::door::without_private(&text);
                self.hidden_lines(&text, 0, usize::MAX)
            }
            Err(why) => vec![format!("(Git does not give its changes: {why})")],
        }
    }

    /// What is under review, told at the start: the changes not committed, or
    /// else those of the branch.
    pub(crate) fn under_review(&mut self) -> String {
        let mut last = String::new();
        let all = match self.reviewed_first() {
            Which::Mission => &[Which::Mission][..],
            _ => &[Which::Uncommitted, Which::Branch],
        };
        for which in all.iter().copied() {
            match self.changed(which) {
                Ok((_, files)) if !files.is_empty() => {
                    self.reviewed.of(which, &files);
                    return self.changes_told(which, &files);
                }
                Ok(_) => last = "Nothing changed since the last commit.".into(),
                Err(why) if last.is_empty() => return why,
                Err(why) => return format!("{last} {why}"),
            }
        }
        last
    }

    fn changes_told(&self, which: Which, files: &[Changed]) -> String {
        let since = match which {
            Which::Uncommitted => "Changed since the last commit",
            Which::Branch => "Changed by the commits of this branch",
            Which::Mission => "Changed by the agents before you, against the project",
        };
        let mut text = format!("{since}, files: {}\n", files.len());
        for file in files.iter().take(NAMED) {
            text.push_str(&file.told());
            text.push('\n');
        }
        if files.len() > NAMED {
            text.push_str(&format!("… and {} others\n", files.len() - NAMED));
        }
        text
    }

    /// The changes: of the file `path` from the line `start` of them, counted
    /// from 1; or of all, as many files as hold.
    pub(crate) fn changes_of(
        &mut self,
        path: &str,
        which: Which,
        start: Option<usize>,
    ) -> Result<String, String> {
        let (from, files) = self.changed(which)?;
        self.reviewed.of(which, &files);
        if files.is_empty() {
            return Ok("Nothing changed there.".into());
        }
        if !matches!(path.trim(), "" | ".") {
            let (_, rel) = self.resolve(path)?;
            let Some(file) = files.iter().find(|file| file.path == rel) else {
                return Err(format!("{} did not change", show(&rel)));
            };
            let lines = self.lines_changed(&from, file);
            let start = start.unwrap_or(1).clamp(1, lines.len().max(1)) - 1;
            let page = page(&lines, start, READ_CHARS);
            if page.whole {
                let reviewed = &mut self.reviewed;
                reviewed.shown(&rel, start, page.end, lines.len());
            }
            let mut text = page.text;
            if page.end < lines.len() {
                text.push_str(&format!(
                    "(lines {}–{} of {} of its changes: ask again with \"start\":{})\n",
                    start + 1,
                    page.end,
                    lines.len(),
                    page.end + 1
                ));
            }
            return Ok(text);
        }
        let mut text = self.changes_told(which, &files);
        let mut left = Vec::new();
        let mut room = READ_CHARS;
        for file in &files {
            // Reading them all would take a while in a large change.
            if room < READ_CHARS / 20 {
                left.push(show(&file.path));
                continue;
            }
            let lines = self.lines_changed(&from, file);
            let page = page(&lines, 0, room);
            if page.end < lines.len() || page.text.len() > room {
                left.push(show(&file.path));
                continue;
            }
            room -= page.text.len();
            text.push_str(&format!("\n{}:\n{}", show(&file.path), page.text));
            if page.whole {
                self.reviewed.shown(&file.path, 0, page.end, lines.len());
            }
        }
        if !left.is_empty() {
            left.truncate(NAMED);
            text.push_str(&format!(
                "\nNot shown here, ask for each with its path: {}\n",
                left.join(", ")
            ));
        }
        Ok(text)
    }
}
