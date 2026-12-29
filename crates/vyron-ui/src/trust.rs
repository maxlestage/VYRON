//! What may run while a folder is not trusted: nothing it holds. Every
//! action that starts a program for the project asks here first, and all
//! refuse with the same sentence. How far the trust in a folder goes is in
//! [`reach`].

#[cfg(test)]
mod above;
mod reach;

use crate::view::Notice;
use crate::workbench::Workbench;
use reach::{Reach, apart, covers, is_in};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
pub(crate) use vyron_core::paths::readable;
use vyron_core::safe_file::{self, Found, Held, How, Parsed};
use vyron_settings::{State, TrustBefore};

/// What the person is to be told of the folders trusted, at launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Told {
    Nothing,
    /// This is the first launch that knows the trust: the folders opened
    /// before have it.
    KnownTrusted,
    /// An older VYRON passed, and a folder asks that did not before.
    OlderPassed,
}

/// How the folders refused were read, at launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// All of them, or there was none.
    Read,
    /// The list is there and cannot be read.
    Lost,
    /// A newer VYRON wrote the list: it is left as it is.
    Newer,
}

/// Where the folders refused are kept, next to what VYRON remembers.
fn file_of(state: &Path) -> PathBuf {
    state.with_file_name("refused.json")
}

/// How the folders refused are kept.
const HOW: How = How {
    private: false,
    previous: true,
};

/// Reads the folders refused: a list of names.
fn parse(bytes: &[u8]) -> Parsed<Vec<PathBuf>> {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return Parsed::Bad;
    };
    if safe_file::is_newer(&value, 1) {
        return Parsed::Newer;
    }
    serde_json::from_value(value).map_or(Parsed::Bad, Parsed::Good)
}

/// The folders refused, before anything is moved: none when the list was
/// never written, an error when it cannot be read.
fn look(file: &Path) -> Result<Option<Vec<PathBuf>>, ()> {
    let before = safe_file::previous_of(file);
    let mut there = safe_file::last_aside(file).is_some();
    for file in [file, &before] {
        match safe_file::peek(file, parse) {
            Ok(Some(Parsed::Good(folders))) => return Ok(Some(folders)),
            Ok(Some(Parsed::Newer)) => return Err(()),
            Ok(Some(Parsed::Bad)) | Err(_) => there = true,
            Ok(None) => {}
        }
    }
    if there { Err(()) } else { Ok(None) }
}

/// The folders kept in `file`; none when it is missing or broken.
#[cfg(test)]
fn read(file: &Path) -> Vec<PathBuf> {
    match safe_file::read(file, HOW, parse) {
        Found::Good(folders) | Found::Previous(folders) => folders,
        _ => Vec::new(),
    }
}

/// Writes the folders in the file and in its copy: a cut must not forget one
/// refused, nor bring back one trusted since.
fn write(file: &Path, folders: &[PathBuf]) -> std::io::Result<()> {
    // One whose name cannot be written does not lose the others.
    let names: Vec<&str> = folders.iter().filter_map(|f| f.to_str()).collect();
    safe_file::write_both(file, serde_json::to_string(&names)?.as_bytes(), HOW)
}

