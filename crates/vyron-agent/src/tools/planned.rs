//! A change of the agent, from what it asks to what is on the disk: first
//! the checks, then the copy, then the question to the person when there is
//! one, then the change. Until the last step nothing is touched, and nothing
//! is shown as changed.

use super::{Change, HIDDEN, Workspace, absent, clear, counts, loose_find, nearly, show};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use vyron_filesystem::copies::{Copied, Doing, Keeper, LARGEST, NotKept, Stamp};
use vyron_filesystem::inside::{inside, leads_inside};
use vyron_filesystem::text::encode;
use vyron_filesystem::{Door, Encoding, LineEnding, is_protected};
use vyron_security::secrets::DOTS;

/// A change ready to be made. Nothing is touched yet.
#[derive(Debug)]
pub struct Planned {
    full: PathBuf,
    rel: String,
    /// The bytes to write; none to delete the file.
    bytes: Option<Vec<u8>>,
    before: Before,
    mode: Option<u32>,
    /// The file as it was when it was read.
    stamp: Option<Stamp>,
    /// What the model is told once it is done.
    said: String,
    new: bool,
    /// There is nothing to do.
    same: bool,
}

/// What is there before a change.
#[derive(Debug)]
enum Before {
    Nothing,
    Bytes(Vec<u8>),
    /// A link that is deleted, or replaced: where it leads.
    Link(PathBuf),
    /// A file whose bytes are not in memory: too large, or not to be read.
    Lost,
}

impl Before {
    /// What is at `full`; the link itself when `link`, not what it leads to.
    fn of(full: &Path, link: bool) -> io::Result<Before> {
        let own = match std::fs::symlink_metadata(full) {
            Ok(own) => own,
            Err(e) if gone(&e) => return Ok(Before::Nothing),
            Err(e) => return Err(e),
        };
        if own.is_symlink() && (link || !full.exists()) {
            return Ok(Before::Link(std::fs::read_link(full)?));
        }
        let read = match std::fs::metadata(full) {
            Ok(meta) if meta.is_file() && meta.len() <= LARGEST => std::fs::read(full),
            _ => return Ok(Before::Lost),
        };
        // Taken for a file the agent made, undoing would delete it.
        Ok(read.map_or(Before::Lost, Before::Bytes))
    }
}

/// Whether an error says that nothing is there.
pub(super) fn gone(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

/// The permissions of a file, on Unix.
#[cfg_attr(not(unix), allow(unused_variables))]
pub(crate) fn mode_of(full: &Path) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = std::fs::metadata(full).ok()?;
        Some(meta.permissions().mode() & 0o7777)
    }
    #[cfg(not(unix))]
    None
}

/// Whether what `before` says is still there.
pub(crate) fn is_there(full: &Path, before: &Change) -> io::Result<bool> {
    let link = before.link.is_some();
    Ok(match Before::of(full, link)? {
        Before::Nothing => before.made(),
        Before::Bytes(bytes) => before.before.as_ref() == Some(&bytes) || before.lost,
        Before::Link(to) => before.link.as_ref() == Some(&to),
        // There is no telling: the copy, or the person, says yes.
        Before::Lost => before.lost,
    })
}

/// Whether a file of the project at `root` is private, by its name or by the
/// one of what it leads to.
pub(crate) fn kept_as_private(root: &Path, rel: &str) -> bool {
    let behind = || {
        let real = root.join(rel).canonicalize().ok()?;
        let inside = real.strip_prefix(root.canonicalize().ok()?).ok()?;
        Some(crate::is_private(&inside.to_string_lossy()))
    };
    crate::is_private(rel) || behind().unwrap_or(false)
}

/// What the model is told when a file is not touched, for want of a copy or
/// of a yes.
pub(crate) fn not_written(rel: &str, deletes: bool) -> String {
    let what = if deletes { "deleted" } else { "changed" };
    format!(
        "{} was not {what}: the person refused, or no copy of it could be kept. Do not ask again: go on without it, or finish.",
        show(rel)
    )
}

/// What the model is told of a file that somebody protected.
fn read_only(rel: &str) -> String {
    format!(
        "{} is read-only: the person protected it. It was not touched. Do not try another way: go on without it, and say so when you finish.",
        show(rel)
    )
}

