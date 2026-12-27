//! The folder of another computer, as this one has it: its list, and the
//! files that were opened. Each file comes when it is asked for, and stays
//! here, so that a cut never takes away what the person is writing.
//!
//! The names come from the other computer: only a plain name becomes a file
//! here, and nothing is written but by the [`Door`], in the copy. No link is
//! ever made: a link there is read as the file it leads to, inside the
//! folder.

use crate::wire::{Fault, Kind, Text, Wire};
use crate::{Address, wire};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use vyron_core::paths::odd_on_windows;
use vyron_core::safe_file::{self, Found, Held, How, Parsed};
use vyron_filesystem::{Away, By, Changes, Door, Exclude, copies, inside};
use vyron_platform_core::ProjectId;

mod forget;
mod names;
mod news;
mod send;

pub use forget::{Inside, forget, forget_old};
pub use names::{Kept as Stays, Removed};
pub use news::{Empty, Look, News};
use send::Wait;
pub use send::{Agreed, Seen, Sent, Went};

/// The format of the two files kept beside the copy.
const VERSION: u32 = 1;
/// What the copy knows of itself.
const COPY: &str = "copy.json";
/// The files there, at the last look.
const LIST: &str = "list.json";
const HOW: How = How {
    private: true,
    previous: true,
};
/// How long another window is waited for: it writes a file or two.
const WAIT: Duration = Duration::from_secs(10);
/// The names a folder may have in all: above, VYRON asks for one of its
/// folders.
pub const MOST: usize = 100_000;
/// The largest file that comes.
pub const LARGEST: usize = 64 * 1024 * 1024;
/// The longest path, from the folder. A server could make them longer
/// without end.
const LONGEST: usize = 4096;
/// The files read before they are written down: with the largest ones, this
/// is what the memory holds.
const TOGETHER: usize = 64;
/// How often a file that moves while it is read is read again.
const AGAIN: usize = 2;

/// Why the work on the whole copy stopped.
#[derive(Debug)]
pub enum Trouble {
    /// The other computer.
    There(Fault),
    /// The folder there has more than [`MOST`] names.
    TooMany,
    /// The disk of this computer.
    Here(io::Error),
    /// A newer VYRON made this copy.
    Newer,
    /// What says where the copy comes from is that of another folder.
    Other,
    /// Another window is sending its files, or has the copy open.
    Busy,
    /// So many files of the copy are only here.
    Waits(usize),
}

impl From<Fault> for Trouble {
    fn from(fault: Fault) -> Trouble {
        Trouble::There(fault)
    }
}

impl From<io::Error> for Trouble {
    fn from(error: io::Error) -> Trouble {
        Trouble::Here(error)
    }
}

/// Why a file there is shown, and cannot be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Odd {
    /// This system cannot write its name.
    Name,
    /// This disk takes its name for that of another one.
    Twin,
    /// Neither a file nor a folder: a pipe, a device.
    Special,
    /// Its path is too long.
    Deep,
}

/// A file or a folder that is shown, and cannot be opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
    /// Its path, to be read by a person: it can have lost letters.
    pub path: String,
    /// Why.
    pub why: Odd,
}

/// What the folder there holds, without what the settings hide. The paths
/// start from it, with `/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct List {
    version: u32,
    /// Its files, sorted.
    pub files: Vec<String>,
    /// Those of them that are links.
    pub links: Vec<String>,
    /// What cannot be opened here.
    pub odd: Vec<Shown>,
    /// The folders the account may not read.
    pub closed: Vec<String>,
    /// It has a Git repository, that is not read.
    pub git: bool,
}

/// A file as it was when it came.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    /// Its size there.
    pub size: u64,
    /// When it was last changed there, in seconds.
    pub time: u32,
    /// Its permissions there.
    pub mode: u32,
    /// What it held (SHA-256): it tells whether it was changed here.
    pub sum: String,
}

/// What is kept in [`COPY`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    version: u32,
    /// Where it comes from, as [`Address`] writes it.
    address: String,
    /// When it was last opened, in seconds.
    opened: u64,
    /// The files that came.
    files: BTreeMap<String, Known>,
    /// Those that wait to be sent.
    waits: BTreeMap<String, Wait>,
}

