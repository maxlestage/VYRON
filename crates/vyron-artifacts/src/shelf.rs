//! Where the versions are kept: their contents by their print, and beside
//! them a file for each version, that says what it holds.
//!
//! A content is written before the version that names it, and goes away after:
//! cut at any moment, no version names what is not there.

use crate::version::{Made, Piece, Version};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use vyron_core::safe_file::{self, Held, How, Parsed};
use vyron_platform_core::{ArtifactId, TaskId};

/// How many versions of a step are kept, but for those of the person.
pub const MOST: usize = 10;
/// The size all of them take before the oldest go away.
const MOST_BYTES: u64 = 5 * 1024 * 1024 * 1024;
/// The most files of a version: more is a folder named by
/// mistake, as the one of all the intermediate files of a build.
pub const MOST_FILES: usize = 1_000;
/// How many bytes a version takes at most.
pub const MOST_ONE: u64 = 2 * 1024 * 1024 * 1024;

/// How long another window may take to keep its own.
const WAIT: Duration = Duration::from_secs(60);

/// What the workflows of a project made, kept in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shelf(PathBuf);

/// When files were made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Making {
    /// Just now.
    Now(Made),
    /// That time: nothing had to be done again since. One more time is not
    /// counted.
    Since(Made),
}

impl Making {
    fn what(&self) -> &Made {
        match self {
            Making::Now(made) | Making::Since(made) => made,
        }
    }
}

/// What was kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// The version these files are.
    pub version: Version,
    /// Whether it was not there: else, the same files were made again.
    pub is_new: bool,
}

/// Why something is not done. Nothing was changed, nor given.
#[derive(Debug)]
pub enum Trouble {
    /// It was told to stop.
    Stopped,
    /// This file of the project cannot be read, or not on every system.
    Unread(PathBuf),
    /// This file of the project changed while it was copied.
    Moved(PathBuf),
    /// Too many files, or too large: how many are kept at most, and how many
    /// bytes.
    TooMuch(usize, u64),
    /// What is kept of this file is not what was made any more.
    Altered(String),
    /// What was kept of this file is gone.
    Gone(String),
    /// No such version is kept.
    NotThere,
    /// The person keeps it.
    Held,
    /// The disk refused.
    Disk(io::Error),
}

impl From<io::Error> for Trouble {
    fn from(e: io::Error) -> Trouble {
        Trouble::Disk(e)
    }
}

/// Whether a file of the project is that of a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    /// The same.
    Same,
    /// Something else has its name.
    Other,
    /// Nothing has its name.
    Gone,
}

/// What a cleaning took away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cleaned {
    /// How many versions.
    pub versions: usize,
    /// How many bytes of the disk.
    pub bytes: u64,
}

/// What is written there.
#[derive(Default)]
struct There {
    /// The last made first.
    versions: Vec<Version>,
    /// The files that are not what they were.
    damaged: Vec<PathBuf>,
    /// Whether some are of a newer VYRON, or could not be read now.
    unknown: bool,
}

impl Shelf {
    /// What is kept in this folder, that need not be there.
    pub fn new(folder: PathBuf) -> Shelf {
        Shelf(folder)
    }

