//! The window that chooses the folders to download, when a project is only
//! partly on this computer.
//!
//! The list is read by a task, once each time what is only online changes. A
//! project can have tens of thousands of folders: the rows are worked out when
//! something changes, and not at each image.

use super::words::{Trouble, shown};
use super::{Project, seen};
use crate::workbench::Workbench;
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::log::Level;
use vyron_filesystem::Away;
use vyron_git::online::{Fault, FolderSize};
use vyron_panel::task::{Ended, Task};

/// A folder of the project.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Folder {
    /// Relative to the opened folder.
    path: PathBuf,
    /// The same, as a person reads it.
    pub full: String,
    /// Where its own name begins in it.
    own: usize,
    /// To be searched without the case nor the accents.
    folded: String,
    /// How many files it has, those of its own folders too.
    pub files: usize,
    /// How many of them are only online.
    pub away: usize,
    /// How many folders it is in.
    pub depth: usize,
    /// The one it is in.
    parent: Option<usize>,
    /// The first folder after it that is not in it.
    end: usize,
}

impl Folder {
    /// Its own name.
    pub fn name(&self) -> &str {
        self.full.get(self.own..).unwrap_or(&self.full)
    }
}

/// The folders, each followed by those it has.
#[derive(Debug, Default, PartialEq, Eq)]
struct List {
    folders: Vec<Folder>,
}

impl List {
    /// For a task: a large project has many.
    fn of(found: Vec<FolderSize>) -> List {
        let mut list = List::default();
        let mut found: Vec<(Vec<(String, String)>, FolderSize)> = found
            .into_iter()
            .map(|size| (names(&size.path), size))
            .collect();
        // By the names one after the other: `a/b` comes before `a-b`.
        found.sort_by(|a, b| a.0.cmp(&b.0));
        let mut above: Vec<usize> = Vec::new();
        for (names, size) in found {
            let Some((_, name)) = names.last() else {
                // The project itself.
                continue;
            };
            let at = list.folders.len();
            while let Some(last) = above.last().copied()
                && !size.path.starts_with(&list.folders[last].path)
            {
                list.folders[last].end = at;
                above.pop();
            }
            let full = shown(&size.path);
            list.folders.push(Folder {
                own: full.len().saturating_sub(name.len()),
                folded: folded(&full),
                full,
                path: size.path,
                files: size.files,
                away: size.away,
                depth: above.len(),
                parent: above.last().copied(),
                end: at + 1,
            });
            above.push(at);
        }
        let end = list.folders.len();
        for closed in above {
            list.folders[closed].end = end;
        }
        list
    }

    /// Whether a folder has others.
    fn has_more(&self, at: usize) -> bool {
        self.folders.get(at).is_some_and(|f| f.end > at + 1)
    }
}

/// A text to be searched without the case nor the accents: `ecran` finds
/// `Écrans`, also where the accent is stored apart from its letter.
fn folded(text: &str) -> String {
    let apart = |c: &char| !('\u{300}'..='\u{36f}').contains(c);
    let text: String = text.chars().filter(apart).collect();
    vyron_editor::buffer::without_accents(&text).to_lowercase()
}

/// The names a path is made of, without the case first.
fn names(path: &Path) -> Vec<(String, String)> {
    let names = path.components().map(|part| {
        let name = part.as_os_str().to_string_lossy().into_owned();
        (name.to_lowercase(), name)
    });
    names.collect()
}

/// How a folder is ticked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tick {
    /// It is here already: there is nothing to choose.
    Here,
    /// One it is in is ticked: it comes with it.
    With,
    On,
    /// Not itself, but one it has.
    Inside,
    Off,
}

impl Tick {
    /// Whether the person can change it.
    pub fn is_free(self) -> bool {
        !matches!(self, Tick::Here | Tick::With)
    }

    /// Whether it is here, or comes.
    pub fn is_on(self) -> bool {
        !matches!(self, Tick::Inside | Tick::Off)
    }
}

