//! What an extension keeps from one command to the next: texts, each by a
//! name, for every project or for the one open.
//!
//! Each extension has a folder of its own, beside those of the extensions, so
//! that a new version finds it again. In it, `everywhere.toml` and a file by
//! project. An extension never says which folder: VYRON knows which one runs,
//! and in which project, so that it cannot ask for what another keeps.
//!
//! A command works on what was there when it first asked, and what it changed
//! is written once it succeeded: one that fails, or is stopped, changes
//! nothing. Another window may have written since: only what this command
//! changed is.

use crate::kept::{self, Found, Held};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

/// The most one extension keeps for every project, and as much for each:
/// names and texts, in bytes.
pub const MOST_KEPT: usize = 1 << 20;
/// The most texts it keeps in one place.
pub const MOST_NAMES: usize = 1_000;
/// The longest name of a text, in bytes.
pub const MOST_NAME: usize = 200;
/// A file larger than this was not written by VYRON: at worst, each byte is
/// written as six.
const MOST_FILE: u64 = 8 << 20;

/// `kept_get`, `kept_set`… without the permission.
pub const KEPT_REFUSED: i64 = -1;
/// `kept_get` of a name nothing is kept by.
pub const KEPT_NOTHING: i64 = -2;
/// What is asked is of the project, and none is open that VYRON knows.
pub const KEPT_NO_PROJECT: i64 = -4;
/// There is no room left: [`MOST_KEPT`], [`MOST_NAMES`].
pub const KEPT_FULL: i64 = -5;
/// The name is empty, longer than [`MOST_NAME`] or has an end of line; or it
/// is not text.
pub const KEPT_BAD_NAME: i64 = -6;

/// Where a text is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// For every project.
    Everywhere,
    /// For the project open.
    Project,
}

impl Place {
    /// As a module says it.
    pub(crate) fn of(said: u32) -> Option<Place> {
        match said {
            0 => Some(Place::Everywhere),
            1 => Some(Place::Project),
            _ => None,
        }
    }
}

/// Why what an extension keeps could not be read or written: the command is
/// stopped, for it would work on something else than what it kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unkept(pub(crate) String);

impl fmt::Display for Unkept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unkept {}

/// A file, as it is written.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// The texts, by their names.
    values: BTreeMap<String, String>,
    /// What a newer VYRON keeps here, written again as it is.
    #[serde(flatten)]
    rest: toml::Table,
}

/// The folder of one extension, and the project open.
#[derive(Debug, Clone)]
pub(crate) struct Drawer {
    /// The folder of what it keeps.
    folder: PathBuf,
    /// Its own folder, as long as it is installed.
    owner: PathBuf,
    /// The project, by the name what is kept of it has.
    project: Option<String>,
}

impl Drawer {
    /// That of an extension installed in `owner`, itself in the folder of all
    /// the extensions.
    pub(crate) fn of(extensions: &Path, owner: &Path, id: &str) -> Drawer {
        Drawer {
            folder: folder(extensions).join(id),
            owner: owner.to_path_buf(),
            project: None,
        }
    }

