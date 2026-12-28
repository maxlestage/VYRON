//! Git in the window: the state of the repository (read on a thread of its
//! own, again and again), the changed lines in the margin of the editor,
//! the Git view of the sidebar, and the window of the differences.

use egui::{Align2, Color32, FontId, Sense, Stroke, Ui, vec2};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::Strings;
use vyron_editor_view::document::Document;
use vyron_editor_view::git::Base;
use vyron_filesystem::Encoding;
use vyron_filesystem::project::Job;
use vyron_git::{Change, DiffLine, GitError, Hunk, HunkKind, Repo, Stash, Status};
use vyron_panel::ago;
use vyron_panel::chrome::icon_button;
use vyron_panel::diff_view::Stamp;
use vyron_panel::icons;
use vyron_panel::look::{Palette, mix};

/// Pull and push, in the header of the view.
pub const ARROW_DOWN: &str = "\u{EA9A}";

/// The arrow of the commits to push.
pub const ARROW_UP: &str = "\u{EAA1}";

/// How often the state is read again while the window has the focus.
pub const REFRESH_EVERY: f64 = 4.0;

/// What a reading of the repository brings back.
pub struct Refreshed {
    /// The repository of the folder, if it is one.
    pub repo: Option<Repo>,
    /// The repository the folder is in, when it is not trusted: git was not
    /// asked about it.
    pub held: Option<PathBuf>,
    /// Its changes and branch, or why they could not be read.
    pub status: Result<Status, GitError>,
    /// The text at the last commit of the files asked for.
    pub heads: Vec<(PathBuf, Option<String>, Option<vyron_git::Blame>)>,
    /// The changes put aside.
    pub stashes: Vec<Stash>,
}

/// What to do with what git stopped in the middle of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpStep {
    /// Go on, the conflicts solved.
    Continue,
    /// Leave out the commit it stopped at.
    Skip,
    /// Give it all up.
    Abort,
}

/// What a command of Git may change in the files of a project: all that shows
/// them follows it, and only then.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Touches {
    /// Nothing: it stages, or asks the server.
    #[default]
    Nothing,
    /// This file.
    File(PathBuf),
    /// Anything in this folder; a hook that runs with the command too.
    Anything(PathBuf),
    /// The same, by a commit the person asked for.
    Commit(PathBuf),
}

/// A command of Git still running in a project that was left: it ends, and
/// says of which project it is.
pub struct Elsewhere {
    /// The folder of the project.
    pub folder: PathBuf,
    /// The command.
    pub action: Job<Result<String, GitError>>,
    /// What it may change in the project.
    pub touches: Touches,
}

