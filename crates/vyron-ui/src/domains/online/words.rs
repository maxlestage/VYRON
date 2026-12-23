//! What the online projects say to the person: a sentence for each thing
//! that can go wrong, and what to do then.

use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_git::online::{Address, BadAddress, Fault, Kind, Progress, Step, Why};

/// What stopped the work: the engine, or the keychain before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// The engine said so.
    Fault(Fault),
    /// The keychain is locked.
    Locked,
    /// The token is not in the keychain any more.
    Forgotten,
    /// What was typed is not a whole token.
    BadToken,
    /// Files could not be saved: their names.
    Unsaved(String),
    /// The project has work that would be lost.
    Work,
    /// Other projects in it hold files, that may be nowhere else: their
    /// folders.
    Inside(String),
    /// Documents of the project have changes.
    Open,
    /// A terminal is in its folder.
    Terminal,
    /// The task ended without an answer.
    Lost,
}

impl From<Fault> for Trouble {
    fn from(fault: Fault) -> Trouble {
        Trouble::Fault(fault)
    }
}

impl Trouble {
    /// Whether another way to sign in may help.
    pub fn is_sign_in(&self) -> bool {
        matches!(
            self,
            Trouble::Fault(Fault::SignIn | Fault::Forbidden | Fault::NotFound | Fault::NoToken)
                | Trouble::Locked
                | Trouble::Forgotten
                | Trouble::BadToken
        )
    }

    /// The sentence that says it.
    pub fn text(&self, t: &'static Strings) -> String {
        match self {
            Trouble::Fault(fault) => fault_text(fault, t),
            Trouble::Locked => t.ol_f_locked.to_owned(),
            Trouble::Forgotten => t.ol_f_forgotten.to_owned(),
            Trouble::BadToken => t.ol_f_bad_token.to_owned(),
            Trouble::Unsaved(names) => fill(t.ol_unsaved, &[names]),
            Trouble::Work => t.ol_again_work.to_owned(),
            Trouble::Inside(folders) => fill(t.ol_again_inside, &[folders]),
            Trouble::Open => t.ol_again_unsaved.to_owned(),
            Trouble::Terminal => t.ol_again_terminal.to_owned(),
            Trouble::Lost => t.ol_f_unexpected.to_owned(),
        }
    }
}

/// The sentence of a fault.
pub fn fault_text(fault: &Fault, t: &'static Strings) -> String {
    let text = match fault {
        Fault::NoGit(_) => t.ol_f_no_git,
        Fault::OldGit(version) => return fill(t.ol_f_old_git, &[version]),
        Fault::Network(_) => t.ol_f_network,
        Fault::Certificate(_) => t.ol_f_certificate,
        Fault::SignIn => t.ol_f_sign_in,
        Fault::Forbidden => t.ol_f_forbidden,
        Fault::NotFound => t.ol_f_not_found,
        Fault::Elsewhere => t.ol_f_elsewhere,
        Fault::HostKey => t.ol_f_host_key,
        Fault::HostChanged => t.ol_f_host_changed,
        Fault::SshKey => t.ol_f_ssh_key,
        Fault::OtherHost => t.ol_f_other_host,
        Fault::NoToken => t.ol_f_no_token,
        Fault::Empty => t.ol_f_empty,
        Fault::NoBranch(name) => return fill(t.ol_f_no_branch, &[name]),
        Fault::BadBranch(name) => return fill(t.ol_f_bad_branch, &[name]),
        Fault::BranchTaken(name) => return fill(t.ol_f_branch_taken, &[name]),
        Fault::Cancelled => t.ol_f_cancelled,
        Fault::Disk(why) => return fill(t.ol_f_disk, &[&t.plain(why)]),
        Fault::Used(_) => t.ol_f_used,
        Fault::BadName(path) => return fill(t.ol_f_bad_name, &[&shown(path)]),
        Fault::Already(_) => t.ol_already_help,
        Fault::InUse => t.ol_f_in_use,
        Fault::Gone => t.ol_f_gone,
        Fault::Newer => t.ol_f_newer,
        Fault::Pending => t.ol_f_pending,
        // The branch it is on is of no help: the caller put the right one.
        Fault::Switched(name) => return fill(t.ol_f_switched, &[name]),
        Fault::Unfinished => t.ol_f_unfinished,
        Fault::Blocked(path, why) => {
            return fill(t.ol_f_blocked, &[&shown(path), &why_text(*why, t)]);
        }
        Fault::Nothing => t.ol_nothing,
        Fault::NoMessage => t.ol_f_no_message,
        Fault::NoIdentity => t.ol_identity,
        Fault::Changed => t.ol_f_changed,
        Fault::Lost => t.ol_f_lost,
        Fault::Unpublished => t.ol_again_work,
        Fault::Refused(words) => return fill(t.ol_f_refused, &[&words.trim()]),
        Fault::Git(words) => return fill(t.ol_f_git, &[&t.plain(words.trim())]),
    };
    text.to_owned()
}