impl Planned {
    /// The file, relative to the root of the project.
    pub fn path(&self) -> &str {
        &self.rel
    }

    /// Whether it is deleted.
    pub fn deletes(&self) -> bool {
        self.bytes.is_none()
    }

    /// Whether it is made: nothing is there.
    pub fn is_new(&self) -> bool {
        self.new
    }

    /// Where it leads, when only a link is deleted.
    pub fn link(&self) -> Option<&Path> {
        match &self.before {
            Before::Link(to) => Some(to),
            _ => None,
        }
    }
}

impl Workspace {
    /// A plan for this file: what is there is read after its stamp.
    fn plan(&self, path: &str, link: bool) -> Result<Planned, String> {
        let (full, rel) = self.resolve(path)?;
        if let Some(why) = self.not_here(&full, &rel) {
            return Err(why);
        }
        // Before the person is asked anything. Deleted, it could be made
        // again; a link that is deleted leaves what it leads to.
        let itself = link && full.is_symlink();
        let protected = is_protected(&full) || self.is_kept_as_it_is(&full, &rel);
        if !crate::rule::may_touch(protected && !itself) {
            return Err(read_only(&rel));
        }
        let read = || -> io::Result<_> {
            let stamp = Stamp::of(&full)?;
            Ok((stamp, Before::of(&full, link)?))
        };
        let (stamp, before) = read().map_err(|e| format!("{}: {e}", show(&rel)))?;
        Ok(Planned {
            mode: mode_of(&full).filter(|_| !matches!(before, Before::Link(_))),
            new: !self.exists(&full, &rel),
            full,
            rel,
            bytes: None,
            before,
            stamp,
            said: String::new(),
            same: false,
        })
    }

    /// Plans to write a whole file.
    pub fn plan_write(&self, path: &str, content: &str) -> Result<Planned, String> {
        let plan = self.plan(path, false)?;
        if plan.full.is_dir() {
            return Err(format!("{} is a folder", show(&plan.rel)));
        }
        if let Before::Bytes(bytes) = &plan.before
            && let Some(why) = absent::stands_for(bytes, &plan.rel)
        {
            return Err(why);
        }
        let (encoding, ending) = match self.read_text(&plan.full, &plan.rel) {
            Ok((before, encoding, ending)) => {
                self.keeps_secrets(&before, content)?;
                (encoding, ending)
            }
            Err(_) => (Encoding::Utf8, LineEnding::Lf),
        };
        let text = content.replace("\r\n", "\n");
        let said = format!(
            "{} {} ({} lines).",
            if plan.new { "Created" } else { "Wrote" },
            show(&plan.rel),
            text.lines().count()
        );
        Ok(Planned {
            bytes: Some(encode(&text, encoding, ending)),
            said,
            ..plan
        })
    }

    /// What to do of a text that is not in the file: the first line where it
    /// is not the same as the place it is the most like, when there is one.
    fn told_apart(&self, text: &str, old: &str) -> String {
        let Some((at, given)) = nearly(text, old) else {
            return "read the file again, and copy the text exactly, without the line numbers"
                .into();
        };
        let shown = self.hidden_lines(text, at, 1).pop().unwrap_or_default();
        format!(
            "it is almost at line {}, where the file has\n{shown}\nand old has\n{given}\nCopy that line exactly, or give only the lines to change",
            at + 1
        )
    }

    /// Plans to replace a text that is once in a file (or every time, if
    /// asked).
    pub fn plan_edit(
        &self,
        path: &str,
        old: &str,
        new: &str,
        all: bool,
    ) -> Result<Planned, String> {
        let plan = self.plan(path, false)?;
        let rel = show(&plan.rel);
        let (text, encoding, ending) = self.read_text(&plan.full, &plan.rel)?;
        let old = old.replace("\r\n", "\n");
        let new = new.replace("\r\n", "\n");
        if old.is_empty() {
            return Err("old is empty: give the exact text to replace, or use write_file".into());
        }
        let count = text.matches(&old).count();
        let changed = match count {
            0 => {
                // The same lines, but for the spaces at their ends.
                let Some(range) = loose_find(&text, &old) else {
                    if old.contains(DOTS) {
                        return Err(HIDDEN.into());
                    }
                    let apart = self.told_apart(&text, &old);
                    return Err(format!("old was not found in {rel}: {apart}"));
                };
                let mut t = text.clone();
                t.replace_range(range, &new);
                t
            }
            1 => text.replacen(&old, &new, 1),
            _ if all => text.replace(&old, &new),
            n => {
                return Err(format!(
                    "old is {n} times in {rel}: give more lines around it to make it unique, or \"all\": true"
                ));
            }
        };
        self.keeps_secrets(&text, &changed)?;
        let same = changed == text;
        let said = if same {
            format!("{rel} is unchanged: old and new are the same.")
        } else {
            let (added, removed) = counts(&text, &changed);
            format!("Edited {rel}: +{added} −{removed} lines.")
        };
        Ok(Planned {
            bytes: Some(encode(&changed, encoding, ending)),
            said,
            same,
            ..plan
        })
    }