    /// Keeps these files of the project at `root`, given from there, at least
    /// one: a step just made them, or left them `since` then because nothing it
    /// reads changed. The oldest versions leave their place.
    pub fn keep(
        &self,
        root: &Path,
        files: &[PathBuf],
        made: Making,
        stop: &AtomicBool,
    ) -> Result<Kept, Trouble> {
        if files.is_empty() {
            return Err(Trouble::NotThere);
        }
        if files.len() > MOST_FILES {
            return Err(Trouble::TooMuch(MOST_FILES, MOST_ONE));
        }
        let _held = self.lock()?;
        let mut pieces = Vec::new();
        let mut all = 0;
        for file in files {
            let piece = self.takes(root, file, &mut all, stop)?;
            pieces.push(piece);
        }
        let version = Version::new(pieces, made.what().clone());
        let kept = match self.read(version.id) {
            // Damaged: these are its files, sound again.
            None | Some(Parsed::Bad) => Kept {
                version,
                is_new: true,
            },
            // Not to be written over; what is new to it is not kept there.
            Some(Parsed::Newer) => {
                return Ok(Kept {
                    version,
                    is_new: false,
                });
            }
            Some(Parsed::Good(mut version)) => {
                let Making::Now(made) = made else {
                    return Ok(Kept {
                        version,
                        is_new: false,
                    });
                };
                if !version.again(made) {
                    return Ok(Kept {
                        version,
                        is_new: false,
                    });
                }
                Kept {
                    version,
                    is_new: false,
                }
            }
        };
        self.write(&kept.version)?;
        // Kept is kept, whatever becomes of the old ones.
        let _ = self.clean_held(MOST);
        Ok(kept)
    }

    /// A folder beside them, for files of a moment: whoever uses it empties it
    /// before and after, and holds [`Shelf::holds_aside`] meanwhile.
    pub fn aside(&self) -> PathBuf {
        self.0.join("aside")
    }

    /// Takes the folder of [`Shelf::aside`] for itself; an error of the kind
    /// `WouldBlock` when another window has it.
    pub fn holds_aside(&self) -> io::Result<Held> {
        Held::lock(&self.aside(), Duration::ZERO)
    }

    /// The versions kept, the last made first; and how many files that say
    /// one are damaged.
    pub fn all(&self) -> (Vec<Version>, usize) {
        let there = self.there();
        (there.versions, there.damaged.len())
    }

    /// How many bytes these versions take together: what they share counts
    /// once.
    pub fn size(versions: &[Version]) -> u64 {
        weight(versions.iter())
    }

    /// Looks at all that is kept of a version again. One file that changed,
    /// or that is gone, and it is refused.
    pub fn check(&self, version: &Version, stop: &AtomicBool) -> Result<(), Trouble> {
        for piece in &version.files {
            self.copies(piece, &mut io::sink(), stop)?;
        }
        Ok(())
    }

    /// Whether the files of the project at `root` are those of this version,
    /// each in its order there.
    pub fn stands(
        version: &Version,
        root: &Path,
        stop: &AtomicBool,
    ) -> Result<Vec<Stands>, Trouble> {
        let stands = |piece: &Piece| {
            let Ok(mut file) = File::open(root.join(&piece.path)) else {
                return Ok(Stands::Gone);
            };
            match pass(&mut file, &mut io::sink(), u64::MAX, stop) {
                Ok((print, _)) if print == piece.print => Ok(Stands::Same),
                Err(Cut::Stopped) => Err(Trouble::Stopped),
                _ => Ok(Stands::Other),
            }
        };
        version.files.iter().map(stands).collect()
    }

    /// Gives a version back: at `to`, its file when it has one, else a new
    /// folder that holds them all. Each is checked as it is copied; one that
    /// changed, and nothing is given.
    pub fn give(&self, version: &Version, to: &Path, stop: &AtomicBool) -> Result<(), Trouble> {
        let one = version.files.len() == 1;
        if !one && to.symlink_metadata().is_ok() {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
        }
        // Complete, or not there.
        let aside = safe_file::beside(to, &format!("{}.new", TaskId::random()?));
        let given = if one {
            self.gives(&version.files[0], &aside, stop)
        } else {
            version.files.iter().try_for_each(|piece| {
                let file = aside.join(&piece.path);
                std::fs::create_dir_all(file.parent().unwrap_or(&aside))?;
                self.gives(piece, &file, stop)
            })
        };
        let given = given.and_then(|()| Ok(safe_file::rename(&aside, to)?));
        if given.is_err() {
            let _ = match one {
                true => std::fs::remove_file(&aside),
                false => std::fs::remove_dir_all(&aside),
            };
        }
        given
    }