/// The Git side of the workbench.
#[derive(Default)]
pub struct GitState {
    /// Whether git can be run here (`None` until known).
    pub available: Option<bool>,
    /// The repository of the folder, if it is one.
    pub repo: Option<Repo>,
    /// The repository the folder is in, when it is not trusted: git does not
    /// run, and says nothing of the folder.
    pub held: Option<PathBuf>,
    /// Its last known state.
    /// Shared: the panel takes it at each frame without copying it.
    pub status: Option<Arc<Status>>,
    /// The last error of git, to show.
    pub error: Option<String>,
    /// The reading of the status, while it runs.
    pub job: Option<Job<Refreshed>>,
    /// A Git command run (commit, push, pull…), while it runs.
    pub action: Option<Job<Result<String, GitError>>>,
    /// The folder the state is for.
    pub folder: Option<PathBuf>,
    /// When the status was last read, in seconds.
    pub last: f64,
    /// Read again at the next frame.
    pub stale: bool,
    /// The message of the next commit.
    pub message: String,
    /// Those being written in the projects left, by their folder, until
    /// VYRON is closed; true for one that replaces the last commit.
    pub messages: HashMap<PathBuf, (String, bool)>,
    /// The commands still running in projects left.
    pub elsewhere: Vec<Elsewhere>,
    /// The next commit replaces the last one.
    pub amend: bool,
    /// What each changed file (and each folder holding one) shows.
    pub marks: HashMap<PathBuf, Change>,
    /// The folders holding a change.
    pub dirs: HashSet<PathBuf>,
    /// The file whose differences are shown, if any.
    pub diff: Option<PathBuf>,
    /// A file whose changes would be lost: the question is asked.
    pub confirm_discard: Option<PathBuf>,
    /// The branch to delete, while the person is asked.
    pub leaving: Option<vyron_git::branches::Leaving>,
    /// Whether the short help of the view is unfolded.
    pub help: bool,
    /// What the running action may change in the project.
    pub touches: Touches,
    /// The branches, read when the palette lists them.
    pub branches: Vec<vyron_git::Branch>,
    /// The changes put aside, the last one first.
    pub stashes: Vec<Stash>,
    /// The files of each stash, by its commit, read when first shown.
    pub stash_files: HashMap<String, Vec<(char, PathBuf)>>,
    /// The stash whose deletion awaits a second click, by its commit.
    pub confirm_drop: Option<String>,
    /// Giving up the merge or rebase in progress awaits a second click.
    pub confirm_abort: bool,
    /// The text at the last commit of the file whose differences are shown:
    /// none when the commit has it and it is only online.
    pub diff_head: Option<(PathBuf, Option<String>, Encoding, Option<String>)>,
    /// The differences shown in the window, found again only when the
    /// text or the commit changes.
    pub diff_shown: Option<Arc<DiffShown>>,
}

/// The differences of a file with its last commit, as the window shows them.
pub struct DiffShown {
    /// The file, the commit, and the version of the text compared.
    pub key: (PathBuf, Option<String>, Stamp),
    /// The lines before.
    pub old_lines: Vec<String>,
    /// The lines after.
    pub new_lines: Vec<String>,
    /// The lines of the difference.
    pub lines: Vec<DiffLine>,
    /// The two texts differ.
    pub changed: bool,
    /// The text before is only online: nothing was compared.
    pub only_online: bool,
    /// Why Git could not be asked for the text before: nothing was compared.
    pub held: Option<String>,
    /// The lines added.
    pub added: usize,
    /// The lines removed.
    pub removed: usize,
}

impl GitState {
    /// An action of Git runs (a commit, a pull, a switch of branch…).
    pub fn action_running(&self) -> bool {
        self.action.is_some()
    }

    /// Git is being read, or an action runs.
    pub fn is_busy(&self) -> bool {
        self.job.is_some() || self.action.is_some() || !self.elsewhere.is_empty()
    }

    /// The repository and its state, if known: nothing for a folder that
    /// is in no repository (its status is empty, not that of a `HEAD`).
    pub fn branch_label(&self) -> Option<String> {
        self.repo.as_ref()?;
        let s = self.status.as_ref()?;
        let mut label = s
            .branch
            .clone()
            .or_else(|| s.commit.clone())
            .unwrap_or_else(|| "HEAD".into());
        if s.ahead > 0 {
            label.push_str(&format!(" ↑{}", s.ahead));
        }
        if s.behind > 0 {
            label.push_str(&format!(" ↓{}", s.behind));
        }
        Some(label)
    }

    /// The mark of a path of the explorer: a file's own change, or a dot
    /// for a folder that holds one.
    pub fn mark(&self, path: &Path) -> Option<(Change, bool)> {
        if let Some(c) = self.marks.get(path) {
            return Some((*c, false));
        }
        // A new folder: everything in it is new.
        if let Some(c) = path
            .ancestors()
            .skip(1)
            .find_map(|a| self.marks.get(a).filter(|c| **c == Change::Untracked))
        {
            return Some((*c, false));
        }
        self.dirs.contains(path).then_some((Change::Modified, true))
    }
}

/// The color of a change.
pub fn change_color(change: Change, colors: &Palette) -> Color32 {
    match change {
        Change::Modified | Change::TypeChanged => colors.warning,
        Change::Added | Change::Untracked | Change::Copied => colors.success,
        Change::Deleted | Change::Conflict => colors.error,
        Change::Renamed => colors.info,
    }
}