    /// Plans to delete a file. A link goes, never what it leads to.
    pub fn plan_delete(&self, path: &str) -> Result<Planned, String> {
        let plan = self.plan(path, true)?;
        let rel = show(&plan.rel);
        let staged = self.staged.as_ref().and_then(|s| s.get(&plan.rel));
        let there = match staged {
            Some(proposed) => proposed.is_some(),
            None => !matches!(plan.before, Before::Nothing),
        };
        if std::fs::symlink_metadata(&plan.full).is_ok_and(|m| m.is_dir()) {
            return Err(format!("{rel} is a folder: only files are deleted"));
        }
        if !there {
            return Err(format!("{rel} does not exist"));
        }
        let said = format!("Deleted {rel}.");
        Ok(Planned { said, ..plan })
    }

    /// Copies on the disk what the change is about to replace. Nothing in
    /// review, nor in a copy: the project does not change.
    pub fn keep(&self, planned: &Planned) -> Result<Option<Copied>, NotKept> {
        if self.is_reviewed() || planned.same {
            return Ok(None);
        }
        let doing = if planned.deletes() {
            Doing::Delete
        } else {
            Doing::Change
        };
        let private = kept_as_private(&self.root, &planned.rel);
        self.copies
            .before(&planned.full, &planned.rel, doing, private)
            .map(Some)
    }

    /// Makes the change: what the model is told. `copied` is what
    /// [`Workspace::keep`] gave, or none when the person accepted the loss.
    /// A file that changed since it was read is left alone.
    pub fn apply(&mut self, planned: Planned, copied: Option<Copied>) -> Result<String, String> {
        let copies = self.copies.clone();
        let give_up = |copied: Option<Copied>| {
            if let Some(copied) = copied {
                copies.give_up(copied);
            }
        };
        if planned.same {
            give_up(copied);
            return Ok(planned.said);
        }
        let Planned {
            full, rel, bytes, ..
        } = planned;
        let original = {
            let (before, link, lost) = match planned.before {
                Before::Nothing => (None, None, false),
                Before::Bytes(bytes) => (Some(bytes), None, false),
                Before::Link(to) => (None, Some(to), false),
                Before::Lost => (None, None, true),
            };
            Change {
                path: rel.clone(),
                before,
                mode: planned.mode,
                link,
                lost,
                proposed: None,
            }
        };
        // The person may have taken an hour to answer.
        let still = self.reviewing()
            || (Stamp::of(&full).ok().as_ref() == Some(&planned.stamp)
                && copied.as_ref().is_none_or(|c| c.stamp == planned.stamp)
                && is_there(&full, &original).unwrap_or(false));
        if !still {
            give_up(copied);
            return Err(format!(
                "{} changed on the disk meanwhile: read it again before you change it.",
                show(&rel)
            ));
        }
        if let Err(e) = self.put(&full, &rel, bytes.clone()) {
            give_up(copied);
            return Err(e);
        }
        self.seen.changed(self.kind(&rel).test);
        let order = self.originals.len();
        self.originals
            .entry(rel.clone())
            .or_insert((order, original));
        if !self.is_reviewed() {
            self.copies.did(copied, &rel, bytes.as_deref());
        }
        self.reindex(&rel);
        Ok(planned.said)
    }

    /// Makes a change that nobody is asked about: refused when what it
    /// replaces could not be copied.
    fn change(&mut self, planned: Planned) -> Result<String, String> {
        let copied = self
            .keep(&planned)
            .map_err(|_| not_written(&planned.rel, planned.deletes()))?;
        self.apply(planned, copied)
    }