/// The window that chooses folders.
#[derive(Default)]
pub(crate) struct Choosing {
    /// Whether it is shown.
    pub open: bool,
    /// The search takes the keyboard.
    pub focus: bool,
    /// What is searched.
    pub find: String,
    /// How far the list is scrolled.
    pub scroll: f32,
    /// Closed for the person to give a token: they find their choice again.
    pub signs_in: bool,
    /// A tool asked for all the files: the window says so.
    pub needs_all: bool,
    /// The row the keys are on is to be shown.
    pub follow: bool,
    /// The row the keys are on.
    pub cursor: usize,
    list: Option<List>,
    /// What was only online when the folders were read.
    of: Option<Arc<Away>>,
    reading: Option<Task<Result<List, Fault>>>,
    /// Why they could not be.
    pub trouble: Option<Trouble>,
    /// The ones ticked. None of them is in another.
    ticked: BTreeSet<usize>,
    /// Those whose own folders are shown.
    unfolded: HashSet<usize>,
    /// What is shown, in its order.
    rows: Vec<usize>,
}

impl Choosing {
    /// Whether the folders are known.
    pub fn is_read(&self) -> bool {
        self.list.is_some()
    }

    /// Whether they are being read.
    pub(super) fn is_reading(&self) -> bool {
        self.reading.is_some()
    }

    /// Whether the project has any.
    pub fn has_any(&self) -> bool {
        self.list.as_ref().is_some_and(|l| !l.folders.is_empty())
    }

    /// Whether what is shown is what was found, and not the tree.
    pub fn is_searching(&self) -> bool {
        !self.find.trim().is_empty()
    }

    /// How many rows there are.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// The folder of a row.
    pub fn folder(&self, row: usize) -> Option<&Folder> {
        let list = self.list.as_ref()?;
        list.folders.get(*self.rows.get(row)?)
    }

    /// Whether the folder of a row shows the ones it has; none when it has
    /// none, or when they have rows of their own.
    pub fn unfolded(&self, row: usize) -> Option<bool> {
        let at = *self.rows.get(row)?;
        let more = !self.is_searching() && self.list.as_ref()?.has_more(at);
        more.then(|| self.unfolded.contains(&at))
    }

    /// How the folder of a row is ticked.
    pub fn tick(&self, row: usize) -> Tick {
        let at = self.rows.get(row).copied();
        let (Some(list), Some(at)) = (&self.list, at) else {
            return Tick::Off;
        };
        let Some(folder) = list.folders.get(at) else {
            return Tick::Off;
        };
        if folder.away == 0 {
            return Tick::Here;
        }
        if self.ticked.contains(&at) {
            return Tick::On;
        }
        let mut above = folder.parent;
        while let Some(parent) = above {
            if self.ticked.contains(&parent) {
                return Tick::With;
            }
            above = list.folders.get(parent).and_then(|f| f.parent);
        }
        match self.ticked.range(at + 1..folder.end).next() {
            Some(_) => Tick::Inside,
            None => Tick::Off,
        }
    }

    /// Ticks the folder of a row, or not any more.
    pub fn toggle(&mut self, row: usize) {
        let tick = self.tick(row);
        if !tick.is_free() {
            return;
        }
        let (Some(list), Some(at)) = (&self.list, self.rows.get(row).copied()) else {
            return;
        };
        if tick == Tick::On {
            self.ticked.remove(&at);
            return;
        }
        // Those it has come with it.
        let end = list.folders.get(at).map_or(at, |f| f.end);
        self.ticked.retain(|i| *i < at || *i >= end);
        self.ticked.insert(at);
    }

    /// Shows the ones the folder of a row has, or hides them. Without any to
    /// hide, the one it is in takes the keys.
    pub fn fold(&mut self, row: usize, open: bool) {
        let Some(at) = self.rows.get(row).copied() else {
            return;
        };
        match self.unfolded(row) {
            Some(is_open) if is_open != open => {
                if open {
                    self.unfolded.insert(at);
                } else {
                    self.unfolded.remove(&at);
                }
                self.lay_out();
                self.cursor = row;
            }
            _ if open || self.is_searching() => {}
            _ => {
                let list = self.list.as_ref();
                let parent = list.and_then(|l| l.folders.get(at)?.parent);
                let row = parent.and_then(|parent| self.row_of(parent));
                self.cursor = row.unwrap_or(self.cursor);
            }
        }
    }

    /// The row of a folder: the rows are in the order of the folders.
    fn row_of(&self, folder: usize) -> Option<usize> {
        self.rows.binary_search(&folder).ok()
    }

    /// What is searched changed.
    pub fn searched(&mut self) {
        self.cursor = 0;
        self.scroll = 0.0;
        self.lay_out();
    }

