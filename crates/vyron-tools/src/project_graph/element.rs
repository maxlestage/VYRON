//! What the side of Project Graph shows of the file or the function chosen
//! beside its links: its code, and the commits that changed it. They are
//! read on a thread, once for each.

use super::GraphState;
use egui::{Frame, Margin, RichText, ScrollArea, Ui};
use std::path::{Path, PathBuf};
use vyron_core::i18n::fill;
use vyron_core::{Language, Strings};
use vyron_git::{GitError, Repo};
use vyron_panel::code_job::code_job;
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::task::{self, Task};
use vyron_understand::code::Reached;

/// How many lines of code are shown at first.
const LINES: usize = 12;
/// How many are kept, for « show all ».
const MOST_LINES: usize = 400;
/// How many commits are shown at first.
const COMMITS: usize = 3;
/// How many are read.
const MOST_COMMITS: usize = 20;

/// What is shown: a file, or some of its lines, from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    file: PathBuf,
    lines: Option<(usize, usize)>,
}

/// Its code and its past, as read.
pub struct Element {
    code: String,
    language: Language,
    /// How many lines it has, those not kept included.
    lines: usize,
    past: Past,
}

/// The commits that changed it.
enum Past {
    /// There is no Git here, or it is not read: why.
    No(String),
    /// Git could not say.
    Unread(String),
    /// These, the newest first; whether the older ones are here too.
    Commits(Vec<vyron_git::Commit>, bool),
}

/// What is read of the element chosen.
#[derive(Default)]
pub struct Shown {
    place: Option<Place>,
    element: Option<Element>,
    job: Option<Task<Element>>,
    /// The tests that try something of the file, once the functions are read.
    pub tests: Option<Vec<Reached>>,
    all_lines: bool,
    all_commits: bool,
}

impl Shown {
    /// Whether it is being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }
}

impl GraphState {
    /// Reads what is chosen when it is another than what is shown.
    pub(super) fn follow_choice(&mut self, host: &mut dyn Host) {
        let place = self.chosen_place();
        if place != self.shown.place {
            self.shown = Shown {
                place: place.clone(),
                ..Shown::default()
            };
            if let (Some(root), Some(place)) = (self.root.clone(), place) {
                let no_git = host.strings().git_not_repo.to_owned();
                let repo = host
                    .git_repo()
                    .ok_or_else(|| host.git_waits().unwrap_or(no_git));
                let work = move |_: &task::Worker<()>| read(&root, &place, repo);
                self.shown.job = Some(Task::spawn("vyron-element", &host.repaint(), work));
            }
        }
        self.take_element(host);
        // The functions are read after the files.
        if self.shown.tests.is_none()
            && let Some(code) = &self.functions.code
            && let Some(Place { file, lines: None }) = &self.shown.place
        {
            self.shown.tests = Some(code.tests_of_file(file));
        }
    }

    /// Takes what was read of the choice. The window may be closed since, by
    /// the click that opened a file: it is over all the same.
    pub(super) fn take_element(&mut self, host: &mut dyn Host) {
        if let Some(element) = task::take(&mut self.shown.job, host, |t| t.pg_title) {
            self.shown.element = Some(element);
        }
    }

    fn chosen_place(&self) -> Option<Place> {
        if let (Some(code), Some(chosen)) = (&self.functions.code, &self.functions.chosen) {
            let item = &code.items[chosen.item];
            return Some(Place {
                file: code.files[item.file].clone(),
                lines: Some((item.line, item.end)),
            });
        }
        let layout = self.layout.as_ref().filter(|_| !self.by_folder)?;
        let node = &layout.graph.nodes[self.selected?];
        Some(Place {
            file: node.file.clone(),
            lines: None,
        })
    }
}

/// Reads the code and the past of an element. Blocks.
fn read(root: &Path, place: &Place, repo: Result<Repo, String>) -> Element {
    let path = root.join(&place.file);
    let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= vyron_understand::code::LARGEST);
    let bytes = small.then(|| std::fs::read(&path).unwrap_or_default());
    let text = vyron_filesystem::text::text_of(&bytes.unwrap_or_default());
    let whole = text.lines().count();
    let (first, last) = place.lines.unwrap_or((1, whole));
    let kept: Vec<String> = text
        .lines()
        .skip(first.saturating_sub(1))
        .take((last + 1).saturating_sub(first).min(MOST_LINES))
        .map(|l| l.replace('\t', "    "))
        .collect();
    let indent = |l: &String| l.len() - l.trim_start_matches(' ').len();
    let said = kept.iter().filter(|l| !l.trim().is_empty());
    let within = said.map(indent).min().unwrap_or(0);
    let code: Vec<&str> = kept.iter().map(|l| l.get(within..).unwrap_or("")).collect();
    let past = match repo {
        Err(why) => Past::No(why),
        Ok(repo) => match past(&repo, &path, place.lines) {
            Ok(commits) => Past::Commits(commits, !repo.is_shallow()),
            Err(e) => Past::Unread(e.to_string()),
        },
    };
    Element {
        language: Language::of_file(&place.file, &text),
        code: code.join("\n"),
        lines: (last + 1).saturating_sub(first),
        past,
    }
}