    /// What is kept of a file, to be read, and checked by who reads it.
    pub fn opens(&self, piece: &Piece) -> io::Result<File> {
        File::open(self.content(piece))
    }

    /// Takes a version that was made elsewhere: `fetch` writes the content of
    /// one of its files, that is refused unless it is what it says. Nothing is
    /// kept before they are all there. The person keeps it: they asked for it.
    pub fn receive(
        &self,
        version: Version,
        fetch: &mut dyn FnMut(&Piece, &mut dyn Write) -> io::Result<()>,
        stop: &AtomicBool,
    ) -> Result<Kept, Trouble> {
        let coming = self.0.join("coming");
        std::fs::create_dir_all(&coming)?;
        old_ones(&coming);
        let aside = coming.join(TaskId::random()?.to_string());
        std::fs::create_dir(&aside)?;
        let done = self.receives(version, &aside, fetch, stop);
        let _ = std::fs::remove_dir_all(&aside);
        done
    }

    fn receives(
        &self,
        mut version: Version,
        aside: &Path,
        fetch: &mut dyn FnMut(&Piece, &mut dyn Write) -> io::Result<()>,
        stop: &AtomicBool,
    ) -> Result<Kept, Trouble> {
        let mut came: Vec<&Piece> = Vec::new();
        for piece in &version.files {
            if came.iter().any(|other| other.print == piece.print) {
                continue;
            }
            match self.copies(piece, &mut io::sink(), stop) {
                Ok(()) => continue,
                Err(Trouble::Stopped) => return Err(Trouble::Stopped),
                Err(_) => {}
            }
            let file = aside.join(&piece.print);
            let mut to = safe_file::create(&file, true)?;
            fetch(piece, &mut to)?;
            to.sync_all()?;
            drop(to);
            match pass(&mut File::open(&file)?, &mut io::sink(), piece.size, stop) {
                Ok((print, size)) if print == piece.print && size == piece.size => {}
                Ok(_) | Err(Cut::TooMuch) => return Err(Trouble::Altered(piece.path.clone())),
                Err(Cut::Stopped) => return Err(Trouble::Stopped),
                Err(Cut::Read(e) | Cut::Write(e)) => return Err(e.into()),
            }
            came.push(piece);
        }
        // Not before: the other windows do not wait for a network.
        let _held = self.lock()?;
        std::fs::create_dir_all(self.contents())?;
        for piece in came {
            safe_file::rename(&aside.join(&piece.print), &self.content(piece))?;
        }
        // One that was there may have gone meanwhile.
        self.check(&version, stop)?;
        let is_new = match self.read(version.id) {
            None | Some(Parsed::Bad) => true,
            Some(Parsed::Newer) => {
                return Ok(Kept {
                    version,
                    is_new: false,
                });
            }
            Some(Parsed::Good(mut there)) => {
                for made in std::mem::take(&mut version.made) {
                    if !there.made.iter().any(|one| one.at == made.at) {
                        there.again(made);
                    }
                }
                version = there;
                false
            }
        };
        version.held = true;
        self.write(&version)?;
        Ok(Kept { version, is_new })
    }

    /// The person keeps this version, whatever comes after, or not any more.
    pub fn hold(&self, id: ArtifactId, yes: bool) -> Result<(), Trouble> {
        let _held = self.lock()?;
        let Some(Parsed::Good(mut version)) = self.read(id) else {
            return Err(Trouble::NotThere);
        };
        version.held = yes;
        self.write(&version)
    }

    /// Forgets a version, that the person does not keep.
    pub fn forget(&self, id: ArtifactId) -> Result<Cleaned, Trouble> {
        let _held = self.lock()?;
        match self.read(id) {
            Some(Parsed::Good(version)) if version.held => return Err(Trouble::Held),
            Some(Parsed::Good(_)) => {}
            _ => return Err(Trouble::NotThere),
        }
        std::fs::remove_file(self.file(id))?;
        Ok(Cleaned {
            versions: 1,
            bytes: self.sweep(),
        })
    }