/// What became of a file that was asked for.
#[derive(Debug)]
pub enum Came {
    /// It is here, as it is there.
    Here,
    /// The one here was changed, and is not there yet: it is left alone.
    Changed,
    /// It never stopped being written there.
    Moving,
    /// It is a link that leads out of the folder.
    Leads,
    /// It did not come, and this is why.
    Failed(Fault),
    /// This disk did not take it.
    Refused(io::Error),
}

/// What was brought, up to where it stopped.
#[derive(Debug)]
pub struct Brought {
    /// What became of each file, in the order it was known.
    pub files: Vec<(String, Came)>,
    /// What was written here, to be told.
    pub changes: Changes,
    /// Why the rest did not come.
    pub stopped: Option<Trouble>,
}

/// How this disk compares names.
#[derive(Debug, Clone, Copy)]
struct Disk {
    /// `A.md` is `a.md`.
    one_case: bool,
    /// Its system is Windows.
    windows: bool,
    /// One way of writing a letter and its accent.
    written: fn(&str) -> Cow<'_, str>,
}

impl Disk {
    /// A name as those of one folder are compared.
    fn key(&self, name: &str) -> String {
        let name = (self.written)(name);
        match self.one_case {
            true => name.to_lowercase(),
            false => name.into_owned(),
        }
    }

    /// Whether a name can be that of a file here. What is not text cannot,
    /// anywhere: it could not be shown nor typed.
    fn takes<'a>(&self, name: &'a [u8]) -> Option<&'a str> {
        let name = std::str::from_utf8(name).ok()?;
        let plain = !name.is_empty() && name != "." && name != "..";
        let plain = plain && !name.contains(['/', '\0']);
        // A name some system opens as the folder of Git, or as the copies of
        // the agent, would be refused by the door.
        let ours = inside::is_git_folder(name) || copies::is_folder(name);
        let odd = self.windows && odd_on_windows(name);
        (plain && !ours && !odd).then_some(name)
    }
}

/// A copy on this computer, without opening it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    /// Where it comes from.
    pub address: Address,
    /// The folder of its files.
    pub folder: PathBuf,
    /// When it was last opened, in seconds.
    pub opened: u64,
    /// How many of its files wait to be sent.
    pub waiting: usize,
}

/// The copies in `shelf`, the last opened first. One that cannot be read is
/// left out, and is not touched.
pub fn copies(shelf: &Path) -> Vec<Copy> {
    let dirs = std::fs::read_dir(shelf).into_iter().flatten().flatten();
    let mut all: Vec<Copy> = dirs
        .filter(|dir| {
            let name = dir.file_name();
            !name.to_string_lossy().starts_with(forget::GOING)
        })
        .filter_map(|dir| {
            let read = safe_file::peek(&dir.path().join(COPY), parse::<Kept>);
            let Parsed::Good(kept) = read.ok()?? else {
                return None;
            };
            let address = Address::read(&kept.address).ok()?;
            let folder = dir.path().join("files").join(name_here(address.folder()));
            Some(Copy {
                folder: folder.canonicalize().ok()?,
                opened: kept.opened,
                waiting: kept.waits.len(),
                address,
            })
        })
        .collect();
    all.sort_by(|a, b| {
        b.opened
            .cmp(&a.opened)
            .then_with(|| a.address.cmp(&b.address))
    });
    all
}

/// The copy of a folder of another computer.
#[derive(Debug)]
pub struct Mirror {
    /// Its own folder: what is known, and the files.
    dir: PathBuf,
    /// The files, in a folder of the name of the one there.
    files: PathBuf,
    address: Address,
    id: ProjectId,
    disk: Disk,
}