/// Where the commits made by hand during a publication are.
pub fn kept_text(kept: &[String], t: &'static Strings) -> Option<String> {
    let names = kept.join(", ");
    let merge = kept.join(" ");
    (!kept.is_empty()).then(|| fill(t.ol_kept, &[&names, &merge]))
}

/// Why a text is not an address; nothing for an empty field.
pub fn bad_address(bad: BadAddress, t: &'static Strings) -> Option<&'static str> {
    Some(match bad {
        BadAddress::Empty => return None,
        BadAddress::Unreadable => t.ol_bad_unreadable,
        BadAddress::NotSecure => t.ol_bad_not_secure,
        BadAddress::Folder => t.ol_bad_folder,
        BadAddress::NoProject => t.ol_bad_no_project,
    })
}

/// Why a file cannot be published.
pub fn why_text(why: Why, t: &'static Strings) -> &'static str {
    match why {
        Why::Lfs => t.ol_why_lfs,
        Why::Filter => t.ol_why_filter,
        Why::Submodule => t.ol_why_submodule,
        Why::Repository => t.ol_why_repository,
        Why::Conflict => t.ol_why_conflict,
        Why::Name => t.ol_why_name,
    }
}

/// The name of the software of a host.
pub fn kind_name(kind: Kind, t: &'static Strings) -> &'static str {
    match kind {
        Kind::GitHub => "GitHub",
        Kind::GitLab => "GitLab",
        Kind::Gitea => t.ol_gitea,
        Kind::Bitbucket | Kind::BitbucketServer => "Bitbucket",
        Kind::Azure => "Azure DevOps",
        Kind::Other => t.ol_server_other,
    }
}

/// The rights a token needs there, and where it is made.
pub fn rights(kind: Kind, t: &'static Strings) -> &'static str {
    match kind {
        Kind::GitHub => t.ol_rights_github,
        Kind::GitLab => t.ol_rights_gitlab,
        Kind::Gitea => t.ol_rights_gitea,
        _ => t.ol_rights_other,
    }
}

/// What takes time, and how much of it is done.
pub fn progress_text(progress: Option<Progress>, address: &Address, t: &'static Strings) -> String {
    let step = progress.map_or(Step::Asking, |p| p.step);
    let text = match step {
        Step::Asking => fill(t.ol_asking, &[&address.host()]),
        Step::Receiving => t.ol_receiving.to_owned(),
        Step::Writing => t.ol_writing.to_owned(),
        Step::Sending => t.ol_sending.to_owned(),
    };
    match progress.and_then(|p| p.percent) {
        Some(percent) => format!("{text} {percent} %"),
        None => text,
    }
}

/// The first of these paths, to be read in a sentence.
pub fn list(paths: &[PathBuf]) -> String {
    let names: Vec<String> = paths.iter().take(8).map(|p| shown(p)).collect();
    let more = if paths.len() > names.len() {
        " …"
    } else {
        ""
    };
    format!("{}{more}", names.join(", "))
}

/// A path of the project, written the same on every system.
pub fn shown(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