    /// Writes a whole file. Whether it is new.
    pub fn write(&mut self, path: &str, content: &str) -> Result<(String, bool), String> {
        let planned = self.plan_write(path, content)?;
        let new = planned.new;
        Ok((self.change(planned)?, new))
    }

    /// Replaces a text that is once in a file (or every time, if asked).
    pub fn edit(&mut self, path: &str, old: &str, new: &str, all: bool) -> Result<String, String> {
        let planned = self.plan_edit(path, old, new, all)?;
        self.change(planned)
    }

    /// Deletes a file.
    pub fn delete(&mut self, path: &str) -> Result<String, String> {
        let planned = self.plan_delete(path)?;
        self.change(planned)
    }
}

/// Why a change was not undone: nothing was touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotReverted {
    /// What was there is not in memory.
    Lost,
    /// Something else is there now, and no copy of it could be kept.
    NotKept(NotKept),
    /// The disk said no: why.
    Disk(String),
}

impl std::fmt::Display for NotReverted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotReverted::Lost => f.write_str("no copy of it is left"),
            NotReverted::NotKept(why) => write!(f, "what it holds now has no copy: {why}"),
            NotReverted::Disk(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for NotReverted {}

impl From<io::Error> for NotReverted {
    fn from(e: io::Error) -> NotReverted {
        NotReverted::Disk(e.to_string())
    }
}

/// Puts a file back as it was before the agent, from memory: its bytes, its
/// link, or no file if the agent made it. It is written by the `door` of the
/// project.
///
/// What the agent left there goes; anything else (the work of the person, of
/// a command) is copied first. When it cannot be, nothing is touched, unless
/// the person is `sure`.
pub fn revert(
    door: &mut Door,
    root: &Path,
    change: &Change,
    keeper: &Keeper,
    sure: bool,
) -> Result<(), NotReverted> {
    if change.lost {
        return Err(NotReverted::Lost);
    }
    let rel = change.path.as_str();
    let path = root.join(rel);
    // A folder of its path may have become a link since.
    if let Some(folder) = Path::new(rel).parent() {
        inside(root, folder).map_err(|why| NotReverted::Disk(why.to_string()))?;
    }
    if !change.made() {
        clear(&path)?;
    }
    let there = Stamp::of(&path)?;
    let copied = if there.is_none() || keeper.ours(&path, rel) || is_there(&path, change)? {
        None
    } else {
        if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
            return Err(NotReverted::Disk("it is a folder now".into()));
        }
        let private = kept_as_private(root, rel);
        // A link is put in the place of what is there, and what the agent
        // made is deleted: a link that is there is kept as one.
        let doing = if change.before.is_none() {
            Doing::Delete
        } else {
            Doing::PutBack
        };
        match keeper.before(&path, rel, doing, private) {
            Ok(copied) => Some(copied),
            Err(_) if sure => None,
            Err(why) => return Err(NotReverted::NotKept(why)),
        }
    };
    let copied = copied.map(|c| c.for_putting_back());
    // Written by somebody at this very moment: it is not to be lost.
    let same = copied.as_ref().map_or(&there, |c: &Copied| &c.stamp);
    if Stamp::of(&path)? != *same {
        if let Some(copied) = copied {
            keeper.give_up(copied);
        }
        return Err(NotReverted::NotKept(NotKept::Changing));
    }
    let mut put = || match (&change.before, &change.link) {
        (Some(bytes), _) => match std::fs::read_link(&path) {
            // It became a link that leads out of the project: what it leads
            // to is not written.
            Ok(to) if !leads_inside(root, &path) => {
                door.replace_link(&path, &to, bytes, change.mode)
            }
            _ => door.write(&path, bytes, change.mode),
        },
        (None, Some(to)) => door.link(to, &path),
        (None, None) => match door.remove(&path) {
            Err(e) if !gone(&e) => Err(e),
            _ => Ok(()),
        },
    };
    if let Err(e) = put() {
        if let Some(copied) = copied {
            keeper.give_up(copied);
        }
        return Err(e.into());
    }
    keeper.did(copied, rel, change.before.as_deref());
    Ok(())
}
