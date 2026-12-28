//! Projects opened by their address, without a repository to clone or to
//! look after.
//!
//! VYRON keeps a light copy, without the history, in a folder of its own.
//! The files are real ones, so the search, the terminal and the language
//! servers work on them. What the person changed goes back as a commit,
//! once they have reviewed it: nothing is sent without
//! [`Review::confirm`](publish::Review::confirm). What others changed is
//! [brought in](take) over a copy of the person's work put aside first. A
//! copy is [taken away](leave) only when nothing that is not published goes
//! with it.
//!
//! The network is that of Git itself, which every host speaks. The folder
//! of Git is beside the opened folder, and Git is run from their parent:
//! the opened folder can stay in the list of [`trust`](crate::trust), and
//! nothing the repository brings is ever run.

pub mod access;
pub mod address;
pub mod copy;
pub mod history;
mod known;
pub mod leave;
pub mod lfs;
pub mod parts;
pub mod publish;
pub mod sign_in;
pub mod take;
pub mod whole;

pub use access::{Access, Remote, Secret, branches, sends_parts};
pub use address::{Address, BadAddress, Kind};
pub use copy::{Changed, Copy, Known, Mode, OnDisk, Special};
pub use history::History;
pub use leave::{Agreed, Apart, Removed, Unpublished, Visit};
pub use lfs::{FileKind, LargeFiles, Pointer};
pub use parts::FolderSize;
pub use publish::{Confirmed, Past, Published, Review, Sent, Target};
pub use sign_in::SignIn;
pub use take::{
    Arrived, Back, Brought, Clash, ClashKind, Halfway, How, Incoming, Kept, Look, Side, Sides,
    Taken, Undo, Wanted,
};
pub use whole::clone_in;

use std::path::PathBuf;

/// What takes time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The host is asked, or gets ready.
    Asking,
    /// The files come.
    Receiving,
    /// The files are written on the disk.
    Writing,
    /// The changes leave.
    Sending,
    /// The changes of others and those of the person are put together.
    Joining,
}

/// Where a long call is. It is told several times a second, even when
/// nothing moved, for the person to be able to stop it at any time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// What it does.
    pub step: Step,
    /// How much of this step is done, out of 100, when Git tells.
    pub percent: Option<u8>,
    /// How many bytes came since the call began, while files come and Git
    /// tells.
    pub received: Option<u64>,
}

impl Progress {
    /// The start of a step, of which nothing is known yet.
    pub fn of(step: Step) -> Progress {
        Progress {
            step,
            percent: None,
            received: None,
        }
    }
}

/// Told where a call is; it answers whether to go on.
pub type OnProgress<'a> = &'a mut dyn FnMut(Progress) -> bool;

/// Why a file cannot be published.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Why {
    /// It is kept by Git LFS, which VYRON does not send.
    Lfs,
    /// A program changes it on its way to Git, and that program is not run.
    Filter,
    /// It is another repository, that this one points to.
    Submodule,
    /// It is a repository of its own, inside the project.
    Repository,
    /// It is in conflict.
    Conflict,
    /// This system cannot write its name, or has another file of that name.
    Name,
    /// The host has a version of it that was never on this computer: see
    /// [`parts`].
    Unseen,
}