    /// Takes the oldest versions of each step away, and leaves `most`. One
    /// that the person keeps never goes, nor does the last one of a step, nor
    /// one that is damaged: it may be one they keep.
    pub fn clean(&self, most: usize) -> Result<Cleaned, Trouble> {
        let _held = self.lock()?;
        self.clean_held(most)
    }

    /// Takes the versions that cannot be read away, because they are damaged,
    /// and what only they held.
    pub fn drop_damaged(&self) -> Result<Cleaned, Trouble> {
        let _held = self.lock()?;
        let damaged = self.there().damaged;
        for file in &damaged {
            std::fs::remove_file(file)?;
        }
        Ok(Cleaned {
            versions: damaged.len(),
            bytes: self.sweep(),
        })
    }

    fn clean_held(&self, most: usize) -> Result<Cleaned, Trouble> {
        let versions = self.there().versions;
        let leaving = leaving(&versions, most, MOST_BYTES);
        for id in &leaving {
            std::fs::remove_file(self.file(*id))?;
        }
        Ok(Cleaned {
            versions: leaving.len(),
            bytes: self.sweep(),
        })
    }

    /// Takes the contents no version names away; how many bytes. None goes
    /// while a version cannot be read: it may name them.
    fn sweep(&self) -> u64 {
        let there = self.there();
        if there.unknown || !there.damaged.is_empty() {
            return 0;
        }
        let files = there.versions.iter().flat_map(|v| &v.files);
        let named: HashSet<&str> = files.map(|piece| piece.print.as_str()).collect();
        let contents = std::fs::read_dir(self.contents()).into_iter().flatten();
        let mut bytes = 0;
        for content in contents.flatten() {
            if content
                .file_name()
                .to_str()
                .is_some_and(|n| named.contains(n))
            {
                continue;
            }
            let size = content.metadata().map_or(0, |meta| meta.len());
            // Held by another program, it goes the next time.
            if std::fs::remove_file(content.path()).is_ok() {
                bytes += size;
            }
        }
        bytes
    }

    fn there(&self) -> There {
        let mut there = There::default();
        let folder = match std::fs::read_dir(&self.0) {
            Ok(folder) => folder,
            Err(e) => {
                there.unknown = e.kind() != io::ErrorKind::NotFound;
                return there;
            }
        };
        for entry in folder {
            let Ok(entry) = entry else {
                there.unknown = true;
                continue;
            };
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let id = path
                .file_stem()
                .and_then(|name| name.to_str()?.parse().ok());
            match id.map(|id| (std::fs::read(&path), id)) {
                Some((Ok(bytes), id)) => match Version::read(&bytes, id) {
                    Parsed::Good(version) => there.versions.push(version),
                    Parsed::Bad => there.damaged.push(path),
                    Parsed::Newer => there.unknown = true,
                },
                Some((Err(_), _)) => there.unknown = true,
                None => there.damaged.push(path),
            }
        }
        let when = |version: &Version| (version.last().at, version.id);
        there.versions.sort_by_key(|v| std::cmp::Reverse(when(v)));
        there
    }