    /// The same, with this project open. A name that could lead elsewhere is
    /// no project.
    pub(crate) fn with_project(mut self, project: Option<String>) -> Drawer {
        self.project = project.filter(|name| {
            (1..=128).contains(&name.len())
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
        self
    }

    fn file(&self, place: Place) -> Option<PathBuf> {
        Some(match place {
            Place::Everywhere => self.folder.join("everywhere.toml"),
            Place::Project => {
                let project = self.project.as_ref()?;
                self.folder.join(format!("project-{project}.toml"))
            }
        })
    }
}

/// The folder of what every extension keeps, beside theirs.
fn folder(extensions: &Path) -> PathBuf {
    let mut name = extensions.file_name().unwrap_or_default().to_owned();
    name.push("-kept");
    extensions.with_file_name(name)
}

/// The size of what an extension keeps, nothing of it being 0.
pub(crate) fn size(extensions: &Path, id: &str) -> u64 {
    let Ok(files) = std::fs::read_dir(folder(extensions).join(id)) else {
        return 0;
    };
    files
        .flatten()
        .filter(|file| file.path().extension().is_some_and(|e| e == "toml"))
        .filter_map(|file| file.metadata().ok())
        .map(|metadata| metadata.len())
        .sum()
}

/// Erases what an extension keeps.
pub(crate) fn erase(extensions: &Path, id: &str) -> std::io::Result<()> {
    match std::fs::remove_dir_all(folder(extensions).join(id)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

/// What a command reads and changes.
#[derive(Debug)]
pub(crate) struct Visit {
    drawer: Drawer,
    everywhere: Option<Open>,
    project: Option<Open>,
    /// What to tell of it in the log of the extension.
    pub(crate) notes: Vec<String>,
}

/// A place once it was asked for.
#[derive(Debug, Default)]
struct Open {
    values: BTreeMap<String, String>,
    /// The names of what the command changed.
    changed: BTreeSet<String>,
}

impl Visit {
    pub(crate) fn new(drawer: Drawer) -> Visit {
        Visit {
            drawer,
            everywhere: None,
            project: None,
            notes: Vec::new(),
        }
    }

    /// A place, read the first time; none for the project when there is none.
    fn open(&mut self, place: Place) -> Result<Option<&mut Open>, Unkept> {
        let Some(file) = self.drawer.file(place) else {
            return Ok(None);
        };
        let slot = match place {
            Place::Everywhere => &mut self.everywhere,
            Place::Project => &mut self.project,
        };
        if slot.is_none() {
            // Another window does not write it while it is read.
            let _held = file.exists().then(|| Held::lock(&file));
            let (kept, damaged) = read(&file)?;
            if damaged {
                let name = file.file_name().unwrap_or_default().display();
                self.notes.push(format!(
                    "VYRON: what it kept in {name} was damaged; it was set aside, and what could be read again was"
                ));
            }
            *slot = Some(Open {
                values: kept.values,
                changed: BTreeSet::new(),
            });
        }
        Ok(slot.as_mut())
    }

    /// A text, or why there is none.
    pub(crate) fn get(&mut self, place: Place, name: &str) -> Result<Result<&str, i64>, Unkept> {
        let Some(open) = self.open(place)? else {
            return Ok(Err(KEPT_NO_PROJECT));
        };
        Ok(open
            .values
            .get(name)
            .map(String::as_str)
            .ok_or(KEPT_NOTHING))
    }

    /// The names of the texts, in their order, a line each.
    pub(crate) fn names(&mut self, place: Place) -> Result<Result<String, i64>, Unkept> {
        let Some(open) = self.open(place)? else {
            return Ok(Err(KEPT_NO_PROJECT));
        };
        let names: Vec<&str> = open.values.keys().map(String::as_str).collect();
        Ok(Ok(names.join("\n")))
    }

    /// Keeps a text, in place of the one of this name; or forgets it. 0, or
    /// why not.
    pub(crate) fn set(
        &mut self,
        place: Place,
        name: &str,
        text: Option<String>,
    ) -> Result<i64, Unkept> {
        if !is_name(name) {
            return Ok(KEPT_BAD_NAME);
        }
        let Some(open) = self.open(place)? else {
            return Ok(KEPT_NO_PROJECT);
        };
        match text {
            None => {
                if open.values.remove(name).is_none() {
                    return Ok(0);
                }
            }
            Some(text) => {
                let before = open.values.insert(name.to_owned(), text);
                if is_full(&open.values) {
                    match before {
                        Some(before) => open.values.insert(name.to_owned(), before),
                        None => open.values.remove(name),
                    };
                    return Ok(KEPT_FULL);
                }
                if before.as_ref() == open.values.get(name) {
                    return Ok(0);
                }
            }
        }
        open.changed.insert(name.to_owned());
        Ok(0)
    }

    /// Writes what the command changed, once it succeeded.
    pub(crate) fn keep(&self) -> Result<(), Unkept> {
        for (place, open) in [
            (Place::Everywhere, &self.everywhere),
            (Place::Project, &self.project),
        ] {
            let Some(open) = open.as_ref().filter(|open| !open.changed.is_empty()) else {
                continue;
            };
            if let Some(file) = self.drawer.file(place) {
                self.write(&file, open)?;
            }
        }
        Ok(())
    }

    fn write(&self, file: &Path, open: &Open) -> Result<(), Unkept> {
        // Removed while it ran, it leaves nothing behind.
        if !self.drawer.owner.is_dir() {
            return Err(Unkept("the extension is not installed any more".into()));
        }
        let disk = |e: std::io::Error| Unkept(e.to_string());
        create(&self.drawer.folder).map_err(disk)?;
        let _held = Held::lock(file);
        let (mut kept, _) = read(file)?;
        for name in &open.changed {
            match open.values.get(name) {
                Some(text) => kept.values.insert(name.clone(), text.clone()),
                None => kept.values.remove(name),
            };
        }
        if is_full(&kept.values) {
            return Err(Unkept(format!(
                "it keeps {} KB at most, and another window filled them",
                MOST_KEPT >> 10
            )));
        }
        let text = toml::to_string(&kept).map_err(|e| Unkept(e.to_string()))?;
        kept::write(file, text.as_bytes()).map_err(disk)
    }
}

/// Whether a text may have this name.
fn is_name(name: &str) -> bool {
    (1..=MOST_NAME).contains(&name.len()) && !name.contains(char::is_control)
}

fn is_full(values: &BTreeMap<String, String>) -> bool {
    let bytes: usize = values
        .iter()
        .map(|(name, text)| name.len() + text.len())
        .sum();
    values.len() > MOST_NAMES || bytes > MOST_KEPT
}

/// The file as it is now, and whether it was damaged. One that is damaged was given another name, and is
/// begun again; one that cannot be read, or that a newer VYRON wrote, is left.
fn read(file: &Path) -> Result<(Kept, bool), Unkept> {
    let too_large = std::fs::metadata(file).is_ok_and(|m| m.len() > MOST_FILE);
    if too_large {
        return Err(Unkept(format!("{} is too large", file.display())));
    }
    match kept::read(file, |bytes| toml::from_slice::<Kept>(bytes).ok()) {
        Found::Good(kept) => Ok((kept, false)),
        Found::Previous(kept) => Ok((kept, true)),
        Found::Missing => Ok((Kept::default(), false)),
        Found::Damaged => Ok((Kept::default(), true)),
        Found::Newer => Err(Unkept("a newer VYRON wrote it".into())),
        Found::Unreadable(e) => Err(Unkept(e.to_string())),
    }
}

/// Makes the folder: the texts of the person may be in it, which are for them
/// alone.
pub(crate) fn create(folder: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drawer in a folder of its own.
    fn drawer(name: &str, project: Option<&str>) -> (PathBuf, Drawer) {
        let dir = std::env::temp_dir().join(format!("vyron-drawer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let extensions = dir.join("extensions");
        let owner = extensions.join("nora.notes");
        std::fs::create_dir_all(&owner).unwrap();
        let drawer = Drawer::of(&extensions, &owner, "nora.notes");
        (dir, drawer.with_project(project.map(str::to_owned)))
    }

    const EVERY: Place = Place::Everywhere;

    #[test]
    fn what_is_kept_is_found_again_and_forgotten() {
        let (dir, drawer) = drawer("again", Some("p1"));
        let mut visit = Visit::new(drawer.clone());
        assert_eq!(visit.get(EVERY, "count"), Ok(Err(KEPT_NOTHING)));
        let text = "é\n\"\u{1}'''".to_owned();
        assert_eq!(visit.set(EVERY, "count", Some(text.clone())), Ok(0));
        assert_eq!(visit.set(Place::Project, "count", Some("2".into())), Ok(0));
        // It sees at once what it changed; another only once it is kept.
        assert_eq!(visit.get(EVERY, "count"), Ok(Ok(text.as_str())));
        assert_eq!(
            Visit::new(drawer.clone()).get(EVERY, "count"),
            Ok(Err(KEPT_NOTHING))
        );
        visit.keep().unwrap();
        let mut visit = Visit::new(drawer.clone());
        assert_eq!(visit.get(EVERY, "count"), Ok(Ok(text.as_str())));
        assert_eq!(visit.get(Place::Project, "count"), Ok(Ok("2")));
        assert_eq!(visit.names(EVERY), Ok(Ok("count".into())));
        assert_eq!(visit.set(EVERY, "count", None), Ok(0));
        visit.keep().unwrap();
        assert_eq!(Visit::new(drawer).names(EVERY), Ok(Ok(String::new())));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_project_does_not_see_what_is_of_another() {
        let (dir, one) = drawer("projects", Some("p1"));
        let mut visit = Visit::new(one.clone());
        visit
            .set(Place::Project, "todo", Some("tea".into()))
            .unwrap();
        visit.keep().unwrap();
        let two = one.clone().with_project(Some("p2".into()));
        assert_eq!(
            Visit::new(two).get(Place::Project, "todo"),
            Ok(Err(KEPT_NOTHING))
        );
        for nowhere in [None, Some(""), Some("../p1"), Some("a/b"), Some("a.b")] {
            let none = one.clone().with_project(nowhere.map(str::to_owned));
            let mut visit = Visit::new(none);
            assert_eq!(visit.get(Place::Project, "todo"), Ok(Err(KEPT_NO_PROJECT)));
            assert_eq!(
                visit.set(Place::Project, "todo", Some("x".into())),
                Ok(KEPT_NO_PROJECT)
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn two_windows_write_each_what_it_changed() {
        let (dir, drawer) = drawer("windows", None);
        let mut one = Visit::new(drawer.clone());
        let mut two = Visit::new(drawer.clone());
        one.set(EVERY, "a", Some("1".into())).unwrap();
        two.set(EVERY, "b", Some("2".into())).unwrap();
        one.keep().unwrap();
        two.keep().unwrap();
        assert_eq!(Visit::new(drawer).names(EVERY), Ok(Ok("a\nb".into())));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn there_is_so_much_room_and_no_more() {
        let (dir, drawer) = drawer("room", None);
        let mut visit = Visit::new(drawer);
        let long = "x".repeat(MOST_KEPT);
        assert_eq!(visit.set(EVERY, "a", Some(long.clone())), Ok(KEPT_FULL));
        assert_eq!(visit.set(EVERY, "a", Some("1".into())), Ok(0));
        // What did not fit leaves what was there.
        assert_eq!(visit.set(EVERY, "a", Some(long)), Ok(KEPT_FULL));
        assert_eq!(visit.get(EVERY, "a"), Ok(Ok("1")));
        for n in 1..MOST_NAMES {
            assert_eq!(visit.set(EVERY, &format!("n{n}"), Some("".into())), Ok(0));
        }
        assert_eq!(visit.set(EVERY, "more", Some("".into())), Ok(KEPT_FULL));
        let long = "n".repeat(MOST_NAME + 1);
        for bad in ["", "a\nb", long.as_str()] {
            assert_eq!(visit.set(EVERY, bad, None), Ok(KEPT_BAD_NAME));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_a_newer_vyron_wrote_is_left_as_it_is() {
        let (dir, drawer) = drawer("newer", None);
        let file = drawer.file(EVERY).unwrap();
        create(&drawer.folder).unwrap();
        let newer = "version = 99\n[values]\na = \"1\"\n";
        std::fs::write(&file, newer).unwrap();
        assert!(Visit::new(drawer.clone()).get(EVERY, "a").is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
        // Of this version, what is not known is written again.
        std::fs::write(&file, "[later]\nb = 2\n[values]\na = \"1\"\n").unwrap();
        let mut visit = Visit::new(drawer);
        visit.set(EVERY, "a", Some("3".into())).unwrap();
        visit.keep().unwrap();
        let now = std::fs::read_to_string(&file).unwrap();
        assert!(now.contains("b = 2") && now.contains("a = \"3\""), "{now}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_file_is_set_aside_and_its_copy_read() {
        let (dir, drawer) = drawer("damaged", None);
        let mut visit = Visit::new(drawer.clone());
        visit.set(EVERY, "a", Some("1".into())).unwrap();
        visit.keep().unwrap();
        std::fs::write(drawer.file(EVERY).unwrap(), "[values\n").unwrap();
        let mut visit = Visit::new(drawer);
        assert_eq!(visit.get(EVERY, "a"), Ok(Ok("1")));
        assert!(visit.notes[0].contains("everywhere.toml was damaged"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn once_removed_an_extension_leaves_nothing_behind() {
        let (dir, drawer) = drawer("removed", None);
        let extensions = dir.join("extensions");
        let mut visit = Visit::new(drawer.clone());
        visit.set(EVERY, "a", Some("1".into())).unwrap();
        visit.keep().unwrap();
        assert!(size(&extensions, "nora.notes") > 0);
        // Its last command ends after it was removed.
        visit.set(EVERY, "a", Some("2".into())).unwrap();
        std::fs::remove_dir_all(&drawer.owner).unwrap();
        erase(&extensions, "nora.notes").unwrap();
        assert!(visit.keep().is_err());
        assert_eq!(size(&extensions, "nora.notes"), 0);
        assert!(!drawer.folder.exists());
        erase(&extensions, "nora.notes").unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn what_is_kept_is_for_the_person_alone() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, drawer) = drawer("alone", None);
        let mut visit = Visit::new(drawer.clone());
        visit.set(EVERY, "a", Some("1".into())).unwrap();
        visit.keep().unwrap();
        let mode = std::fs::metadata(&drawer.folder).unwrap().permissions();
        assert_eq!(mode.mode() & 0o077, 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