/// What went wrong. The texts inside are what Git or the system said: they
/// never hold a token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// Git is not installed, or cannot be run.
    NoGit(String),
    /// Git is older than 2.31: its version.
    OldGit(String),
    /// The host cannot be reached.
    Network(String),
    /// The certificate of the host is not accepted.
    Certificate(String),
    /// The host does not know the person, or refused the token. Many hosts
    /// say the same of a project that does not exist.
    SignIn,
    /// The person has no right to do that there.
    Forbidden,
    /// There is no such project, or the person cannot see it.
    NotFound,
    /// The project has another address now.
    Elsewhere,
    /// SSH does not know this host yet: the person must accept it once.
    HostKey,
    /// The host does not show the key SSH knows it by: it may be another one
    /// in its place.
    HostChanged,
    /// The host refused the SSH key of the person, or found none.
    SshKey,
    /// The token is not for this host.
    OtherHost,
    /// A token does not work with an SSH address.
    NoToken,
    /// The project has no commit yet.
    Empty,
    /// The host answered with a page, and not with a project: often one to
    /// sign in, of the host or of the network in between.
    Page,
    /// The host has too much to do, or received too many requests: it asks to
    /// come back later.
    Busy,
    /// The project has no such branch.
    NoBranch(String),
    /// Git would not take this name for a branch.
    BadBranch(String),
    /// The copy already has a branch of this name.
    BranchTaken(String),
    /// The host sends a project whole, or not at all.
    NoFilter,
    /// The host does not send the content of one file alone.
    NoPieces,
    /// The host does not have this version of a file any more.
    NotThere,
    /// This content is online, and not on this computer. It is not empty.
    Away,
    /// The person stopped it.
    Cancelled,
    /// The disk said no.
    Disk(String),
    /// Another program uses the files of the copy.
    Used(String),
    /// Git cannot hold a file of this name on Windows.
    BadName(PathBuf),
    /// This project is already open there, on this branch: resume it.
    Already(PathBuf),
    /// Another window uses this copy.
    InUse,
    /// The copy is not there any more, or not whole.
    Gone,
    /// A newer VYRON made this copy.
    Newer,
    /// It is not known yet whether the last changes were sent: settle first.
    Pending,
    /// The copy is on another branch than its own (empty when on none).
    Switched(String),
    /// A merge or the like is not finished.
    Unfinished,
    /// This file cannot be published.
    Blocked(PathBuf, Why),
    /// Nothing to publish.
    Nothing,
    /// The message is empty.
    NoMessage,
    /// Git does not know the name and the address of the person.
    NoIdentity,
    /// The copy changed since the review: review again.
    Changed,
    /// The connection was lost, and nothing was sent.
    Lost,
    /// There is work that is nowhere else.
    Unpublished,
    /// This folder of the copy cannot be read, so nobody knows what it holds.
    Unread(PathBuf),
    /// The Trash of the system did not take the copy: its words. It is where
    /// it was, whole.
    Untrashed(String),
    /// The Trash of the system copied the copy, then could not delete all of
    /// it here: its words, and where the rest is. What is missing there may
    /// be in the Trash alone. Without words, VYRON was stopped meanwhile.
    HalfTrashed(String, PathBuf),
    /// The copy is there, whole: it was being taken away, and could not get
    /// its place back. The next sweep puts it back.
    LeftAside(PathBuf),
    /// Something VYRON does not replace stands where this file of the online
    /// version must go. Nothing was changed.
    InTheWay(PathBuf),
    /// What others changed is half brought in.
    Halfway(Halfway),
    /// The work of the person could not be copied aside. Nothing was changed.
    Unkept(String),
    /// What came is not the content of this large file. It was deleted.
    Wrong,
    /// The disk has no room for a large file of this size.
    NoRoom(u64),
    /// A program must transform this large file: VYRON does not run it.
    NeedsProgram,
    /// The file is not, or not any more, the text that stands for a large one.
    /// It was not replaced.
    ChangedMeanwhile(PathBuf),
    /// The person changed this large file, and it has to change: it is not
    /// copied aside, so nothing was done.
    Both(PathBuf),
    /// The host does not have the content of this large file.
    LargeGone,
    /// The project has used up what its host gives it for large files.
    Quota,
    /// The project says that its large files are on another server, this one.
    /// It was not asked.
    OtherServer(String),
    /// What this host answered about a large file does not go in HTTPS, or
    /// leads to a place that does not.
    NotSecure(String),
    /// What this host answered cannot be read.
    Unreadable(String),
    /// This host answered with this number, that says nothing more.
    Status(String, u16),
    /// The host refused, with its own words.
    Refused(String),
    /// What Git said otherwise.
    Git(String),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Fault::NoGit(e) => return write!(f, "git cannot be run: {e}"),
            Fault::OldGit(v) => return write!(f, "git {v} is too old: 2.31 is needed"),
            Fault::Network(e) => return write!(f, "the host cannot be reached: {e}"),
            Fault::Certificate(e) => return write!(f, "the certificate is not accepted: {e}"),
            Fault::NoBranch(b) => return write!(f, "there is no branch {b}"),
            Fault::BadBranch(b) => return write!(f, "{b} cannot be the name of a branch"),
            Fault::BranchTaken(b) => return write!(f, "the branch {b} is already here"),
            Fault::Disk(e) => return write!(f, "the disk said no: {e}"),
            Fault::Used(e) => return write!(f, "another program uses the copy: {e}"),
            Fault::BadName(p) => return write!(f, "git cannot hold {} here", p.display()),
            Fault::Switched(b) => return write!(f, "the copy is on another branch: {b}"),
            Fault::Blocked(p, _) => return write!(f, "{} cannot be published", p.display()),
            Fault::InTheWay(p) => return write!(f, "something is where {} has to go", p.display()),
            Fault::Unread(p) => return write!(f, "{} cannot be read", p.display()),
            Fault::Untrashed(e) => return write!(f, "the trash did not take the copy: {e}"),
            Fault::HalfTrashed(e, p) => {
                return write!(f, "the trash took a part of {}: {e}", p.display());
            }
            Fault::LeftAside(p) => return write!(f, "the copy was left in {}", p.display()),
            Fault::Unkept(e) => return write!(f, "the work could not be copied aside: {e}"),
            Fault::NoRoom(size) => return write!(f, "the disk has no room for {size} bytes"),
            Fault::ChangedMeanwhile(p) => {
                return write!(f, "{} changed: it was not replaced", p.display());
            }
            Fault::Both(p) => return write!(f, "{} changed here and online", p.display()),
            Fault::OtherServer(at) => return write!(f, "the large files are on {at}"),
            Fault::NotSecure(host) => return write!(f, "{host} does not answer in https"),
            Fault::Unreadable(host) => return write!(f, "the answer of {host} cannot be read"),
            Fault::Status(host, n) => return write!(f, "{host} answers with an error ({n})"),
            Fault::Refused(e) => return write!(f, "the host refused: {e}"),
            Fault::Git(e) => return f.write_str(e.trim()),
            Fault::SignIn => "the host asks who you are",
            Fault::Forbidden => "the host does not allow it",
            Fault::NotFound => "there is no such project",
            Fault::Elsewhere => "the project has another address now",
            Fault::HostKey => "this host is not known yet",
            Fault::HostChanged => "this host is not the one known by this name",
            Fault::SshKey => "the host refused the SSH key",
            Fault::OtherHost => "the token is for another host",
            Fault::NoToken => "a token does not work with SSH",
            Fault::Empty => "the project has no commit yet",
            Fault::Page => "the host answered with a page, not with a project",
            Fault::Busy => "the host is busy, or received too many requests",
            Fault::NoFilter => "the host cannot send a project in parts",
            Fault::NoPieces => "the host does not send a file alone",
            Fault::NotThere => "the host does not have this version of the file any more",
            Fault::Away => "this content is online only: it was not downloaded",
            Fault::Cancelled => "stopped",
            Fault::Already(_) => "the project is already open",
            Fault::InUse => "another window uses this copy",
            Fault::Gone => "the copy is not there any more",
            Fault::Newer => "a newer VYRON made this copy",
            Fault::Pending => "the last publication is not settled",
            Fault::Unfinished => "a merge is not finished",
            Fault::Nothing => "nothing to publish",
            Fault::Wrong => "what came is not the content of this large file",
            Fault::NeedsProgram => "a program must transform this large file",
            Fault::LargeGone => "the host does not have this large file",
            Fault::Quota => "the project has used up its large files on the host",
            Fault::NoMessage => "the message is empty",
            Fault::NoIdentity => "git does not know your name and address",
            Fault::Changed => "the copy changed since the review",
            Fault::Lost => "the connection was lost, nothing was sent",
            Fault::Unpublished => "there is unpublished work",
            Fault::Halfway(Halfway::Unfinished) => "the changes are half brought in",
            Fault::Halfway(Halfway::Moved) => "the branch moved while the changes were brought in",
        };
        f.write_str(text)
    }
}

impl std::error::Error for Fault {}

impl From<crate::GitError> for Fault {
    fn from(e: crate::GitError) -> Fault {
        match e {
            crate::GitError::Missing(e) => Fault::NoGit(e),
            crate::GitError::Failed(e) => Fault::Git(e.trim().to_owned()),
        }
    }
}

impl From<std::io::Error> for Fault {
    fn from(e: std::io::Error) -> Fault {
        Fault::Disk(e.to_string())
    }
}