    /// Takes a file of the project: its content is there once this returns.
    /// `all`: the bytes of the files taken before.
    fn takes(
        &self,
        root: &Path,
        file: &Path,
        all: &mut u64,
        stop: &AtomicBool,
    ) -> Result<Piece, Trouble> {
        let unread = || Trouble::Unread(file.to_path_buf());
        let parts = file.components().map(|part| match part {
            Component::Normal(name) => name.to_str(),
            _ => None,
        });
        let path = parts
            .collect::<Option<Vec<_>>>()
            .ok_or_else(unread)?
            .join("/");
        let from = root.join(file);
        let left = MOST_ONE - *all;
        let look = |to: &mut dyn Write| {
            let mut content = File::open(&from).map_err(|_| unread())?;
            let runs = runs(&content.metadata().map_err(|_| unread())?);
            match pass(&mut content, to, left, stop) {
                Ok((print, size)) => Ok((print, size, runs)),
                Err(Cut::Stopped) => Err(Trouble::Stopped),
                Err(Cut::TooMuch) => Err(Trouble::TooMuch(MOST_FILES, MOST_ONE)),
                Err(Cut::Read(_)) => Err(unread()),
                Err(Cut::Write(e)) => Err(Trouble::Disk(e)),
            }
        };
        // Most of the time it is there, and nothing has to be written.
        let (print, size, runs) = look(&mut io::sink())?;
        *all += size;
        let piece = Piece {
            path,
            print,
            size,
            runs,
        };
        if !piece.is_sound() {
            return Err(unread());
        }
        match self.copies(&piece, &mut io::sink(), stop) {
            Ok(()) => return Ok(piece),
            Err(Trouble::Stopped) => return Err(Trouble::Stopped),
            // It is written, again if it has to be.
            Err(_) => {}
        }
        std::fs::create_dir_all(self.contents())?;
        let aside = self.contents().join(format!("{}.new", TaskId::random()?));
        let mut to = safe_file::create(&aside, true)?;
        let done = look(&mut to).and_then(|again| {
            if (&again.0, again.1) != (&piece.print, piece.size) {
                return Err(Trouble::Moved(file.to_path_buf()));
            }
            to.sync_all()?;
            drop(to);
            Ok(safe_file::rename(&aside, &self.content(&piece))?)
        });
        if done.is_err() {
            let _ = std::fs::remove_file(&aside);
        }
        done.map(|()| piece)
    }

    /// Writes one file of a version at `to`, where nothing is.
    fn gives(&self, piece: &Piece, to: &Path, stop: &AtomicBool) -> Result<(), Trouble> {
        let mut file = File::options().write(true).create_new(true).open(to)?;
        self.copies(piece, &mut file, stop)?;
        #[cfg(unix)]
        if piece.runs {
            use std::os::unix::fs::PermissionsExt;
            let mode = file.metadata()?.permissions().mode();
            // For those who can read it.
            let runs = mode | (mode & 0o444) >> 2;
            file.set_permissions(std::fs::Permissions::from_mode(runs))?;
        }
        Ok(file.sync_all()?)
    }

    /// Copies what is kept of a file, and refuses it unless it is what was
    /// made.
    fn copies(&self, piece: &Piece, to: &mut dyn Write, stop: &AtomicBool) -> Result<(), Trouble> {
        let altered = || Trouble::Altered(piece.path.clone());
        let mut content = match File::open(self.content(piece)) {
            Ok(content) => content,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(Trouble::Gone(piece.path.clone()));
            }
            Err(e) => return Err(e.into()),
        };
        match pass(&mut content, to, piece.size, stop) {
            Ok((print, _)) if print == piece.print => Ok(()),
            Ok(_) | Err(Cut::TooMuch) => Err(altered()),
            Err(Cut::Stopped) => Err(Trouble::Stopped),
            Err(Cut::Read(e) | Cut::Write(e)) => Err(e.into()),
        }
    }

    fn lock(&self) -> io::Result<Held> {
        std::fs::create_dir_all(&self.0)?;
        Held::lock(&self.0.join("kept"), WAIT)
    }

    fn contents(&self) -> PathBuf {
        self.0.join("files")
    }

    /// Named after its print alone, that was checked: 64 digits.
    fn content(&self, piece: &Piece) -> PathBuf {
        self.contents().join(&piece.print)
    }

    fn file(&self, id: ArtifactId) -> PathBuf {
        self.0.join(format!("{id}.json"))
    }

    fn read(&self, id: ArtifactId) -> Option<Parsed<Version>> {
        let bytes = std::fs::read(self.file(id)).ok()?;
        Some(Version::read(&bytes, id))
    }

    fn write(&self, version: &Version) -> Result<(), Trouble> {
        let bytes = version.write().map_err(io::Error::other)?;
        let how = How {
            private: true,
            previous: false,
        };
        Ok(safe_file::write(
            &self.file(version.id),
            &bytes,
            how,
            |_| true,
        )?)
    }
}