/// Changes the folders in the file as it is now, or as `known` when it was
/// damaged. One that is not to be written over is left as it is.
fn change_file(
    file: &Path,
    known: &[PathBuf],
    change: impl Fn(&mut Vec<PathBuf>),
) -> std::io::Result<()> {
    let _held = Held::lock(file, Duration::from_millis(200));
    let (kept, whole) = match safe_file::read(file, HOW, parse) {
        Found::Good(folders) => (folders, true),
        Found::Missing => (Vec::new(), true),
        Found::Previous(folders) => (folders, false),
        Found::Damaged(Some(_)) => (known.to_vec(), false),
        Found::Damaged(None) => return Err(std::io::ErrorKind::InvalidData.into()),
        Found::Newer => return Err(std::io::ErrorKind::Unsupported.into()),
        Found::Unreadable(e) => return Err(e),
    };
    let mut wanted = kept.clone();
    change(&mut wanted);
    if wanted == kept && whole {
        return Ok(());
    }
    write(file, &wanted)
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// What VYRON knows of the folder open, for the trust in it.
#[derive(Debug, Default)]
pub(crate) struct Opened {
    /// The home of the person: very wide, with what holds it.
    home: Option<PathBuf>,
    /// The folder open, when it can hold projects that ask for themselves.
    groups: Option<(PathBuf, Reach)>,
    /// A folder that holds the one open and is trusted, which was not
    /// enough: the banner says so.
    above: Option<PathBuf>,
    /// The projects of a folder open the person was told about.
    told: Vec<PathBuf>,
    /// The project each place asked about is in, or none, and when that was
    /// found: it is asked at each image for the files open.
    held: RefCell<HashMap<PathBuf, (Instant, Option<PathBuf>)>>,
    /// A project apart right in the folder open, if any, and when that was
    /// found.
    beside: Option<(Instant, Option<PathBuf>)>,
    /// The person was told what that one prevents.
    told_beside: bool,
}

/// How long a place is believed to be in no project apart: one can be made,
/// or extracted, at any time.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

/// The same for the projects right in the folder open: all are looked at.
const LOOK_BESIDE_AGAIN: Duration = Duration::from_secs(5);

impl Opened {
    /// Nothing is open yet.
    pub(crate) fn new() -> Opened {
        let home = directories::UserDirs::new().map(|u| canonical(u.home_dir()));
        Opened {
            home,
            ..Opened::default()
        }
    }
}

impl Workbench {
    /// Whether nothing of `place` (a folder, or a file) may run: the
    /// folder open is not trusted, or `place` is in one that was refused
    /// before. Its files can stay open once it is closed, and come back at
    /// the next launch; a tool stays on its project when another is opened.
    pub(crate) fn is_held(&self, place: &Path) -> bool {
        if self.app.restricted {
            return true;
        }
        // An online project is trusted by its own name only: neither the
        // folder that keeps them all nor the list of those refused counts.
        match self.online_place(&canonical(place)) {
            // Those of another computer are not all here, and do not run.
            _ if self.is_ssh_folder(&canonical(place)) => true,
            Some(project) => !self.state.trusts_exactly(project),
            None => {
                let real = canonical(place);
                self.refused_over(&real).next().is_some() || self.held_apart(place).is_some()
            }
        }
    }

    /// Whether the trust given to `folder`, or to one that holds it, is
    /// enough to open it.
    pub(crate) fn covers(&self, folder: &Path) -> bool {
        let folder = canonical(folder);
        self.trusted_above(&folder)
            .any(|t| covers(t, self.reach_of(t), &folder))
    }

    /// The folders trusted that hold `place`, or are it.
    fn trusted_above<'a>(&'a self, place: &'a Path) -> impl Iterator<Item = &'a Path> {
        let trusted = self.state.trusted_folders.iter().flatten();
        trusted
            .map(PathBuf::as_path)
            .filter(|t| place.starts_with(t))
    }

    fn reach_of(&self, folder: &Path) -> Reach {
        Reach::of(folder, self.app.opened.home.as_deref())
    }

    /// Remembers what `folder`, just opened, is for the trust in it.
    pub(crate) fn note_opened(&mut self, folder: &Path) {
        let reach = self.reach_of(folder);
        let above = self
            .trusted_above(folder)
            .filter(|t| *t != folder)
            .min_by_key(|t| t.components().count())
            .map(Path::to_path_buf);
        self.app.opened = Opened {
            home: self.app.opened.home.take(),
            groups: (reach != Reach::Repository).then(|| (folder.to_path_buf(), reach)),
            above,
            ..Opened::default()
        };
        // The files open since before may be of projects it holds.
        self.refuse_apart();
    }

    /// A project the folder open does not answer for, when a language server
    /// started for `root` would find it by itself: some look right in their
    /// folder for projects, and run their build scripts.
    pub(crate) fn beside(&mut self, root: &Path) -> Option<PathBuf> {
        let (open, reach) = self.app.opened.groups.as_ref()?;
        if root != open || !matches!(reach, Reach::Wide | Reach::Group) {
            return None;
        }
        if let Some((since, met)) = &self.app.opened.beside
            && since.elapsed() < LOOK_BESIDE_AGAIN
        {
            return met.clone();
        }
        let folders = std::fs::read_dir(root).into_iter().flatten().flatten();
        let met = folders
            .map(|e| e.path())
            .find(|p| p.is_dir() && self.held_apart(p).is_some());
        self.app.opened.beside = Some((Instant::now(), met.clone()));
        met
    }

    /// Says once why the files right in the folder open have no language
    /// server: `project`, beside them, is not trusted.
    pub(crate) fn tell_beside(&mut self, project: &Path) {
        if !std::mem::replace(&mut self.app.opened.told_beside, true) {
            let text = fill(self.strings().trust_beside, &[&self.shown(project)]);
            self.say(Level::Info, text);
        }
    }

    /// Why no language server starts for `file`, when it is a matter of
    /// trust; none when it is another matter.
    pub(crate) fn unserved(&self, file: &Path) -> Option<String> {
        if self.is_held(file) {
            return Some(self.why_held(file));
        }
        let (_, met) = self.app.opened.beside.as_ref()?;
        let project = met.as_ref()?;
        if self.project_of(file).is_some() {
            return None;
        }
        Some(fill(self.strings().trust_beside, &[&self.shown(project)]))
    }

    /// The project `file` is in, when the folder open only groups some: it
    /// is what its language server is started for.
    pub(crate) fn project_of(&self, file: &Path) -> Option<PathBuf> {
        let (open, reach) = self.app.opened.groups.as_ref()?;
        self.asking(open, *reach, file)
    }

    /// Why the folder open is in restricted mode, for its banner and for the
    /// status bar.
    pub(crate) fn trust_reason(&self) -> String {
        let t = self.strings();
        if self.is_online() {
            return t.ol_trust.to_owned();
        }
        if let Some(why) = self.ssh_runs_nothing() {
            return why;
        }
        match self.trusted_only_above() {
            Some(above) => fill(t.trust_above, &[&above]),
            None => t.trust_banner.to_owned(),
        }
    }

    /// The folder trusted that holds the one open, and was not enough: it
    /// only groups projects.
    fn trusted_only_above(&self) -> Option<String> {
        let above = self.app.opened.above.as_deref();
        above.filter(|_| self.app.restricted).map(readable)
    }

    /// The project `place` is in, when the folder open is trusted but does
    /// not answer for it. By its own path and by the one behind the links:
    /// either can lead into another project.
    fn held_apart(&self, place: &Path) -> Option<PathBuf> {
        let (open, reach) = self.app.opened.groups.as_ref()?;
        if !self.app.trust_folders {
            return None;
        }
        // One found stays so until another folder is opened; none is looked
        // for again.
        if let Some((since, project)) = self.app.opened.held.borrow().get(place)
            && (project.is_some() || since.elapsed() < LOOK_AGAIN)
        {
            return project.clone();
        }
        let real = canonical(place);
        let project = apart(open, *reach, place).or_else(|| apart(open, *reach, &real));
        // Trusted for itself, or with a folder in between.
        let answered = |t: &Path| apart(t, self.reach_of(t), &real).is_none();
        let project = project.filter(|_| !self.trusted_above(&real).any(answered));
        let mut held = self.app.opened.held.borrow_mut();
        held.insert(place.to_path_buf(), (Instant::now(), project.clone()));
        project
    }

    /// A file of another project was opened in a folder that groups some:
    /// nothing of it runs from now on, once the folder is closed either. Says
    /// why, once, since the banner is not there to.
    pub(crate) fn tell_apart(&mut self, file: &Path) {
        let Some(project) = self.refuse_apart_of(file) else {
            return;
        };
        if self.app.opened.told.contains(&project) {
            return;
        }
        self.app.opened.told.push(project);
        let text = self.why_held(file);
        self.say(Level::Info, text);
    }

    /// Refuses the project `file` is in, when the folder open does not answer
    /// for it, as if that project had been opened.
    fn refuse_apart_of(&mut self, file: &Path) -> Option<PathBuf> {
        if self.app.restricted || self.online_place(&canonical(file)).is_some() {
            return None;
        }
        let project = self.held_apart(file)?;
        let real = canonical(&project);
        if !self.app.refused.contains(&real) {
            self.refuse_folder(&real);
        }
        Some(project)
    }

    /// The same for all the files open: the folder was just opened, or
    /// trusted, or is left while they stay.
    pub(crate) fn refuse_apart(&mut self) {
        let files: Vec<PathBuf> = self.docs.iter().filter_map(|d| d.path.clone()).collect();
        for file in files {
            self.refuse_apart_of(&file);
        }
    }

    /// The folder open is left.
    pub(crate) fn leave_opened(&mut self) {
        self.refuse_apart();
        self.app.opened.groups = None;
        self.app.opened.above = None;
    }

    /// The folders refused that hold `place`, but for those a trust given
    /// since answers for.
    fn refused_over<'a>(&'a self, place: &'a Path) -> impl Iterator<Item = &'a Path> {
        // Trusted below the folder refused, or above it and enough for it.
        let answered = move |refused: &Path| {
            self.trusted_above(place).any(|t| {
                let reach = self.reach_of(t);
                (t.starts_with(refused) || covers(t, reach, refused))
                    && apart(t, reach, place).is_none()
            })
        };
        let refused = self.app.refused.iter().map(PathBuf::as_path);
        refused.filter(move |f| place.starts_with(f) && !answered(f))
    }

    /// The project inside `folder` whose trust `place` asks for: none when
    /// the trust in `folder` is enough.
    fn asking(&self, folder: &Path, reach: Reach, place: &Path) -> Option<PathBuf> {
        let mut project = apart(folder, reach, place)?;
        // It may itself hold another one.
        while let Some(inner) = apart(&project, self.reach_of(&project), place) {
            project = inner;
        }
        Some(project)
    }

    /// A project as the explorer shows it: its path inside the folder open,
    /// short enough for the status bar; the whole path when it is elsewhere.
    fn shown(&self, project: &Path) -> String {
        let root = self.explorer.tree.as_ref().map(|tree| tree.root());
        let inside = root.and_then(|root| {
            let inside = project.strip_prefix(root).map(Path::to_path_buf);
            inside
                .or_else(|_| {
                    let real = canonical(project);
                    real.strip_prefix(canonical(root)).map(Path::to_path_buf)
                })
                .ok()
        });
        match inside.filter(|path| !path.as_os_str().is_empty()) {
            Some(path) => path.display().to_string(),
            None => readable(project),
        }
    }

    /// What to trust before what `place` holds runs, and how: only what is
    /// really enough for it is named.
    fn why_held(&self, place: &Path) -> String {
        let t = self.strings();
        let real = canonical(place);
        let tree = self.explorer.tree.as_ref().map(|tree| tree.root());
        // The banner is that of the folder open: it says nothing of a file
        // left open by another.
        let banner = tree.filter(|root| self.app.restricted && real.starts_with(root));
        // An online project is told by its name: the folder is VYRON's own.
        if let Some(label) = self.online_label(&real) {
            return match banner {
                Some(_) => t.trust_first.to_owned(),
                None => fill(t.trust_reopen, &[&label]),
            };
        }
        if self.is_ssh_folder(&real) {
            return t.ss_not_run.to_owned();
        }
        let apart = |project: PathBuf| fill(t.trust_apart, &[&self.shown(&project)]);
        let inside = |folder: &Path| self.asking(folder, self.reach_of(folder), &real);
        if let Some(root) = banner {
            return inside(root).map_or_else(|| t.trust_first.to_owned(), apart);
        }
        if let Some(project) = self.held_apart(place) {
            // The one a link leads to is where the file is.
            let project = canonical(&project);
            return apart(inside(&project).unwrap_or(project));
        }
        // The widest one that answers for the place; else the project it is
        // in, which none of them answers for.
        let mut refused: Vec<&Path> = self.refused_over(&real).collect();
        refused.sort_by_key(|f| f.components().count());
        if let Some(enough) = refused.iter().find(|f| inside(f).is_none()) {
            return fill(t.trust_reopen, &[&readable(enough)]);
        }
        match refused.first().and_then(|f| inside(f)) {
            Some(project) => apart(project),
            None => t.trust_first.to_owned(),
        }
    }

    /// Whether what `place` holds may run; when it may not, says so, and
    /// how to trust its folder. Asked by everything that runs a program
    /// for the project.
    pub(crate) fn may_run_in(&mut self, place: &Path) -> bool {
        if crate::rule::may_run(!self.is_held(place)) {
            return true;
        }
        self.refuse_apart_of(place);
        let text = self.why_held(place);
        self.say(Level::Warn, text);
        false
    }

    /// Nothing `folder` holds runs, at the next launches either, until it
    /// is trusted.
    pub(crate) fn refuse_folder(&mut self, folder: &Path) {
        vyron_git::trust::distrust(folder);
        self.runs.stop_in(folder);
        self.running.kits.forget();
        self.change_refused(|list| {
            if !list.iter().any(|f| f == folder) {
                list.push(folder.to_path_buf());
            }
        });
    }

    /// `folder` was trusted, and what it answers for with it: a project it
    /// only groups with others stays refused.
    pub(crate) fn no_longer_refuse(&mut self, folder: &Path) {
        let reach = self.reach_of(folder);
        for held in self.app.refused.iter().filter(|f| covers(folder, reach, f)) {
            vyron_git::trust::trust(held);
        }
        self.change_refused(|list| list.retain(|f| !covers(folder, reach, f)));
    }

    /// Changes the folders refused, here and in the file, which another
    /// window of VYRON may have changed since.
    fn change_refused(&mut self, change: impl Fn(&mut Vec<PathBuf>)) {
        let known = self.app.refused.clone();
        change(&mut self.app.refused);
        let Some(file) = self.paths.as_ref().map(|p| file_of(&p.state)) else {
            return;
        };
        if let Err(e) = change_file(&file, &known, change) {
            tracing::warn!("could not save {}: {e}", file.display());
            if e.kind() == std::io::ErrorKind::Unsupported {
                self.tell_refused_newer();
            }
        }
    }

    /// Says that a newer VYRON wrote the list of the folders refused: this
    /// one does not know them, and which are is worth a look.
    pub(crate) fn tell_refused_newer(&mut self) {
        if let Some(file) = self.paths.as_ref().map(|p| file_of(&p.state))
            && self.is_new_newer(&file)
        {
            self.notice(Notice::new(self.strings().sf_refused_newer));
        }
    }

    /// At launch, when what VYRON remembers does not say which folders are
    /// trusted. The first time, those opened before are. Otherwise an older
    /// VYRON, which knows no trust, was opened since: the copy before says who
    /// was trusted, but for the folders refused; without it, nobody is.
    ///
    /// A VYRON of 20 to 23 December 2026 left no trace of a folder it
    /// restricted, when an older one passed after it: the files are those of
    /// a first time. The person is told, then, that these folders are trusted.
    pub(crate) fn trust_again(&mut self) -> Told {
        if !self.app.trust_folders || self.state.trusted_folders.is_some() {
            return Told::Nothing;
        }
        let state = self.paths.as_ref().map(|p| p.state.clone());
        let before = state.as_deref().map(State::trust_before);
        let refused = state.as_deref().map_or(Ok(None), |s| look(&file_of(s)));
        let first = matches!(before, None | Some(TrustBefore::NoCopy)) && refused == Ok(None);
        // Trusted for the time of the look: it tells what was known.
        self.state.trust_known_folders();
        let known = self.state.trusted_folders.clone().unwrap_or_default();
        let told = if first {
            (!known.is_empty()).then_some(Told::KnownTrusted)
        } else {
            let safe = refused.is_ok();
            let refused = refused.ok().flatten().unwrap_or_default();
            let before = match before {
                Some(TrustBefore::Trusted(folders)) if safe => folders,
                _ => Vec::new(),
            };
            let trusted = self.but_for(before.clone(), &refused);
            let left_out = trusted.len() < before.len();
            self.state.trusted_folders = Some(trusted);
            // One refused asked already.
            let refused: Vec<PathBuf> = refused.iter().map(|f| canonical(f)).collect();
            let asks = |f: &PathBuf| {
                let real = canonical(f);
                !self.covers(f) && !refused.iter().any(|r| is_in(&real, r))
            };
            (left_out || known.iter().any(asks)).then_some(Told::OlderPassed)
        };
        self.save_state();
        told.unwrap_or(Told::Nothing)
    }

    /// The folders of `trusted` whose trust gives none to one of `refused`:
    /// neither one of them, nor what is in one, nor what answers for one.
    fn but_for(&self, mut trusted: Vec<PathBuf>, refused: &[PathBuf]) -> Vec<PathBuf> {
        let refused: Vec<PathBuf> = refused.iter().map(|f| canonical(f)).collect();
        trusted.retain(|folder| {
            let folder = canonical(folder);
            let reach = self.reach_of(&folder);
            let gives =
                |refused: &PathBuf| is_in(&folder, refused) || covers(&folder, reach, refused);
            !refused.iter().any(gives)
        });
        trusted
    }

    /// At launch, before any file opens: the folders refused before still
    /// are. Those opened lately and never trusted are too, for the versions
    /// of VYRON that kept no list. The person is to be told of a list that
    /// was not read.
    pub(crate) fn refuse_again(&mut self) -> Refused {
        if !self.app.trust_folders {
            return Refused::Read;
        }
        let mut read = Refused::Read;
        let mut known = Vec::new();
        if let Some(file) = self.paths.as_ref().map(|p| file_of(&p.state)) {
            let _held = file
                .exists()
                .then(|| Held::lock(&file, Duration::from_millis(200)));
            match safe_file::read(&file, HOW, parse) {
                Found::Good(folders) => known = folders,
                Found::Previous(folders) => {
                    // The copy holds the same: nothing is lost.
                    tracing::warn!("{} was damaged: its copy was read", file.display());
                    known = folders;
                }
                Found::Missing => {}
                Found::Newer => read = Refused::Newer,
                Found::Damaged(_) | Found::Unreadable(_) => read = Refused::Lost,
            }
        }
        known.extend(self.state.recent_folders.iter().cloned());
        known.extend(self.state.sessions.iter().filter_map(|s| s.folder.clone()));
        for folder in known {
            if self.covers(&folder) || self.app.refused.contains(&folder) {
                continue;
            }
            vyron_git::trust::distrust(&folder);
            self.app.refused.push(folder);
        }
        // Those trusted inside one refused keep their Git.
        for folder in self.state.trusted_folders.iter().flatten() {
            if self.app.refused.iter().any(|f| folder.starts_with(f)) {
                vyron_git::trust::trust(folder);
            }
        }
        read
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Options;
    use std::path::PathBuf;
    use vyron_core::{CommandId, Language, Locale};
    use vyron_filesystem::tasks::{Group, Source, Task};
    use vyron_panel::host::Host;

    /// A folder never opened before, open: its files, and the first one
    /// shown.
    fn stranger(name: &str, files: &[(&str, &str)]) -> (Workbench, PathBuf) {
        let dir = std::env::temp_dir().join(format!("vyron-held-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, text) in files {
            let file = dir.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let mut wb = Workbench::new(Options {
            trust_folders: true,
            ..Options::default()
        });
        wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
        wb.open_folder(dir.clone());
        if let Some((first, _)) = files.first() {
            wb.open_path(dir.join(first));
        }
        wb.wait_until_idle();
        assert!(wb.is_restricted());
        wb.message = None;
        (wb, dir)
    }

    /// Fails unless the refusal was just said and no terminal opened.
    #[track_caller]
    fn refused(wb: &mut Workbench) {
        let said = wb.message.take().map(|m| m.text);
        assert_eq!(said.as_deref(), Some(wb.strings().trust_first));
        assert!(wb.running.terminal.tabs.is_empty(), "a terminal opened");
    }

    /// The same, for what is in `folder`, which is not open any more: there
    /// is no banner to send the person to.
    #[track_caller]
    fn refused_of(wb: &mut Workbench, folder: &Path) {
        let folder = readable(&canonical(folder));
        let said = wb.message.take().map(|m| m.text);
        assert_eq!(said, Some(fill(wb.strings().trust_reopen, &[&folder])));
        assert!(wb.running.terminal.tabs.is_empty(), "a terminal opened");
    }

    fn greet() -> Task {
        Task {
            name: "greet".into(),
            first: Vec::new(),
            command: "echo hello".into(),
            folder: PathBuf::new(),
            source: Source::User,
            group: Group::Other,
        }
    }

    /// Written by VYRON 0.1.0: what was refused stays refused after an update.
    #[test]
    fn the_folders_an_older_vyron_refused_are_read() {
        let dir = std::env::temp_dir().join(format!("vyron-refused-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = file_of(&dir.join("state.toml"));
        std::fs::write(&file, include_bytes!("../tests/kept/1/refused.json")).unwrap();
        let folders = ["/home/nora/downloads/tool", "/home/nora/café"].map(PathBuf::from);
        assert_eq!(read(&file), folders);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_list_cut_forgets_no_folder_refused() {
        let dir = std::env::temp_dir().join(format!("vyron-refused-cut-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = file_of(&dir.join("state.toml"));
        let [one, two] = ["/home/nora/one", "/home/nora/two"].map(PathBuf::from);
        let add = |file: &Path, known: &[PathBuf], folder: &PathBuf| {
            change_file(file, known, |list| list.push(folder.clone()))
        };
        add(&file, &[], &one).unwrap();
        let whole = std::fs::read(&file).unwrap();
        for len in 0..whole.len() {
            std::fs::write(&file, &whole[..len]).unwrap();
            assert_eq!(read(&file), std::slice::from_ref(&one), "{len}");
        }
        // The next one is added to them, and puts the file right.
        add(&file, &[], &two).unwrap();
        assert_eq!(read(&file), [one.clone(), two.clone()]);
        // Trusted since: a cut does not bring it back.
        change_file(&file, &[], |list| list.retain(|f| *f != one)).unwrap();
        std::fs::write(&file, "[").unwrap();
        assert_eq!(read(&file), std::slice::from_ref(&two));
        // Nothing left to read: what is in memory.
        std::fs::write(&file, "[").unwrap();
        std::fs::write(safe_file::previous_of(&file), "").unwrap();
        add(&file, std::slice::from_ref(&two), &one).unwrap();
        assert_eq!(read(&file), [two, one.clone()]);
        // A newer VYRON wrote it.
        let newer = r#"{"version": 2, "folders": []}"#;
        std::fs::write(&file, newer).unwrap();
        assert!(add(&file, &[], &one).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_task_waits_for_the_folder_to_be_trusted() {
        let (mut wb, dir) = stranger("task", &[]);
        wb.run(CommandId::RunTask);
        refused(&mut wb);
        wb.run_task(greet());
        refused(&mut wb);
        assert!(wb.running.tasks.last.is_none(), "it did not run");
        wb.trust_folder();
        wb.run_task(greet());
        assert_eq!(wb.running.terminal.tabs.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_studio_runs_nothing_in_a_folder_not_trusted() {
        // How Model Studio and Game Studio run a model, a game, an editor.
        let (mut wb, dir) = stranger("studio", &[]);
        Host::run_in_terminal(&mut wb, "The game".into(), "echo hello".into());
        refused(&mut wb);
        // The packages of a release, on this computer whatever is joined.
        let send = |wb: &mut Workbench| {
            let commands = ["echo one".to_owned(), "echo two".to_owned()];
            Host::run_here_in_terminal(wb, &dir, "Publish".into(), &commands)
        };
        assert!(!send(&mut wb));
        refused(&mut wb);
        assert!(!Host::may_run(&mut wb, &dir));
        refused(&mut wb);
        wb.trust_folder();
        assert!(Host::may_run(&mut wb, &dir));
        Host::run_in_terminal(&mut wb, "The game".into(), "echo hello".into());
        assert_eq!(wb.running.terminal.tabs.len(), 1);
        assert!(send(&mut wb));
        assert_eq!(wb.running.terminal.tabs.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_line_of_a_file_is_not_sent_to_the_terminal() {
        let (mut wb, dir) = stranger("line", &[("setup.sh", "echo hello\n")]);
        wb.run(CommandId::RunSelectionInTerminal);
        refused(&mut wb);
        wb.trust_folder();
        wb.run(CommandId::RunSelectionInTerminal);
        assert_eq!(wb.running.terminal.tabs.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_language_server_is_installed_from_a_folder_not_trusted() {
        // An installer reads the `.npmrc` of the folder where it runs.
        let (mut wb, dir) = stranger("install", &[("a.py", "x = 1\n")]);
        wb.lsp_install(Language::Python, "Pyright", "echo installing".into());
        refused(&mut wb);
        assert!(wb.language.lsp.installing.is_none());
        wb.trust_folder();
        wb.lsp_install(Language::Python, "Pyright", "echo installing".into());
        assert_eq!(wb.running.terminal.tabs.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_live_preview_waits_for_the_folder_to_be_trusted() {
        let page = "<script>alert('hello')</script>";
        let (mut wb, dir) = stranger("live", &[("index.html", page)]);
        wb.run(CommandId::LivePreview);
        refused(&mut wb);
        assert!(wb.files.live.is_none() && wb.app.open_url.is_none());
        wb.trust_folder();
        wb.run(CommandId::LivePreview);
        assert!(wb.files.live.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_debugger_waits_for_the_folder_to_be_trusted() {
        let (mut wb, dir) = stranger("debug", &[("a.py", "x = 1\n")]);
        wb.run(CommandId::StartDebugging);
        refused(&mut wb);
        assert!(wb.running.debug.run.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The Python of an environment is a program of the project: even to
    /// ask it whether it has debugpy starts it.
    #[cfg(unix)]
    #[test]
    fn the_environment_of_a_project_waits_for_the_folder_to_be_trusted() {
        use std::os::unix::fs::PermissionsExt;
        let (mut wb, dir) = stranger(
            "debug-venv",
            &[
                ("a.py", "x = 1\n"),
                (".venv/bin/python", "#!/bin/sh\ntouch \"$0.ran\"\nexit 3\n"),
            ],
        );
        let python = dir.join(".venv/bin/python");
        std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755)).unwrap();
        let ran = dir.join(".venv/bin/python.ran");
        let _ = wb.repaint.set(egui::Context::default());
        wb.run(CommandId::StartDebugging);
        refused(&mut wb);
        // What a frame of the window does.
        wb.debug_poll();
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!ran.exists(), "nothing of the project ran");
        wb.trust_folder();
        wb.run(CommandId::StartDebugging);
        let start = std::time::Instant::now();
        while !ran.exists() {
            assert!(start.elapsed().as_secs() < 20, "it is used once trusted");
            wb.debug_poll();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn neovim_starts_once_the_folder_is_trusted() {
        // Its plugins start Git and the language servers by themselves.
        let (mut wb, dir) = stranger("nvim", &[("a.py", "x = 1\n")]);
        // A program that is not there: the refusal is before the search.
        wb.change_settings(|s| s.neovim.path = "vyron-no-such-nvim".into());
        let _ = wb.repaint.set(egui::Context::default());
        wb.toggle_neovim();
        wb.nvim_poll();
        refused(&mut wb);
        wb.nvim_poll();
        assert!(wb.message.is_none(), "said once");
        wb.trust_folder();
        wb.message = None;
        wb.nvim_poll();
        let started = wb.app.nvim.view.is_some();
        assert!(started || wb.message.is_some(), "it is looked for now");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_a_closed_folder_left_open_still_does_not_run() {
        let (mut wb, dir) = stranger("closed", &[("a.py", "x = 1\n")]);
        let file = dir.join("a.py");
        wb.close_folder();
        assert!(!wb.is_restricted());
        assert!(wb.is_held(&file), "its folder is still not trusted");
        wb.message = None;
        wb.run(CommandId::RunSelectionInTerminal);
        refused_of(&mut wb, &dir);
        wb.run(CommandId::StartDebugging);
        refused_of(&mut wb, &dir);
        // Another folder, trusted, does not change that, and is not held.
        let other = std::env::temp_dir().join(format!("vyron-held-other-{}", std::process::id()));
        std::fs::create_dir_all(&other).unwrap();
        let other = other.canonicalize().unwrap();
        wb.state.trust(&other);
        wb.open_folder(other.clone());
        assert!(!wb.is_restricted() && !wb.is_held(&other));
        assert!(wb.is_held(&file));
        assert!(!wb.may_run_in(&file));
        refused_of(&mut wb, &dir);
        // Trusted at last, with the folder that holds it.
        wb.state.trust(&canonical(&dir));
        assert!(!wb.is_held(&file));
        for folder in [dir, other] {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    #[test]
    fn a_folder_refused_stays_so_at_the_next_launch() {
        let (first, dir) = stranger("again", &[("a.py", "x = 1\n")]);
        drop(first);
        let dir = canonical(&dir);
        let data = std::env::temp_dir().join(format!("vyron-held-data-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        // Another process: nothing is left in the memory of the one before.
        let launch = || {
            vyron_git::trust::trust(&dir);
            let mut wb = Workbench::new(Options {
                paths: Some(vyron_settings::Paths::under(&data, &data)),
                trust_folders: true,
                ..Options::default()
            });
            wb.wait_until_idle();
            wb
        };
        let file = dir.join("a.py");
        let mut wb = launch();
        wb.open_folder(dir.clone());
        wb.open_path(file.clone());
        wb.wait_until_idle();
        wb.close_folder();
        // Not only known by the list of the folders opened lately.
        wb.forget_recent();
        wb.remember_session();
        drop(wb);

        let mut wb = launch();
        assert!(!wb.is_restricted());
        assert!(wb.active_document().is_some_and(|d| d.is_file(&file)));
        assert!(wb.is_held(&file), "its folder is still not trusted");
        assert!(!vyron_git::trust::allowed(&file), "nor does git run there");
        wb.message = None;
        wb.run(CommandId::RunSelectionInTerminal);
        refused_of(&mut wb, &dir);
        // Trusted, it is for good.
        wb.open_folder(dir.clone());
        wb.trust_folder();
        wb.close_folder();
        assert!(!wb.is_held(&file));
        drop(wb);
        assert!(read(&file_of(&data.join("state.toml"))).is_empty());
        assert!(!launch().is_held(&file));
        for folder in [dir, data] {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    #[test]
    fn a_project_trusted_in_a_folder_refused_keeps_its_git() {
        let (first, dir) = stranger("inside", &[]);
        drop(first);
        let dir = canonical(&dir);
        let project = dir.join("project");
        std::fs::create_dir_all(&project).unwrap();
        vyron_git::trust::trust(&dir);
        let mut wb = Workbench::new(Options {
            trust_folders: true,
            ..Options::default()
        });
        wb.state.trust(&project);
        wb.state.remember_folder(&dir);
        wb.refuse_again();
        assert!(vyron_git::trust::allowed(&project));
        assert!(!wb.is_held(&project));
        assert!(wb.is_held(&dir.join("other")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn neovim_does_not_cover_what_was_typed_while_it_waited() {
        let (mut wb, dir) = stranger("typed", &[("a.py", "x = 1\n")]);
        wb.change_settings(|s| s.neovim.path = "vyron-no-such-nvim".into());
        let _ = wb.repaint.set(egui::Context::default());
        wb.toggle_neovim();
        wb.nvim_poll();
        refused(&mut wb);
        let doc = wb.active_document_mut().unwrap();
        doc.buffer.insert("y = 2\n");
        wb.trust_folder();
        wb.nvim_poll();
        let said = wb.message.take().map(|m| m.text);
        assert_eq!(said.as_deref(), Some(wb.strings().nvim_unsaved));
        assert!(!wb.neovim_running());
        wb.nvim_poll();
        assert!(wb.message.is_none(), "said once");
        // Written: Neovim will read it from the disk.
        let index = wb.active.unwrap();
        assert!(wb.save(index));
        wb.wait_until_idle();
        assert_eq!(wb.dirty_count(), 0);
        wb.message = None;
        wb.nvim_poll();
        let started = wb.app.nvim.view.is_some();
        assert!(started || wb.message.is_some(), "it is looked for now");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