/// What a change means, in words.
pub fn change_name(change: Change, t: &Strings) -> &'static str {
    match change {
        Change::Modified => t.change_modified,
        Change::Added => t.change_added,
        Change::Deleted => t.change_deleted,
        Change::Renamed => t.change_renamed,
        Change::Copied => t.change_copied,
        Change::TypeChanged => t.change_type,
        Change::Untracked => t.change_untracked,
        Change::Conflict => t.change_conflict,
    }
}

/// The lines of a text, without their ends, borrowed.
pub fn line_slices(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

/// Finds the changed blocks of a document again, if its text changed.
pub fn update_hunks(doc: &mut Document) {
    let version = doc.buffer.version();
    if doc.git.version == Some(version) {
        return;
    }
    doc.git.version = Some(version);
    // No copy of the text unless there is something to compare it with:
    // on a big file, a copy of every line weighs more than the file.
    let hunks = match &doc.git.base {
        Base::Unknown => Vec::new(),
        Base::New => {
            let rope = doc.buffer.rope();
            if rope.len_chars() == 0 {
                Vec::new()
            } else {
                vec![Hunk {
                    kind: HunkKind::Added,
                    old: 0..0,
                    new: 0..rope.len_lines(),
                }]
            }
        }
        Base::Head(old) => {
            let text = doc.buffer.text();
            let now = line_slices(&text);
            let old: Vec<&str> = old.iter().map(String::as_str).collect();
            vyron_git::diff_lines(&old, &now)
        }
    };
    doc.git.hunks = Arc::new(hunks);
    if doc.git.open.is_some_and(|i| i >= doc.git.hunks.len()) {
        doc.git.open = None;
    }
}

/// Writes who last changed the line of the caret, for the editor to show.
pub fn update_blame(doc: &mut Document, enabled: bool, t: &Strings) {
    doc.view.blame = None;
    if !enabled || !doc.buffer.selection().is_empty() {
        return;
    }
    let (line, _) = doc.buffer.caret_position();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let commit = match (&doc.git.base, &doc.git.blame) {
        (Base::New, _) => None,
        (Base::Head(_), Some(blame)) => match blame.commit_of(&doc.git.hunks, line) {
            Some(c) => Some(c.clone()),
            None if vyron_git::blame::old_line(&doc.git.hunks, line).is_none() => None,
            // A line past the end of what blame read: say nothing.
            None => return,
        },
        _ => return,
    };
    let said = match &commit {
        None => t.blame_uncommitted.to_owned(),
        Some(c) => {
            let mut summary: String = c.summary.chars().take(60).collect();
            if c.summary.chars().count() > 60 {
                summary.push('…');
            }
            format!("{}, {} · {summary}", c.author, ago(t, now - c.time))
        }
    };
    let details = match &commit {
        None => t.blame_uncommitted.to_owned(),
        Some(c) => format!(
            "{}  {} <{}>\n{}\n\n{}",
            c.short(),
            c.author,
            c.email,
            c.local_time(),
            c.summary
        ),
    };
    doc.view.blame = Some((line, said, details));
}

/// Puts back the lines of the last commit in place of a block, as one step
/// of the history.
pub fn revert_hunk(doc: &mut Document, index: usize) {
    let Base::Head(old) = &doc.git.base else {
        return;
    };
    let Some(h) = doc.git.hunks.get(index).cloned() else {
        return;
    };
    let rope = doc.buffer.rope();
    let lines = rope.len_lines();
    let old_text = old[h.old.clone()].join("\n");
    let line_start = |l: usize| {
        if l >= lines {
            rope.len_chars()
        } else {
            rope.line_to_char(l)
        }
    };
    let (range, with) = if h.new.end < lines {
        let start = line_start(h.new.start);
        let end = line_start(h.new.end);
        let with = if h.old.is_empty() {
            String::new()
        } else {
            format!("{old_text}\n")
        };
        (start..end, with)
    } else if h.new.is_empty() {
        // Lines deleted at the very end.
        let end = rope.len_chars();
        (end..end, format!("\n{old_text}"))
    } else {
        // The block reaches the last line.
        let mut start = line_start(h.new.start);
        let with = if h.old.is_empty() {
            start = start.saturating_sub(1);
            String::new()
        } else {
            old_text
        };
        (start..rope.len_chars(), with)
    };
    doc.buffer.replace_ranges(&[range], &with);
    doc.view.scroll_to_caret = true;
    doc.git.open = None;
}

/// A small round button with an icon or a letter.
pub fn small_button(ui: &mut Ui, text: &str, help: &str, colors: &Palette) -> bool {
    icon_button(ui, text, help, 22.0, false, colors).clicked()
}

/// A line of the view: a file and what happened to it.
pub fn file_line(
    ui: &mut Ui,
    rel: &Path,
    change: Change,
    staged: bool,
    t: &Strings,
    colors: &Palette,
) -> Option<FileAction> {
    let mut action = None;
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    // Out of view, the line only takes its place: 5 000 changed files draw
    // the few lines that can be seen.
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let name = rel
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = rel
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let painter = ui.painter();
    if r.hovered() {
        painter.rect_filled(rect, 6.0, mix(colors.surface, colors.text, 0.06));
    }
    let color = change_color(change, colors);
    let letter =
        painter.layout_no_wrap(change.letter().to_string(), FontId::monospace(11.5), color);
    let mut x = rect.left() + 8.0;
    let name_g = painter.layout_no_wrap(name.clone(), FontId::proportional(13.0), colors.text);
    let clip = egui::Rect::from_min_max(rect.min, rect.max - vec2(64.0, 0.0));
    let painter = painter.with_clip_rect(clip);
    let deleted = change == Change::Deleted;
    let name_color = if deleted {
        colors.text_muted
    } else {
        colors.text
    };
    painter.galley(
        egui::pos2(x, rect.center().y - name_g.size().y / 2.0),
        name_g.clone(),
        name_color,
    );
    if deleted {
        let y = rect.center().y;
        painter.line_segment(
            [egui::pos2(x, y), egui::pos2(x + name_g.size().x, y)],
            Stroke::new(1.0, colors.text_muted),
        );
    }
    x += name_g.size().x + 8.0;
    if !dir.is_empty() {
        painter.text(
            egui::pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            &dir,
            FontId::proportional(11.5),
            colors.text_muted,
        );
    }
    ui.painter().galley(
        egui::pos2(
            rect.right() - 14.0 - letter.size().x / 2.0,
            rect.center().y - letter.size().y / 2.0,
        ),
        letter,
        color,
    );
    // The buttons of the line, when the pointer is on it.
    let hovered = ui.rect_contains_pointer(rect);
    if hovered {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_max(
                    egui::pos2(rect.right() - 82.0, rect.top()),
                    egui::pos2(rect.right() - 26.0, rect.bottom()),
                ))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        child.spacing_mut().item_spacing.x = 2.0;
        if staged {
            if small_button(&mut child, icons::REMOVE, t.git_unstage, colors) {
                action = Some(FileAction::Unstage);
            }
        } else {
            if small_button(&mut child, icons::ADD, t.git_stage, colors) {
                action = Some(FileAction::Stage);
            }
            if small_button(&mut child, icons::DISCARD, t.git_discard, colors) {
                action = Some(FileAction::Discard);
            }
        }
    }
    let tip = format!(
        "{}\n{}\n\n{}",
        rel.display(),
        change_name(change, t),
        t.git_file_help
    );
    let r = r.on_hover_text(tip);
    if action.is_none() && r.clicked() {
        action = Some(FileAction::Open);
    }
    if r.double_clicked() {
        action = Some(FileAction::Edit);
    }
    action
}