impl Mirror {
    /// The copy of the folder of `address`, whose path is the one the other
    /// computer gave ([`Wire::real`]), in `shelf` where all of them are. It is
    /// made when it is not there. `written` writes a name as the disk may give
    /// it back.
    pub fn open(
        shelf: &Path,
        address: &Address,
        written: fn(&str) -> Cow<'_, str>,
    ) -> Result<Mirror, Trouble> {
        let folder = address.folder();
        let id = ProjectId::of_remote(address.host(), address.port().unwrap_or(0), folder);
        let dir = shelf.join(id.to_string());
        private_folder(&dir)?;
        let mut mirror = Mirror {
            files: dir.join("files").join(name_here(folder)),
            address: address.clone(),
            id,
            disk: Disk {
                one_case: false,
                windows: cfg!(windows),
                written,
            },
            dir,
        };
        std::fs::create_dir_all(&mirror.files)?;
        mirror.change(|kept| kept.opened = now())?;
        // The file just written has no other name, unless the disk takes
        // both for one.
        mirror.disk.one_case = mirror.dir.join(COPY.to_uppercase()).exists();
        mirror.files = mirror.files.canonicalize()?;
        Ok(mirror)
    }

    /// A copy that is there already. It asks nothing and writes nothing:
    /// [`Mirror::touch`] says that it was opened.
    pub fn again(copy: &Copy, written: fn(&str) -> Cow<'_, str>) -> Option<Mirror> {
        let address = copy.address.clone();
        let dir = copy.folder.parent()?.parent()?.to_path_buf();
        let port = address.port().unwrap_or(0);
        Some(Mirror {
            files: copy.folder.clone(),
            id: ProjectId::of_remote(address.host(), port, address.folder()),
            disk: Disk {
                one_case: dir.join(COPY.to_uppercase()).exists(),
                windows: cfg!(windows),
                written,
            },
            address,
            dir,
        })
    }

    /// It is opened now.
    pub fn touch(&self) -> Result<(), Trouble> {
        self.change(|kept| kept.opened = now())
    }

    /// The folder of the files here: the one VYRON opens.
    pub fn folder(&self) -> &Path {
        &self.files
    }

    /// Where it comes from.
    pub fn address(&self) -> &Address {
        &self.address
    }

    /// Which project it is.
    pub fn id(&self) -> ProjectId {
        self.id
    }

    /// Reads the names there, without those that are hidden, and keeps them
    /// for the next time.
    pub fn list(
        &self,
        wire: &mut Wire,
        exclude: &Exclude,
        stop: &AtomicBool,
    ) -> Result<List, Trouble> {
        let list = look(wire, self.address.folder(), exclude, self.disk, MOST, stop)?;
        self.keep_list(&list)?;
        Ok(list)
    }

    /// Keeps the list for the next time.
    pub fn keep_list(&self, list: &List) -> Result<(), Trouble> {
        let bytes = serde_json::to_vec(list).map_err(io::Error::other)?;
        let path = self.dir.join(LIST);
        let _held = Held::lock(&path, WAIT)?;
        // It can be read again there: no copy of the one before.
        let how = How {
            previous: false,
            ..HOW
        };
        safe_file::write(&path, &bytes, how, |_| true)?;
        Ok(())
    }

    /// The list of the last time; none when it cannot be read.
    pub fn last_list(&self) -> Option<List> {
        let read = safe_file::peek(&self.dir.join(LIST), parse::<List>);
        match read.ok()?? {
            Parsed::Good(list) if list.files.iter().all(|f| self.is_plain(f)) => Some(list),
            _ => None,
        }
    }

    /// The files of this list that are only there.
    pub fn away(&self, list: &List) -> Result<Away, Trouble> {
        let here = self.kept()?.files;
        let files = list.files.iter().filter(|file| {
            // Only what came once can be here: the others are not looked for.
            !here.contains_key(*file) || !self.path(file).exists()
        });
        let files: Vec<PathBuf> = files.map(PathBuf::from).collect();
        let disk = self.disk;
        Ok(Away::new(&self.files, &files, disk.one_case, disk.written))
    }

    /// What is known of the files that came.
    pub fn known(&self) -> Result<BTreeMap<String, Known>, Trouble> {
        Ok(self.kept()?.files)
    }