/// The versions that leave their place: those a step made before its `most`
/// last ones, then the oldest while all take more than `bytes`. Never one
/// the person keeps, nor the last one of a step.
fn leaving(versions: &[Version], most: usize, bytes: u64) -> Vec<ArtifactId> {
    // For each step, when it last made each version.
    let mut steps: BTreeMap<(&str, &str), Vec<(i64, usize)>> = BTreeMap::new();
    for (at, version) in versions.iter().enumerate() {
        let mut seen: Vec<&Made> = Vec::new();
        for made in version.made.iter().rev() {
            if !seen.iter().any(|other| other.beside(made)) {
                let step = (made.workflow.as_str(), made.step.as_str());
                steps.entry(step).or_default().push((made.at, at));
                seen.push(made);
            }
        }
    }
    let (mut stays, mut last) = (BTreeSet::new(), BTreeSet::new());
    for all in steps.values_mut() {
        all.sort_by(|a, b| b.cmp(a));
        last.extend(all.first().map(|(_, at)| *at));
        stays.extend(all.iter().take(most.max(1)).map(|(_, at)| *at));
    }
    stays.extend((0..versions.len()).filter(|at| versions[*at].held));
    let mut by_age: Vec<usize> = stays.iter().copied().collect();
    by_age.sort_by_key(|at| versions[*at].last().at);
    for old in by_age {
        if weight(stays.iter().map(|at| &versions[*at])) <= bytes {
            break;
        }
        if !versions[old].held && !last.contains(&old) {
            stays.remove(&old);
        }
    }
    let leaves = (0..versions.len()).filter(|at| !stays.contains(at));
    leaves.map(|at| versions[at].id).collect()
}

/// Takes away what a window that was cut left there, a day after.
fn old_ones(coming: &Path) {
    const DAY: Duration = Duration::from_secs(24 * 3600);
    let all = std::fs::read_dir(coming).into_iter().flatten().flatten();
    for one in all {
        let made = one.metadata().and_then(|meta| meta.modified());
        if made.is_ok_and(|made| made.elapsed().is_ok_and(|age| age > DAY)) {
            let _ = std::fs::remove_dir_all(one.path());
        }
    }
}

fn weight<'a>(versions: impl Iterator<Item = &'a Version>) -> u64 {
    let files = versions.flat_map(|version| &version.files);
    let sizes: BTreeMap<&str, u64> = files.map(|f| (f.print.as_str(), f.size)).collect();
    sizes.values().sum()
}

/// Why a copy was cut.
enum Cut {
    Stopped,
    /// It has more than what was let.
    TooMuch,
    Read(io::Error),
    Write(io::Error),
}

/// Copies `from` into `to`, `most` bytes at most: its print and its size.
fn pass(
    from: &mut File,
    to: &mut dyn Write,
    most: u64,
    stop: &AtomicBool,
) -> Result<(String, u64), Cut> {
    let mut sum = Sha256::new();
    let mut size = 0;
    let mut some = vec![0; 128 * 1024];
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(Cut::Stopped);
        }
        let read = match from.read(&mut some) {
            Ok(0) => break,
            Ok(read) => &some[..read],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Cut::Read(e)),
        };
        size += read.len() as u64;
        if size > most {
            return Err(Cut::TooMuch);
        }
        sum.update(read);
        to.write_all(read).map_err(Cut::Write)?;
    }
    let print = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok((print, size))
}

#[cfg(unix)]
fn runs(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn runs(_: &std::fs::Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests;