fn past(
    repo: &Repo,
    path: &Path,
    lines: Option<(usize, usize)>,
) -> Result<Vec<vyron_git::Commit>, GitError> {
    match lines {
        Some((first, last)) => repo.lines_log(path, first..=last, MOST_COMMITS),
        None => {
            let log = repo.file_log(path, MOST_COMMITS);
            Ok(log.into_iter().map(|c| c.commit).collect())
        }
    }
}

/// The code of the element, then its past.
pub fn show(ui: &mut Ui, shown: &mut Shown, t: &'static Strings, colors: &Palette) {
    let Some(element) = &shown.element else {
        if shown.reading() {
            ui.add_space(6.0);
            vyron_panel::spinner::spinner(ui);
        }
        return;
    };
    if !element.code.is_empty() {
        code(ui, element, &mut shown.all_lines, t, colors);
    }
    ui.add_space(6.0);
    let muted = |ui: &mut Ui, said: &str| {
        ui.label(RichText::new(said).size(12.0).color(colors.text_muted));
    };
    let title = |ui: &mut Ui, count: &str| {
        let said = fill(t.pg_past, &[&count]);
        ui.label(RichText::new(said).color(colors.warning).strong());
    };
    match &element.past {
        Past::No(why) => {
            title(ui, "0");
            muted(ui, why);
        }
        Past::Unread(why) => {
            title(ui, "?");
            muted(ui, &fill(t.pg_past_unread, &[why]));
        }
        Past::Commits(commits, _) if commits.is_empty() => {
            title(ui, "0");
            muted(ui, t.pg_past_new);
        }
        Past::Commits(commits, whole) => {
            let more = if commits.len() == MOST_COMMITS {
                "+"
            } else {
                ""
            };
            title(ui, &format!("{}{more}", commits.len()));
            if !whole {
                muted(ui, t.pg_past_short);
            }
            let count = if shown.all_commits {
                commits.len()
            } else {
                COMMITS
            };
            for commit in commits.iter().take(count) {
                row(ui, commit, t, colors);
            }
            if commits.len() > COMMITS {
                let said = match shown.all_commits {
                    true => t.pg_less.to_owned(),
                    false => fill(t.pg_all_commits, &[&commits.len()]),
                };
                if ui.link(RichText::new(said).size(12.0)).clicked() {
                    shown.all_commits = !shown.all_commits;
                }
            }
        }
    }
}

/// Its first lines, or all of them, in the colors of its language.
fn code(ui: &mut Ui, element: &Element, all: &mut bool, t: &Strings, colors: &Palette) {
    ui.add_space(6.0);
    let lines: Vec<&str> = element.code.lines().collect();
    let link = |ui: &mut Ui, said: String| ui.link(RichText::new(said).size(12.0)).clicked();
    // Above the code once it is long: it stays in sight.
    if *all && lines.len() > LINES && link(ui, t.pg_less.to_owned()) {
        *all = false;
    }
    let count = if *all { lines.len() } else { LINES };
    let text = lines[..count.min(lines.len())].join("\n");
    Frame::new()
        .fill(colors.background)
        .corner_radius(6.0)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::horizontal()
                .id_salt("vyron-element-code")
                .show(ui, |ui| {
                    let job = code_job(&text, Some(element.language), 11.5, colors);
                    ui.add(egui::Label::new(job).extend());
                });
        });
    if !*all && lines.len() > LINES && link(ui, fill(t.pg_all_lines, &[&lines.len()])) {
        *all = true;
    }
    if *all && element.lines > lines.len() {
        let said = fill(t.pg_more, &[&(element.lines - lines.len())]);
        ui.label(RichText::new(said).size(12.0).color(colors.text_muted));
    }
}