    /// Brings these files of the list. One that was changed here is never
    /// written over. `done` counts them as they come.
    pub fn bring(
        &self,
        wire: &mut Wire,
        list: &List,
        files: &[String],
        done: &AtomicUsize,
        stop: &AtomicBool,
    ) -> Brought {
        let mut door = Door::of_project(&self.files, By::Git, None);
        let mut came = Vec::with_capacity(files.len());
        let mut stopped = None;
        for some in files.chunks(TOGETHER) {
            if let Err(trouble) = self.bring_some(wire, list, some, &mut door, &mut came, stop) {
                stopped = Some(trouble);
                break;
            }
            done.fetch_add(some.len(), Ordering::Relaxed);
        }
        Brought {
            files: came,
            changes: door.close(),
            stopped,
        }
    }

    fn bring_some(
        &self,
        wire: &mut Wire,
        list: &List,
        files: &[String],
        door: &mut Door,
        came: &mut Vec<(String, Came)>,
        stop: &AtomicBool,
    ) -> Result<(), Trouble> {
        let mut wanted = Vec::with_capacity(files.len());
        for file in files {
            match self.place_there(wire, list, file, stop) {
                Ok(Some(path)) => wanted.push((file, path)),
                Ok(None) => came.push((file.clone(), Came::Leads)),
                Err(fault) if fault.stops() => return Err(fault.into()),
                Err(fault) => came.push((file.clone(), Came::Failed(fault))),
            }
        }
        let known = self.kept()?.files;
        let mut news = Vec::new();
        let mut read = Ok(());
        for turn in 0..=AGAIN {
            let paths: Vec<Vec<u8>> = wanted.iter().map(|(_, path)| path.clone()).collect();
            let mut moving = HashSet::new();
            // Each is written as it comes: the large ones are not held all at
            // once.
            read = wire.read_all(&paths, LARGEST, stop, |at, text| {
                let file = wanted[at].0;
                let became = match text {
                    Ok(text) if text.steady => {
                        match self.keep(door, file, &text, known.get(file)) {
                            Ok(Some(new)) => {
                                news.push((file.clone(), new));
                                Came::Here
                            }
                            Ok(None) => Came::Changed,
                            Err(error) => Came::Refused(error),
                        }
                    }
                    Ok(_) if turn < AGAIN => {
                        moving.insert(at);
                        return;
                    }
                    Ok(_) => Came::Moving,
                    Err(fault) => Came::Failed(fault),
                };
                came.push((file.clone(), became));
            });
            let mut at = 0;
            wanted.retain(|_| {
                at += 1;
                moving.contains(&(at - 1))
            });
            if read.is_err() || wanted.is_empty() {
                break;
            }
        }
        // After the files, and what came before a cut too. In this order: cut
        // between the two, a file differs from what is known of it, and is
        // taken for one that was changed here. In the other, an old text would
        // pass for the new one, and be sent over it.
        if news.iter().any(|(file, new)| known.get(file) != Some(new)) {
            self.change(|kept| kept.files.extend(news))?;
        }
        Ok(read?)
    }

    /// Reads the file there, and leaves the one here as it is: to compare
    /// them. None when it is a link that leads out of the folder.
    pub fn there(
        &self,
        wire: &mut Wire,
        list: &List,
        file: &str,
        stop: &AtomicBool,
    ) -> Result<Option<Text>, Fault> {
        match self.place_there(wire, list, file, stop)? {
            Some(path) => wire.read(&path, LARGEST, stop).map(Some),
            None => Ok(None),
        }
    }

    /// The path of a file there; none when it is a link that leads out of the
    /// folder.
    fn place_there(
        &self,
        wire: &mut Wire,
        list: &List,
        file: &str,
        stop: &AtomicBool,
    ) -> Result<Option<Vec<u8>>, Fault> {
        if !self.is_plain(file) {
            return Ok(None);
        }
        let folder = self.address.folder();
        let path = path_there(folder, file);
        if list.links.binary_search_by(|l| (**l).cmp(file)).is_err() {
            return Ok(Some(path));
        }
        let real = wire.real(&path, stop)?;
        Ok(self.is_inside(&real).then_some(real))
    }