    /// How many files the folders ticked would bring.
    pub fn count(&self) -> usize {
        let folders = self.list.as_ref().map_or(&[][..], |list| &list.folders);
        let ticked = self.ticked.iter().filter_map(|at| folders.get(*at));
        ticked.map(|folder| folder.away).sum()
    }

    /// The folders ticked, relative to the opened one.
    fn chosen(&self) -> Vec<PathBuf> {
        let folders = self.list.as_ref().map_or(&[][..], |list| &list.folders);
        let ticked = self.ticked.iter().filter_map(|at| folders.get(*at));
        ticked.map(|folder| folder.path.clone()).collect()
    }

    /// Works out the rows.
    fn lay_out(&mut self) {
        self.rows.clear();
        let Some(list) = &self.list else {
            return;
        };
        let find = folded(&self.find.trim().replace('\\', "/"));
        if !find.is_empty() {
            // In their own names, unless the way to them is written.
            let whole = find.contains('/');
            let has = |f: &Folder| match whole {
                true => f.folded.contains(&find),
                false => f.folded.rsplit('/').next().unwrap_or("").contains(&find),
            };
            let found = list.folders.iter().enumerate().filter(|(_, f)| has(f));
            self.rows.extend(found.map(|(at, _)| at));
        } else {
            let mut at = 0;
            while let Some(folder) = list.folders.get(at) {
                self.rows.push(at);
                at = match self.unfolded.contains(&at) {
                    true => at + 1,
                    false => folder.end,
                };
            }
        }
        self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
    }

    /// The folders were read again: what was ticked and shown stays so.
    fn take(&mut self, list: List) {
        let old = self.list.take();
        let known: std::collections::HashMap<&Path, usize> = list
            .folders
            .iter()
            .enumerate()
            .map(|(at, folder)| (folder.path.as_path(), at))
            .collect();
        let path = |at: usize| old.as_ref()?.folders.get(at).map(|f| f.path.as_path());
        let now = |at: usize| known.get(path(at)?).copied();
        let ticked = self.ticked.iter().filter_map(|at| now(*at));
        // What came is here: there is nothing to choose any more.
        let to_come = |at: &usize| list.folders.get(*at).is_some_and(|f| f.away > 0);
        let ticked: BTreeSet<usize> = ticked.filter(to_come).collect();
        let cursor = self.rows.get(self.cursor).and_then(|at| now(*at));
        self.unfolded = self.unfolded.iter().filter_map(|at| now(*at)).collect();
        if old.is_none() {
            // A project often has one folder that holds the others.
            let mut only = 0;
            while list
                .folders
                .get(only)
                .is_some_and(|f| f.end == list.folders.len())
                && list.has_more(only)
            {
                self.unfolded.insert(only);
                only += 1;
            }
        }
        self.ticked = ticked;
        self.list = Some(list);
        self.lay_out();
        if let Some(row) = cursor.and_then(|at| self.row_of(at)) {
            self.cursor = row;
        }
    }

    /// The window is closed: what was ticked was not asked for.
    pub(super) fn close(&mut self) {
        *self = Choosing::default();
    }
}

impl Project {
    /// The window that chooses folders.
    pub(crate) fn choosing(&self) -> &Choosing {
        &self.parts.choosing
    }

    /// The same, to be changed.
    pub(crate) fn choosing_mut(&mut self) -> &mut Choosing {
        &mut self.parts.choosing
    }
}

impl Workbench {
    // ── The window that chooses folders ─────────────────────────────────

    /// Opens the window that chooses the folders to download.
    pub(crate) fn online_folders(&mut self) {
        let t = self.strings();
        let Some(p) = &mut self.online.project else {
            self.say(Level::Info, t.ol_not_online.to_owned());
            return;
        };
        if !p.light {
            self.say(Level::Info, t.oa_whole.to_owned());
            return;
        }
        if p.away().is_some_and(|away| away.is_empty()) {
            // Every file is here: only old versions are left to bring.
            self.online_download_all();
            return;
        }
        p.publishing.open = false;
        p.publishing.closed();
        let choosing = &mut p.parts.choosing;
        if !choosing.open {
            if !std::mem::take(&mut choosing.signs_in) {
                choosing.close();
            }
            choosing.open = true;
        }
        choosing.focus = true;
        p.parts.forget_trouble();
        self.online_shelf_close();
        // What kept the copy from being held can be over.
        self.online_hold();
    }