/// A commit: what it says, then when and who.
fn row(ui: &mut Ui, commit: &vyron_git::Commit, t: &'static Strings, colors: &Palette) {
    ui.label(RichText::new(&commit.summary).size(12.0));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let ago = vyron_panel::ago(t, (now - commit.time).max(0));
    ui.label(
        RichText::new(format!("{ago} · {}", commit.author))
            .size(11.0)
            .color(colors.text_muted),
    )
    .on_hover_text(format!("{} · {}", commit.short(), commit.local_time()));
    ui.add_space(2.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use std::process::Command;
    use vyron_panel::fake::Fake;

    fn git(folder: &Folder, args: &[&str]) {
        let out = Command::new("git")
            .current_dir(&folder.0)
            .args(["-c", "user.name=Nora Petit"])
            .args(["-c", "user.email=nora@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .expect("git runs");
        assert!(out.status.success(), "{out:?}");
    }

    const CART: &str = "import tax\n\n\ndef taxed(price):\n    return tax.of(price)\n\n\ndef total(prices):\n    return sum(taxed(p) for p in prices)\n";

    fn shop() -> Folder {
        Folder::with(&[
            ("cart.py", CART),
            ("tax.py", "def of(price):\n    return price * 2\n"),
            (
                "test_cart.py",
                "from cart import total\n\n\ndef test_total():\n    assert total([1]) == 2\n",
            ),
        ])
    }

    /// The file `cart.py` chosen, and what is read of it.
    fn open(host: Fake) -> Stage<GraphState> {
        let mut stage = Stage::<GraphState>::open(host);
        stage.wait(|p| p.view.functions.code.is_some());
        stage.write("Find a file or a function…", "cart.py");
        stage.wait(|p| p.view.shown.element.is_some() && p.view.shown.tests.is_some());
        // Nothing comes any more that moves what is clicked.
        stage.wait(|p| !p.view.is_busy());
        stage
    }

    #[test]
    fn a_click_gives_the_code_the_past_the_tests_and_the_links() {
        let folder = shop();
        git(&folder, &["init", "-q"]);
        git(&folder, &["add", "-A"]);
        git(&folder, &["commit", "-qm", "Open the shop"]);
        let twice = CART.replace("sum(taxed(p)", "2 * sum(taxed(p)");
        std::fs::write(folder.0.join("cart.py"), &twice).unwrap();
        git(&folder, &["commit", "-qam", "Count it twice"]);
        // Written and not in a commit yet: the lines are found again.
        std::fs::write(folder.0.join("cart.py"), format!("# The cart\n{twice}")).unwrap();
        let mut host = Fake::on(&folder.0);
        host.git = true;
        let mut stage = open(host);
        // The file: its first lines, its commits, its tests, its links.
        stage.assert_shows(&["# The cart", "History (2)", "Count it twice", "Nora Petit"]);
        stage.assert_shows(&["Uses (1)", "tax.py"]);
        stage.scroll("History (2)", 300.0);
        stage.assert_shows(&["Tests that try it (1)", "test_total"]);
        // A function: its own lines, and the commits that changed them.
        stage.click("taxed");
        stage.wait(|p| p.view.shown.element.is_some() && !p.view.is_busy());
        stage.assert_shows(&["def taxed(price):", "History (1)", "Open the shop"]);
        stage.assert_shows(&["Used by (1)", "Tests that try it (1)", "Uses (1)"]);
        stage.assert_hides(&["Count it twice", "# The cart", "def total"]);
    }

    /// Seen on a slow computer: the file was opened while its code was still
    /// read, and the window was at work for ever.
    #[test]
    fn a_file_opened_while_it_is_read_leaves_nothing_at_work() {
        let folder = shop();
        let mut stage = open(Fake::on(&folder.0));
        let (goes, waits) = std::sync::mpsc::channel::<()>();
        let (root, place) = (folder.0.clone(), stage.view().shown.place.clone().unwrap());
        let slow = move |_: &task::Worker<()>| {
            let _ = waits.recv();
            read(&root, &place, Err(String::new()))
        };
        stage.view().shown.job = Some(Task::spawn("vyron-element", &Default::default(), slow));
        stage.click("Open");
        assert!(!stage.view().open && stage.view().is_busy());
        goes.send(()).unwrap();
        stage.wait(|p| !p.view.is_busy());
    }

    #[test]
    fn a_project_without_git_says_it_and_a_long_function_is_shown_in_two_times() {
        let folder = shop();
        let long: String = (0..30).map(|n| format!("        step({n})\n")).collect();
        let text = format!("class Long:\n    def work(self):\n{long}");
        std::fs::write(folder.0.join("cart.py"), text).unwrap();
        let mut stage = open(Fake::on(&folder.0));
        stage.assert_shows(&["History (0)", "not a Git repository"]);
        stage.click("Long.work");
        stage.wait(|p| p.view.shown.element.is_some() && !p.view.is_busy());
        // Without the spaces they all start with.
        let shown = |stage: &Stage<GraphState>| stage.texts().join("\n");
        assert!(shown(&stage).contains("\ndef work(self):\n    step(0)"));
        stage.assert_hides(&["step(20)"]);
        stage.click("Show the 31 lines");
        stage.assert_shows(&["step(29)"]);
        stage.click("Show less");
        stage.assert_hides(&["step(20)"]);
    }
}