    /// Writes a file that came, and gives what is then known of it; none when
    /// the one here was changed since `before`, and is left alone.
    fn keep(
        &self,
        door: &mut Door,
        file: &str,
        text: &Text,
        before: Option<&Known>,
    ) -> io::Result<Option<Known>> {
        let place = self.path(file);
        let known = Known {
            size: text.attr.size,
            time: text.attr.time,
            mode: text.attr.mode,
            sum: sum(&text.bytes),
        };
        let here = match std::fs::read(&place) {
            Ok(here) => Some(sum(&here)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        if here.as_ref() == Some(&known.sum) {
            return Ok(Some(known));
        }
        if here.is_some() && here.as_ref() != before.map(|k| &k.sum) {
            return Ok(None);
        }
        door.write(&place, &text.bytes, Some(mode_here(&known)))?;
        Ok(Some(known))
    }

    /// The path of a file as the other computer writes it, from the folder;
    /// none when it is not in the copy.
    pub fn name(&self, file: &Path) -> Option<String> {
        self.name_of(file)
    }

    /// The file here of a path of the list.
    pub fn path(&self, file: &str) -> PathBuf {
        let names = file.split('/');
        names.fold(self.files.clone(), |path, name| path.join(name))
    }

    /// Whether a path is made of names a file can have here: a list that was
    /// kept can have been changed by hand.
    fn is_plain(&self, file: &str) -> bool {
        let mut names = file.split('/');
        file.len() <= LONGEST && names.all(|name| self.disk.takes(name.as_bytes()).is_some())
    }

    fn held(&self) -> io::Result<Held> {
        Held::lock(&self.dir.join(COPY), WAIT)
    }

    /// What is known of the copy. When it is damaged, nothing is known of the
    /// files here: each is then compared with the one there before it is
    /// written over.
    fn kept(&self) -> Result<Kept, Trouble> {
        let address = self.address.to_string();
        let new = || Kept {
            version: VERSION,
            address: address.clone(),
            opened: now(),
            files: BTreeMap::new(),
            waits: BTreeMap::new(),
        };
        match safe_file::read(&self.dir.join(COPY), HOW, parse::<Kept>) {
            Found::Good(kept) | Found::Previous(kept) => {
                let same = Address::read(&kept.address).is_ok_and(|a| self.is_that_of(&a));
                same.then_some(kept).ok_or(Trouble::Other)
            }
            Found::Missing | Found::Damaged(Some(_)) => Ok(new()),
            Found::Damaged(None) => {
                Err(io::Error::other("a damaged file could not be moved").into())
            }
            Found::Newer => Err(Trouble::Newer),
            Found::Unreadable(e) => Err(e.into()),
        }
    }

    /// Whether an address leads to the folder of this copy, whoever the
    /// person is there.
    fn is_that_of(&self, address: &Address) -> bool {
        let of = |a: &Address| (a.host().to_owned(), a.port(), a.folder().to_owned());
        of(address) == of(&self.address)
    }

    fn change(&self, change: impl FnOnce(&mut Kept)) -> Result<(), Trouble> {
        let _held = self.held()?;
        let mut kept = self.kept()?;
        change(&mut kept);
        self.write(&kept)
    }

    fn write(&self, kept: &Kept) -> Result<(), Trouble> {
        let bytes = serde_json::to_vec(kept).map_err(io::Error::other)?;
        let good = |old: &[u8]| matches!(parse::<Kept>(old), Parsed::Good(_));
        safe_file::write(&self.dir.join(COPY), &bytes, HOW, good)?;
        Ok(())
    }
}

/// Reads one of the files kept beside the copy.
fn parse<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Parsed<T> {
    match serde_json::from_slice(bytes) {
        Ok(value) if safe_file::is_newer(&value, VERSION) => Parsed::Newer,
        Ok(value) => serde_json::from_value(value).map_or(Parsed::Bad, Parsed::Good),
        Err(_) => Parsed::Bad,
    }
}

/// The names under `root`, one row of folders after the other.
fn look(
    wire: &mut Wire,
    root: &str,
    exclude: &Exclude,
    disk: Disk,
    most: usize,
    stop: &AtomicBool,
) -> Result<List, Trouble> {
    let mut list = List {
        version: VERSION,
        files: Vec::new(),
        links: Vec::new(),
        odd: Vec::new(),
        closed: Vec::new(),
        git: false,
    };
    let mut left = most;
    let mut row = vec![String::new()];
    while !row.is_empty() {
        let paths: Vec<Vec<u8>> = row.iter().map(|folder| path_there(root, folder)).collect();
        let found = wire.list(&paths, left, stop).map_err(|fault| match fault {
            Fault::TooMuch => Trouble::TooMany,
            fault => Trouble::There(fault),
        })?;
        let mut next = Vec::new();
        for (folder, entries) in row.iter().zip(found) {
            match entries {
                Ok(entries) => {
                    left = left.saturating_sub(entries.len());
                    sort_out(folder, entries, exclude, disk, &mut list, &mut next);
                }
                Err(fault) if folder.is_empty() => return Err(fault.into()),
                // Deleted since its name was read.
                Err(Fault::Missing) => {}
                Err(_) => list.closed.push(folder.clone()),
            }
        }
        row = next;
    }
    list.files.sort_unstable();
    list.links.sort_unstable();
    Ok(list)
}

/// Puts what a folder holds in the list, and its folders in the next row.
fn sort_out(
    folder: &str,
    mut entries: Vec<wire::Entry>,
    exclude: &Exclude,
    disk: Disk,
    list: &mut List,
    next: &mut Vec<String>,
) {
    // The same one of two twins each time, whatever the order of the server.
    entries.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    let mut taken = HashSet::with_capacity(entries.len());
    for entry in entries {
        let shown = String::from_utf8_lossy(&entry.name);
        if entry.name == b".git" {
            list.git |= folder.is_empty();
            continue;
        }
        if exclude.matches(&shown) || copies::is_folder(&shown) || send::is_piece(&entry.name) {
            continue;
        }
        let path = match folder {
            "" => shown.clone().into_owned(),
            folder => format!("{folder}/{shown}"),
        };
        let why = match disk.takes(&entry.name) {
            None => Some(Odd::Name),
            Some(_) if path.len() > LONGEST => Some(Odd::Deep),
            Some(_) if entry.attr.kind == Kind::Other => Some(Odd::Special),
            Some(name) if !taken.insert(disk.key(name)) => Some(Odd::Twin),
            Some(_) => None,
        };
        match (why, entry.attr.kind) {
            (Some(why), _) => {
                // Only to be shown: a path without end is cut.
                let path = path.chars().take(LONGEST).collect();
                list.odd.push(Shown { path, why });
            }
            (None, Kind::Folder) => next.push(path),
            (None, kind) => {
                if kind == Kind::Link {
                    list.links.push(path.clone());
                }
                list.files.push(path);
            }
        }
    }
}

/// What follows `folder` in a path at or under it: nothing, or what begins
/// with `/`.
fn under<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let rest = path.strip_prefix(folder)?;
    (rest.is_empty() || rest.starts_with('/')).then_some(rest)
}

/// A path of the folder `root`, as the other computer is asked for it.
fn path_there(root: &str, file: &str) -> Vec<u8> {
    let root = root.trim_end_matches('/');
    match file {
        "" if !root.is_empty() => root.into(),
        file => format!("{root}/{file}").into_bytes(),
    }
}

/// The name here of the folder there: its own, when every system can write
/// it.
fn name_here(folder: &str) -> &str {
    let name = folder.rsplit('/').find(|n| !n.is_empty());
    let good = |name: &&str| {
        let plain = !odd_on_windows(name) && *name != "." && *name != "..";
        plain && !inside::is_git_folder(name) && !copies::is_folder(name)
    };
    name.filter(good).unwrap_or("project")
}

/// The permissions of the file here: only the person has it, and what can be
/// run there still says so.
fn mode_here(known: &Known) -> u32 {
    0o600 | (known.mode & 0o100)
}

fn sum(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut text = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_secs())
}

/// Makes a folder that only the person can open, and those above it.
fn private_folder(path: &Path) -> io::Result<()> {
    let mut make = std::fs::DirBuilder::new();
    make.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    make.create(path)
}

#[cfg(test)]
mod tests;