/// What a click on a changed file asks.
pub enum FileAction {
    /// Show its changes.
    Open,
    /// Open the file.
    Edit,
    /// Add it to the next commit.
    Stage,
    /// Take it out of the next commit.
    Unstage,
    /// Throw its changes away.
    Discard,
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use vyron_panel::fake::Fake;

    /// Runs git in `dir` as Nora Petit, `days` days ago.
    pub(crate) fn git(dir: &Path, days: i64, args: &[&str]) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("a clock")
            .as_secs() as i64;
        // An hour more: the day does not turn while the test runs.
        let date = format!("{} +0000", now - days * 86_400 - 3600);
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=Nora Petit"])
            .args(["-c", "user.email=nora@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
            .args(["-c", "core.autocrlf=false"])
            .args(args)
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .current_dir(dir)
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// Commits everything in `dir`, `days` days ago.
    pub(crate) fn commit(dir: &Path, days: i64, message: &str) {
        git(dir, days, &["add", "-A"]);
        git(dir, days, &["commit", "-q", "-m", message]);
    }

    /// Makes `dir` a repository, on the branch `main`.
    pub(crate) fn repository(dir: &Path) -> Repo {
        git(dir, 0, &["init", "-q"]);
        git(dir, 0, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        // The files stay as they are written, whatever git does here.
        git(dir, 0, &["config", "core.autocrlf", "false"]);
        Repo::discover(dir).expect("a repository")
    }

    /// The texts on the line of `name`, from left to right.
    fn line_of<T>(stage: &Stage<T>, name: &str) -> Vec<String> {
        let placed = stage.placed();
        let (_, at) = placed
            .iter()
            .find(|(text, _)| text == name)
            .unwrap_or_else(|| panic!("{name:?} is not on screen: {placed:#?}"));
        let y = at.center().y;
        let mut line: Vec<_> = placed
            .iter()
            .filter(|(_, r)| (r.center().y - y).abs() < 6.0)
            .collect();
        line.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
        line.into_iter().map(|(text, _)| text.clone()).collect()
    }

    /// The files changed, as the sidebar lists them.
    struct Files {
        repo: Repo,
        status: Status,
        opened: Vec<PathBuf>,
    }

    #[test]
    fn each_changed_file_says_its_change_and_is_staged_or_put_back_from_its_line() {
        let folder = Folder::with(&[
            ("src/main.rs", "fn main() {}\n"),
            ("src/old.rs", "// The old way.\n"),
        ]);
        let repo = repository(&folder.0);
        commit(&folder.0, 1, "Start");
        std::fs::write(folder.0.join("src/main.rs"), "fn main() { run() }\n").unwrap();
        std::fs::remove_file(folder.0.join("src/old.rs")).unwrap();
        std::fs::write(folder.0.join("todo.md"), "- pay\n").unwrap();
        let view = Files {
            status: repo.status().unwrap(),
            repo,
            opened: Vec::new(),
        };
        let mut stage = Stage::with(Fake::on(&folder.0), view, |ui, v, _, t, colors| {
            ui.set_max_width(340.0);
            let mut asked = None;
            for staged in [true, false] {
                ui.label(if staged { "STAGED" } else { "CHANGES" });
                for f in &v.status.files {
                    let change = if staged { f.staged } else { f.unstaged };
                    if let Some(change) = change
                        && let Some(a) = file_line(ui, &f.path, change, staged, t, colors)
                    {
                        asked = Some((a, f.path.clone()));
                    }
                }
            }
            if let Some((action, path)) = asked {
                let paths = [path.clone()];
                match action {
                    FileAction::Open | FileAction::Edit => v.opened.push(path),
                    FileAction::Stage => v.repo.stage(&paths).unwrap(),
                    FileAction::Unstage => v.repo.unstage(&paths, false).unwrap(),
                    FileAction::Discard => v.repo.discard(&paths).unwrap(),
                }
                v.status = v.repo.status().unwrap();
            }
            false
        });
        assert_eq!(line_of(&stage, "main.rs"), ["main.rs", "src", "M"]);
        assert_eq!(line_of(&stage, "old.rs"), ["old.rs", "src", "D"]);
        assert_eq!(line_of(&stage, "todo.md"), ["todo.md", "U"]);

        let above = |stage: &Stage<Files>, a: &str, b: &str| {
            let texts = stage.texts();
            let at = |x: &str| texts.iter().position(|t| t == x).expect("on screen");
            at(a) < at(b)
        };
        assert!(above(&stage, "CHANGES", "todo.md"));
        // A click shows its changes, and its buttons are there.
        stage.click("todo.md");
        assert_eq!(stage.view().opened, [Path::new("todo.md")]);
        stage.click(icons::ADD);
        assert!(above(&stage, "todo.md", "CHANGES"), "it is staged");
        assert_eq!(line_of(&stage, "todo.md")[0], "todo.md");
        assert!(line_of(&stage, "todo.md").contains(&"A".to_owned()));
        assert_eq!(stage.view().status.staged().count(), 1);
        stage.click("todo.md");
        stage.click(icons::REMOVE);
        assert!(above(&stage, "CHANGES", "todo.md"), "it is not staged");

        // The file deleted comes back, and leaves the list.
        stage.click("old.rs");
        stage.click(icons::DISCARD);
        stage.assert_hides(&["old.rs"]);
        let back = std::fs::read_to_string(folder.0.join("src/old.rs")).unwrap();
        assert_eq!(back, "// The old way.\n");
        stage.assert_shows(&["main.rs", "todo.md"]);
    }

    #[test]
    fn the_line_of_the_caret_says_who_wrote_it_until_it_changes() {
        let folder = Folder::with(&[("notes.txt", "one\ntwo\nthree\n")]);
        let path = folder.0.join("notes.txt");
        let repo = repository(&folder.0);
        commit(&folder.0, 40, "Write the notes");
        std::fs::write(&path, "one\ntwo\nthree\nfour\n").unwrap();
        commit(&folder.0, 3, "Count to four");

        let text = vyron_filesystem::text::decode(&std::fs::read(&path).unwrap()).unwrap();
        let head = repo.head_text(&path).expect("its text at the last commit");
        let mut doc = Document::from_file(
            vyron_filesystem::DocumentIds::default().give(),
            path.clone(),
            text,
        );
        doc.git.base = Base::Head(Arc::new(
            line_slices(&head).into_iter().map(str::to_owned).collect(),
        ));
        doc.git.blame = repo.blame(&path).map(Arc::new);
        let t = &vyron_core::i18n::EN;
        let said = |doc: &mut Document, line: usize| {
            let at = doc.buffer.rope().line_to_char(line);
            doc.buffer.set_caret(at, false);
            update_hunks(doc);
            update_blame(doc, true, t);
            doc.view.blame.clone().map(|(line, said, _)| (line, said))
        };
        let first = "Nora Petit, a month ago · Write the notes".to_owned();
        let last = "Nora Petit, 3 days ago · Count to four".to_owned();
        assert_eq!(said(&mut doc, 1), Some((1, first.clone())));
        assert_eq!(said(&mut doc, 3), Some((3, last.clone())));

        // A line changed, a line added above the last one.
        let start = doc.buffer.rope().line_to_char(1);
        doc.buffer.select(start, start + 3);
        doc.buffer.insert("2\n2 bis");
        assert_eq!(doc.buffer.text(), "one\n2\n2 bis\nthree\nfour\n");
        assert_eq!(said(&mut doc, 2), Some((2, t.blame_uncommitted.to_owned())));
        assert_eq!(said(&mut doc, 3), Some((3, first)), "three, one line lower");
        assert_eq!(said(&mut doc, 4), Some((4, last)));

        // The block put back: the text of the commit again.
        assert_eq!(doc.git.hunks.len(), 1);
        revert_hunk(&mut doc, 0);
        update_hunks(&mut doc);
        assert_eq!(doc.buffer.text(), head);
        assert!(doc.git.hunks.is_empty());
    }
}