    /// Downloads the folders ticked.
    pub(crate) fn online_download_chosen(&mut self) {
        let Some(p) = &self.online.project else {
            return;
        };
        let chosen = p.parts.choosing.chosen();
        let paths = chosen.iter().map(|path| p.folder.join(path)).collect();
        self.online_download_folders(paths);
    }

    /// Reads the folders again when what is only online changed since.
    pub(super) fn online_folders_poll(&mut self) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        if !p.light {
            // All came, or a command brought the rest.
            if p.parts.choosing.open {
                p.parts.choosing.close();
            }
            return;
        }
        let away = p.parts.list();
        let choosing = &mut p.parts.choosing;
        if let Some(ended) = choosing.reading.as_mut().and_then(Task::poll) {
            choosing.reading = None;
            match ended {
                Ended::Done(Ok(list)) => {
                    choosing.trouble = None;
                    choosing.take(list);
                }
                Ended::Done(Err(fault)) => choosing.trouble = Some(fault.into()),
                Ended::Lost => choosing.trouble = Some(Trouble::Lost),
            }
        }
        let same = match (&choosing.of, &away) {
            (Some(of), Some(away)) => Arc::ptr_eq(of, away),
            // Not known yet: it is waited for.
            (_, None) => true,
            (None, Some(_)) => false,
        };
        if !choosing.open || same || choosing.reading.is_some() || p.parts.download.is_some() {
            return;
        }
        let Some(copy) = p.copy.clone().filter(|_| !p.publishing.is_busy()) else {
            return;
        };
        let noted = self.online.ours.note(&p.dir);
        p.parts.choosing.of = away;
        let read = move |_: &vyron_panel::task::Worker<()>| {
            let _noted = noted;
            Ok(List::of(seen(&copy).folders()?))
        };
        p.parts.choosing.reading = Some(Task::spawn("vyron-online-folders", &self.repaint, read));
    }

    /// Reads the folders once more: what kept them from being read can be
    /// over.
    pub(crate) fn online_folders_again(&mut self) {
        if let Some(p) = &mut self.online.project {
            p.parts.choosing.of = None;
            p.parts.choosing.trouble = None;
        }
        self.online_retry();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window over folders: their path, their files, and how many are only
    /// online.
    fn over(folders: &[(&str, usize, usize)]) -> Choosing {
        let mut choosing = Choosing::default();
        choosing.take(list(folders));
        choosing
    }

    fn list(folders: &[(&str, usize, usize)]) -> List {
        let sizes = folders.iter().map(|(path, files, away)| FolderSize {
            path: path.split('/').filter(|name| !name.is_empty()).collect(),
            files: *files,
            away: *away,
        });
        List::of(sizes.collect())
    }

    fn rows(choosing: &Choosing) -> Vec<&str> {
        let rows = (0..choosing.len()).filter_map(|row| choosing.folder(row));
        rows.map(|folder| folder.full.as_str()).collect()
    }

    const FOLDERS: [(&str, usize, usize); 8] = [
        ("", 20, 13),
        ("App", 10, 8),
        ("App/src", 7, 5),
        ("App/src/net", 3, 3),
        ("App-old", 2, 2),
        ("App/Tests", 3, 3),
        ("docs", 2, 0),
        ("zoo", 1, 1),
    ];

    #[test]
    fn a_folder_is_followed_by_those_it_has() {
        let list = list(&[
            ("", 9, 9),
            ("b", 5, 5),
            ("b/a", 1, 1),
            ("b-c", 1, 1),
            ("B/a/x", 1, 1),
            ("A", 1, 1),
        ]);
        let names: Vec<&str> = list.folders.iter().map(|f| f.full.as_str()).collect();
        // Two folders that only their capitals tell apart are two.
        assert_eq!(names, ["A", "B/a/x", "b", "b/a", "b-c"]);
        let b = &list.folders[2];
        assert_eq!((b.end, b.depth, b.parent), (4, 0, None));
        assert_eq!(
            (list.folders[3].parent, list.folders[3].name()),
            (Some(2), "a")
        );
        assert!(list.has_more(2) && !list.has_more(3) && !list.has_more(4));
    }

    #[test]
    fn a_folder_comes_with_those_it_has() {
        let mut c = over(&FOLDERS);
        assert_eq!(rows(&c), ["App", "App-old", "docs", "zoo"]);
        assert_eq!(c.tick(2), Tick::Here, "docs is here");
        c.toggle(2);
        assert_eq!(c.count(), 0, "nothing to choose there");
        // Folders are shown one level at a time.
        c.fold(0, true);
        assert_eq!(rows(&c)[..3], ["App", "App/src", "App/Tests"]);
        c.fold(1, true);
        assert_eq!(rows(&c)[2], "App/src/net");
        c.toggle(2);
        assert_eq!((c.tick(0), c.tick(1)), (Tick::Inside, Tick::Inside));
        assert_eq!(c.count(), 3);
        // The one above takes the place of those it has.
        c.toggle(0);
        assert_eq!((c.tick(1), c.tick(2)), (Tick::With, Tick::With));
        assert_eq!(c.count(), 8);
        assert_eq!(c.chosen(), [PathBuf::from("App")]);
        c.toggle(2);
        assert_eq!(c.count(), 8, "it comes with it");
        c.toggle(0);
        assert_eq!((c.tick(0), c.tick(2), c.count()), (Tick::Off, Tick::Off, 0));
    }

    #[test]
    fn the_left_arrow_goes_up() {
        let mut c = over(&FOLDERS);
        c.fold(0, true);
        c.fold(1, true);
        c.cursor = 2;
        c.fold(2, false);
        assert_eq!(c.cursor, 1, "to the one it is in");
        c.fold(1, false);
        assert_eq!((c.cursor, c.len()), (1, 6), "that hides what it has");
        c.fold(1, false);
        assert_eq!(c.cursor, 0);
        c.fold(3, true);
        assert_eq!(c.cursor, 0, "there is nothing in it");
    }

    #[test]
    fn a_search_finds_the_names_wherever_they_are() {
        let mut c = over(&FOLDERS);
        "SRC".clone_into(&mut c.find);
        c.searched();
        assert_eq!(rows(&c), ["App/src"], "and not all that is in it");
        assert_eq!(c.unfolded(0), None);
        "app\\src/".clone_into(&mut c.find);
        c.searched();
        assert_eq!(rows(&c), ["App/src/net"]);
        c.toggle(0);
        "nowhere".clone_into(&mut c.find);
        c.searched();
        assert_eq!((c.len(), c.count()), (0, 3), "what was ticked stays");
        assert!(c.has_any());
        c.find.clear();
        c.searched();
        assert_eq!(c.tick(0), Tick::Inside);
    }

    #[test]
    fn a_search_does_without_the_accents() {
        let mut c = over(&[("Écrans", 2, 2), ("cafe\u{301}", 1, 1), ("docs", 1, 1)]);
        for (find, found) in [
            ("ecran ", "Écrans"),
            ("écran", "Écrans"),
            ("cafe", "cafe\u{301}"),
            ("CAFÉ", "cafe\u{301}"),
        ] {
            find.clone_into(&mut c.find);
            c.searched();
            assert_eq!(rows(&c), [found], "{find}");
        }
    }

    #[test]
    fn what_was_chosen_stays_when_files_came() {
        let mut c = over(&FOLDERS);
        c.fold(0, true);
        c.toggle(1);
        c.toggle(4);
        c.cursor = 4;
        assert_eq!(c.folder(4).map(Folder::name), Some("docs"));
        c.toggle(5);
        assert_eq!(c.count(), 6);
        // `src` came, and a folder is new.
        let mut now = FOLDERS.to_vec();
        now[2] = ("App/src", 7, 0);
        now[3] = ("App/src/net", 3, 0);
        now.push(("aaa", 1, 1));
        c.take(list(&now));
        assert_eq!(rows(&c)[..3], ["aaa", "App", "App/src"]);
        assert_eq!(c.tick(2), Tick::Here);
        assert_eq!(c.chosen(), [PathBuf::from("zoo")]);
        assert_eq!(c.folder(c.cursor).map(Folder::name), Some("docs"));
    }

    #[test]
    fn the_only_folder_shows_what_it_has() {
        let c = over(&[
            ("", 3, 3),
            ("packages", 3, 3),
            ("packages/a", 1, 1),
            ("packages/b", 2, 2),
            ("packages/b/src", 2, 2),
        ]);
        assert_eq!(rows(&c), ["packages", "packages/a", "packages/b"]);
        let c = over(&[("", 0, 0)]);
        assert!(c.is_read() && !c.has_any());
    }
}
