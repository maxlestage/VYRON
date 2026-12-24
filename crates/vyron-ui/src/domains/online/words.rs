//! What the online projects say to the person: a sentence for each thing
//! that can go wrong, and what to do then.

use super::parts::Doing;
use std::path::{Path, PathBuf};
use std::time::Duration;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_forge as forge;
use vyron_forge::lfs::Now;
use vyron_git::online::{
    Address, Agreed, Apart, BadAddress, Fault, Halfway, Kind, Progress, Step, Why,
};

/// What the tokens VYRON asks for are to do: the same one lists the
/// projects, opens them and publishes.
pub const PURPOSE: forge::Purpose = forge::Purpose::Publish;

/// What stopped the work: the engine, or the keychain before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// The engine said so.
    Fault(Fault),
    /// The keychain is locked.
    Locked,
    /// The token is not in the keychain any more.
    Forgotten,
    /// There is no keychain, though a token was put in it another day.
    NoKeychain,
    /// What was typed is not a whole token.
    BadToken,
    /// Files could not be saved: their names.
    Unsaved(String),
    /// The project has work that would be lost.
    Work,
    /// Other projects in it hold files, that may be nowhere else: their
    /// folders.
    Inside(String),
    /// Files that Git was told not to look at were changed: their names.
    Hidden(String),
    /// Tags lead to commits that are not known to be online: their names.
    Tagged(String),
    /// Work goes on with it in other folders (`git worktree`): the folders.
    Elsewhere(String),
    /// Work put aside is nowhere else.
    Aside,
    /// The agent is changing the files.
    Agent,
    /// Documents of the project have changes.
    Open,
    /// A terminal is in its folder.
    Terminal,
    /// Another window uses the project, or a file of it.
    OtherWindow,
    /// VYRON itself is working in the project.
    Busy,
    /// Text not saved of a window that was closed waits for these files:
    /// their names.
    Kept(String),
    /// Such a text cannot be read: nobody knows of which project it is.
    KeptUnread,
    /// What is new online cannot be brought in without the person.
    Decide,
    /// It was brought in, and left files for the person to settle.
    ToSettle,
    /// The host has not the whole history any more.
    Cut,
    /// The server that lists the projects.
    Forge {
        /// What it said, or why it did not.
        fault: forge::Fault,
        /// Its name.
        host: String,
        /// Its software, once known.
        kind: Option<forge::Kind>,
    },
    /// The address of a project of the list is not one Git can be given.
    Address,
    /// The list shows a project, and the token does not read its files: the
    /// rights it takes.
    Git(String),
    /// The same, or it is not there any more: the project, and the rights.
    Gone(String, String),
    /// The account sees the project chosen in the list, and not its files.
    Closed,
    /// Its site keeps the project chosen in the list closed to everyone.
    Disabled,
    /// The host does not let the person download a large file.
    LargeRefused,
    /// What stands for a large file is not in the project online.
    LargeUnknown,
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
            Trouble::Fault(
                Fault::SignIn
                    | Fault::Forbidden
                    | Fault::NotFound
                    | Fault::NoToken
                    // Often the page where one signs in.
                    | Fault::Page
            ) | Trouble::Locked
                | Trouble::Forgotten
                | Trouble::NoKeychain
                | Trouble::BadToken
                | Trouble::Git(_)
                | Trouble::LargeRefused
                | Trouble::Gone(..)
                | Trouble::Forge {
                    fault: forge::Fault::BadToken | forge::Fault::MissingRight { .. },
                    ..
                }
        )
    }

    /// The sentence that says it, whatever the host.
    pub fn text(&self, t: &'static Strings) -> String {
        self.text_at(Kind::Other, t)
    }

    /// The same, with what is particular to a host of this software.
    pub fn text_at(&self, kind: Kind, t: &'static Strings) -> String {
        match self {
            Trouble::Fault(fault) => fault_text(fault, kind, t),
            Trouble::Locked => t.ol_f_locked.to_owned(),
            Trouble::Forgotten => t.ol_f_forgotten.to_owned(),
            Trouble::NoKeychain => t.ac_f_no_keychain.to_owned(),
            Trouble::BadToken => t.ol_f_bad_token.to_owned(),
            Trouble::Unsaved(names) => fill(t.ol_unsaved, &[names]),
            Trouble::Work => t.ol_again_work.to_owned(),
            Trouble::Inside(folders) => fill(t.ol_again_inside, &[folders]),
            Trouble::Hidden(files) => fill(t.oh_hidden, &[files]),
            Trouble::Tagged(tags) => fill(t.oh_tagged, &[tags]),
            Trouble::Elsewhere(folders) => fill(t.oh_elsewhere, &[folders]),
            Trouble::Aside => t.ol_again_aside.to_owned(),
            Trouble::Agent => t.ol_take_agent.to_owned(),
            Trouble::Open => t.ol_again_unsaved.to_owned(),
            Trouble::Terminal => t.ol_again_terminal.to_owned(),
            Trouble::OtherWindow => t.oh_other_window.to_owned(),
            Trouble::Busy => t.oh_busy.to_owned(),
            Trouble::Kept(files) => fill(t.oh_kept, &[files]),
            Trouble::KeptUnread => t.oh_kept_unread.to_owned(),
            Trouble::Decide => t.oh_update_open.to_owned(),
            Trouble::ToSettle => t.oh_to_settle.to_owned(),
            Trouble::Cut => t.oh_cut.to_owned(),
            Trouble::Forge { fault, host, kind } => forge_text(fault, host, *kind, t),
            Trouble::Address => t.ac_f_address.to_owned(),
            Trouble::Git(needs) => fill(t.ac_f_git, &[needs]),
            Trouble::Gone(project, needs) => fill(t.ac_f_gone, &[project, needs]),
            Trouble::Closed => t.ac_f_closed.to_owned(),
            Trouble::Disabled => t.ac_f_disabled.to_owned(),
            Trouble::LargeRefused => t.ob_forbidden.to_owned(),
            Trouble::LargeUnknown => t.ob_unknown.to_owned(),
            Trouble::Lost => t.ol_f_unexpected.to_owned(),
        }
    }
}

/// The sentence of a fault of the server that lists the projects. Every case
/// is written: a new one stops the build here.
pub fn forge_text(
    fault: &forge::Fault,
    host: &str,
    kind: Option<forge::Kind>,
    t: &'static Strings,
) -> String {
    use forge::{Fault as F, Why as W};
    match fault {
        F::BadAddress => t.ac_site_bad.to_owned(),
        F::NoOrganization => t.ac_azure_org.to_owned(),
        F::NotSecure => t.ol_bad_not_secure.to_owned(),
        // It refuses in the same way a token of another organization, or one
        // that lacks the right.
        F::BadToken => match kind {
            Some(kind @ forge::Kind::Azure) => fill(t.ac_f_token_azure, &[&host, &needs(kind)]),
            Some(kind @ forge::Kind::BitbucketServer) => {
                fill(t.ac_f_token_server, &[&host, &needs(kind)])
            }
            _ => fill(t.ac_f_token, &[&host]),
        },
        F::MissingRight { needs: Some(right) } => fill(t.ac_f_right, &[right]),
        F::MissingRight { needs: None } => t.ac_f_right_unsaid.to_owned(),
        F::KeptOut => match kind {
            Some(forge::Kind::BitbucketServer) => fill(t.ac_f_kept_out_server, &[&host]),
            _ => fill(t.ac_f_kept_out, &[&host]),
        },
        F::TooMany { wait } => fill(t.ac_f_too_many, &[&host, &wait_text(*wait)]),
        F::NotFound => match kind {
            Some(forge::Kind::Azure) => fill(t.ac_f_no_org, &[&host]),
            _ => fill(t.ac_f_not_found, &[&host]),
        },
        F::Moved { to: Some(to) } => fill(t.ac_f_moved, &[to]),
        F::Moved { to: None } => t.ac_f_moved_unsaid.to_owned(),
        F::Unreachable(W::Name) => fill(t.ac_f_name, &[&host]),
        F::Unreachable(W::Refused) => fill(t.ac_f_refused, &[&host]),
        F::Unreachable(W::Slow) => fill(t.ac_f_slow, &[&host]),
        F::Unreachable(W::Certificate) => t.ol_f_certificate.to_owned(),
        F::Unreachable(W::NotSecure) => fill(t.ac_f_not_https, &[&host]),
        F::Unreachable(W::Proxy) => t.ac_f_proxy.to_owned(),
        F::Unreachable(W::Other) => t.ol_f_network.to_owned(),
        F::NotThisServer => {
            let software = kind.map_or("Git", forge::Kind::name);
            fill(t.ac_f_kind, &[&host, &software])
        }
        F::Unreadable => fill(t.ac_f_unreadable, &[&host]),
        F::Status(401 | 403) => fill(t.ac_f_wall, &[&host]),
        F::Status(status) => fill(t.ac_f_status, &[&host, status]),
    }
}

/// How long to wait, rounded up: `45 s`, `3 min`, `2 h`.
pub fn wait_text(wait: Duration) -> String {
    let seconds = wait.as_millis().div_ceil(1000).max(1);
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min", seconds.div_ceil(60)),
        _ => format!("{} h", seconds.div_ceil(3600)),
    }
}

/// The software of a server, as Git is told it.
pub fn git_kind(kind: forge::Kind) -> Kind {
    match kind {
        forge::Kind::GitHub => Kind::GitHub,
        forge::Kind::GitLab => Kind::GitLab,
        forge::Kind::Gitea => Kind::Gitea,
        forge::Kind::Bitbucket => Kind::Bitbucket,
        forge::Kind::Azure => Kind::Azure,
        forge::Kind::BitbucketServer => Kind::BitbucketServer,
    }
}

/// The software of a host, when VYRON can list its projects.
pub fn forge_kind(kind: Kind) -> Option<forge::Kind> {
    match kind {
        Kind::GitHub => Some(forge::Kind::GitHub),
        Kind::GitLab => Some(forge::Kind::GitLab),
        Kind::Gitea => Some(forge::Kind::Gitea),
        Kind::Bitbucket => Some(forge::Kind::Bitbucket),
        Kind::Azure => Some(forge::Kind::Azure),
        Kind::BitbucketServer => Some(forge::Kind::BitbucketServer),
        Kind::Other => None,
    }
}

/// The rights a token takes there, one after the other.
pub fn needs(kind: forge::Kind) -> String {
    forge::boxes(kind, PURPOSE).join(", ")
}

/// The sentence of a fault, met with a host of this software.
pub fn fault_text(fault: &Fault, kind: Kind, t: &'static Strings) -> String {
    let text = match fault {
        Fault::NoGit(_) => t.ol_f_no_git,
        Fault::OldGit(version) => return fill(t.ol_f_old_git, &[version]),
        Fault::Network(_) => t.ol_f_network,
        Fault::Certificate(_) => t.ol_f_certificate,
        Fault::SignIn => match kind {
            Kind::Bitbucket => t.ol_f_sign_in_bitbucket,
            Kind::Azure => t.ol_f_sign_in_azure,
            _ => t.ol_f_sign_in,
        },
        Fault::Forbidden => t.ol_f_forbidden,
        Fault::NotFound => t.ol_f_not_found,
        Fault::Elsewhere => t.ol_f_elsewhere,
        Fault::HostKey => t.ol_f_host_key,
        Fault::HostChanged => t.ol_f_host_changed,
        Fault::SshKey => match kind {
            Kind::Azure => t.ol_f_ssh_key_azure,
            _ => t.ol_f_ssh_key,
        },
        Fault::OtherHost => t.ol_f_other_host,
        Fault::NoToken => t.ol_f_no_token,
        Fault::Empty => t.ol_f_empty,
        Fault::Page => t.ol_f_page,
        Fault::Busy => t.ol_f_busy,
        Fault::NoBranch(name) => return fill(t.ol_f_no_branch, &[name]),
        Fault::BadBranch(name) => return fill(t.ol_f_bad_branch, &[name]),
        Fault::BranchTaken(name) => return fill(t.ol_f_branch_taken, &[name]),
        Fault::NoFilter => t.oa_no_filter,
        Fault::NoPieces => t.oa_no_pieces,
        Fault::NotThere => t.oa_not_there,
        Fault::Away => t.oa_page,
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
        Fault::InTheWay(path) => return fill(t.ol_f_in_the_way, &[&shown(path)]),
        Fault::Halfway(Halfway::Unfinished) => t.ol_f_halfway,
        Fault::Halfway(Halfway::Moved) => t.ol_f_halfway_moved,
        Fault::Unkept(why) => return fill(t.ol_f_unkept, &[&t.plain(why.trim())]),
        Fault::Wrong => t.ob_wrong,
        Fault::NoRoom(size) => return fill(t.ob_disk, &[&t.size(*size)]),
        Fault::NeedsProgram => t.ob_needs_program,
        Fault::ChangedMeanwhile(path) => {
            return fill(t.ob_changed_meanwhile, &[&shown(path)]);
        }
        Fault::Both(path) => return fill(t.ob_both, &[&shown(path)]),
        Fault::LargeGone => t.ob_gone,
        Fault::Quota => t.ob_quota,
        Fault::OtherServer(server) => return fill(t.ob_other_server, &[server]),
        Fault::NotSecure(host) => return fill(t.ac_f_not_https, &[host]),
        Fault::Unreadable(host) => return fill(t.ac_f_unreadable, &[host]),
        Fault::Status(host, status) => return fill(t.ac_f_status, &[host, status]),
        Fault::Unread(path) => return fill(t.oh_f_unread, &[&shown(path)]),
        Fault::Untrashed(why) => return fill(t.oh_f_untrashed, &[&t.plain(why.trim())]),
        Fault::HalfTrashed(why, rest) if why.is_empty() => {
            return fill(t.oh_f_half_cut, &[&shown(rest)]);
        }
        Fault::HalfTrashed(why, rest) => {
            return fill(t.oh_f_half_trashed, &[&t.plain(why.trim()), &shown(rest)]);
        }
        Fault::LeftAside(_) => t.oh_f_aside,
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
        Why::Unseen => t.oa_why_unseen,
    }
}

/// The name of the software of a host.
pub fn kind_name(kind: Kind, t: &'static Strings) -> &'static str {
    match kind {
        Kind::GitHub => "GitHub",
        Kind::GitLab => "GitLab",
        Kind::Gitea => t.ol_gitea,
        Kind::Bitbucket => "Bitbucket",
        Kind::BitbucketServer => "Bitbucket Data Center",
        Kind::Azure => "Azure DevOps",
        Kind::Other => t.ol_server_other,
    }
}

/// The rights a token needs there, and where it is made. They are those that
/// list the projects too: the same token serves for both.
pub fn rights(kind: Kind, t: &'static Strings) -> String {
    let Some(kind) = forge_kind(kind) else {
        return t.ol_rights_other.to_owned();
    };
    let text = match kind {
        forge::Kind::GitHub => t.ac_rights_github,
        forge::Kind::GitLab => t.ac_rights_gitlab,
        forge::Kind::Gitea => t.ac_rights_gitea,
        forge::Kind::Bitbucket => t.ac_rights_bitbucket,
        forge::Kind::Azure => t.ac_rights_azure,
        forge::Kind::BitbucketServer => t.ac_rights_bitbucket_server,
    };
    fill(text, &[&needs(kind)])
}

/// What takes time, and how much of it is done.
pub fn progress_text(progress: Option<Progress>, address: &Address, t: &'static Strings) -> String {
    let step = progress.map_or(Step::Asking, |p| p.step);
    let text = match step {
        Step::Asking => fill(t.ol_asking, &[&address.host()]),
        Step::Receiving => t.ol_receiving.to_owned(),
        Step::Writing => t.ol_writing.to_owned(),
        Step::Joining => t.ol_joining.to_owned(),
        Step::Sending => t.ol_sending.to_owned(),
    };
    let part = progress.and_then(|p| p.percent);
    let part = part.map(|percent| format!("{percent} %"));
    // What came tells more than how many files did: one can be very large.
    if let Some(bytes) = progress.and_then(|p| p.received) {
        let text = fill(t.oa_downloading, &[&t.size(bytes)]);
        return match part {
            Some(part) => format!("{text} · {part}"),
            None => text,
        };
    }
    match part {
        Some(part) => format!("{text} {part}"),
        None => text,
    }
}

/// The same for what comes from the page of a file, or from the explorer.
pub(crate) fn doing_text(doing: Option<Doing>, address: &Address, t: &'static Strings) -> String {
    match doing {
        Some(Doing::Parts(progress)) => progress_text(Some(progress), address, t),
        Some(Doing::Large(Now::Receiving { received, size })) => {
            fill(t.ob_progress, &[&t.size(received), &t.size(size)])
        }
        Some(Doing::Large(Now::Asking)) | None => progress_text(None, address, t),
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

/// All that goes to the Trash with a copy. Nothing is left out: the person
/// agrees to what they can read.
pub fn agreed_names(agreed: &Agreed, t: &'static Strings) -> Vec<String> {
    let apart = agreed.apart.iter().map(|one| match one {
        Apart::Tag(name) => fill(t.oh_a_tag, &[name]),
        Apart::Notes(name) => fill(t.oh_a_notes, &[name]),
        Apart::Staged(path) => fill(t.oh_a_staged, &[&shown(path)]),
        Apart::Beside(path) => format!("../{}", shown(path)),
    });
    let ignored = agreed.ignored.iter().map(|path| shown(path));
    ignored.chain(apart).collect()
}

/// The same, in a sentence.
pub fn agreed_list(agreed: &Agreed, t: &'static Strings) -> String {
    agreed_names(agreed, t).join(", ")
}

/// A path of the project, written the same on every system.
pub fn shown(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_core::Locale;

    #[test]
    fn every_fault_has_a_sentence() {
        use forge::{Fault as F, Why as W};
        let mut faults = vec![
            F::BadAddress,
            F::NoOrganization,
            F::NotSecure,
            F::BadToken,
            F::MissingRight { needs: None },
            F::MissingRight {
                needs: Some("read_api"),
            },
            F::KeptOut,
            F::TooMany {
                wait: Duration::from_secs(90),
            },
            F::NotFound,
            F::Moved { to: None },
            F::Moved {
                to: Some("https://git.example.org".to_owned()),
            },
            F::NotThisServer,
            F::Unreadable,
            F::Status(403),
            F::Status(502),
        ];
        let whys = [
            W::Name,
            W::Refused,
            W::Slow,
            W::Certificate,
            W::NotSecure,
            W::Proxy,
            W::Other,
        ];
        faults.extend(whys.map(F::Unreachable));
        for locale in Locale::ALL {
            let t = locale.strings();
            let mut said = Vec::new();
            for fault in &faults {
                let trouble = Trouble::Forge {
                    fault: fault.clone(),
                    host: "git.example.com".to_owned(),
                    kind: Some(forge::Kind::GitLab),
                };
                let text = trouble.text(t);
                assert!(
                    !text.is_empty() && !text.contains("{}"),
                    "{fault:?}: {text}"
                );
                assert!(!said.contains(&text), "{fault:?}: {text}");
                said.push(text);
            }
            for trouble in [
                Trouble::Address,
                Trouble::Git("read_api".into()),
                Trouble::Gone("nora/app".into(), "read_api".into()),
                Trouble::NoKeychain,
                Trouble::Closed,
                Trouble::ToSettle,
                Fault::HalfTrashed(String::new(), "/online/app".into()).into(),
                Fault::HalfTrashed("full".into(), "/online/app".into()).into(),
                Trouble::Disabled,
            ] {
                let text = trouble.text(t);
                assert!(!text.is_empty() && !text.contains("{}"), "{text}");
            }
        }
    }

    #[test]
    fn what_azure_refuses_without_saying_why_is_told_in_full() {
        let says =
            |fault: forge::Fault, kind, t| forge_text(&fault, "dev.azure.com/nora", Some(kind), t);
        for locale in Locale::ALL {
            let t = locale.strings();
            let token = |kind| says(forge::Fault::BadToken, kind, t);
            assert!(token(forge::Kind::Azure).contains("Code: Read & write"));
            assert!(!token(forge::Kind::Azure).contains("{}"));
            assert_eq!(
                token(forge::Kind::GitHub),
                fill(t.ac_f_token, &[&"dev.azure.com/nora"])
            );
            let none = says(forge::Fault::NotFound, forge::Kind::Azure, t);
            assert_eq!(none, fill(t.ac_f_no_org, &[&"dev.azure.com/nora"]));
            // The way to sign in it names is the one the window shows.
            assert!(t.ac_step_azure.contains(t.ol_own), "{}", t.ac_step_azure);
        }
    }

    #[test]
    fn what_is_only_online_is_told_apart() {
        for locale in Locale::ALL {
            let t = locale.strings();
            let mut said = vec![why_text(Why::Unseen, t).to_owned()];
            assert_ne!(said[0], why_text(Why::Name, t));
            said.extend([Trouble::LargeRefused, Trouble::LargeUnknown].map(|no| no.text(t)));
            for fault in [
                Fault::NoFilter,
                Fault::NoPieces,
                Fault::NotThere,
                Fault::Away,
                Fault::Wrong,
                Fault::NoRoom(3 << 20),
                Fault::NeedsProgram,
                Fault::ChangedMeanwhile("a.bin".into()),
                Fault::Both("a.bin".into()),
                Fault::LargeGone,
                Fault::Quota,
                Fault::OtherServer("files.example.com".into()),
                Fault::NotSecure("git.example.com".into()),
                Fault::Unreadable("git.example.com".into()),
                Fault::Status("git.example.com".into(), 500),
            ] {
                let text = Trouble::Fault(fault).text(t);
                assert!(!text.is_empty() && !text.contains("{}"), "{text}");
                assert!(!said.contains(&text), "{text}");
                said.push(text);
            }
        }
    }

    #[test]
    fn what_a_server_of_bitbucket_refuses_is_told_in_full() {
        let host = "git.example.com/bitbucket";
        let server = Some(forge::Kind::BitbucketServer);
        for locale in Locale::ALL {
            let t = locale.strings();
            let says = |fault: forge::Fault| forge_text(&fault, host, server, t);
            // It refuses in the same way a token that lacks the right.
            let token = says(forge::Fault::BadToken);
            assert!(token.contains("Project read, Repository write"), "{token}");
            // It has no workspace, and no other token would help.
            let out = says(forge::Fault::KeptOut);
            assert_eq!(out, fill(t.ac_f_kept_out_server, &[&host]));
            for text in [token, out] {
                assert!(text.contains(host) && !text.contains("{}"), "{text}");
            }
            // The notice names the software of the server.
            assert_eq!(t.ac_untried_server.matches("{}").count(), 1);
        }
    }

    #[test]
    fn a_page_in_place_of_a_project_offers_another_way_to_sign_in() {
        let trouble = Trouble::Fault(Fault::Page);
        assert!(trouble.is_sign_in());
        assert!(!Trouble::Fault(Fault::Empty).is_sign_in());
        for locale in Locale::ALL {
            let t = locale.strings();
            assert_eq!(trouble.text(t), t.ol_f_page);
            assert_ne!(t.ol_f_page, t.ol_f_empty);
        }
    }

    #[test]
    fn a_refusal_is_told_in_the_words_of_its_host() {
        let says = |fault: Fault, kind, t| Trouble::Fault(fault).text_at(kind, t);
        for locale in Locale::ALL {
            let t = locale.strings();
            let sign_in = |kind| says(Fault::SignIn, kind, t);
            assert_eq!(sign_in(Kind::Bitbucket), t.ol_f_sign_in_bitbucket);
            assert_eq!(sign_in(Kind::Azure), t.ol_f_sign_in_azure);
            let key = |kind| says(Fault::SshKey, kind, t);
            assert_eq!(key(Kind::Azure), t.ol_f_ssh_key_azure);
            for kind in [Kind::GitHub, Kind::BitbucketServer, Kind::Other] {
                assert_eq!(sign_in(kind), t.ol_f_sign_in);
                assert_eq!(key(kind), t.ol_f_ssh_key);
                assert_eq!(says(Fault::Busy, kind, t), t.ol_f_busy);
            }
            // The site itself is named.
            assert!(sign_in(Kind::Bitbucket).contains("Bitbucket"));
            assert!(sign_in(Kind::Azure).contains("Azure DevOps"));
            assert!(key(Kind::Azure).contains("RSA"));
        }
        // To wait is what helps, and not another way to sign in.
        assert!(!Trouble::Fault(Fault::Busy).is_sign_in());
    }

    #[test]
    fn all_that_goes_to_the_trash_is_told() {
        let agreed = Agreed {
            ignored: (0..20).map(|n| format!("out/{n}.log").into()).collect(),
            apart: vec![
                Apart::Tag("v1.2".into()),
                Apart::Notes("refs/notes/commits".into()),
                Apart::Staged("src/old.rs".into()),
                Apart::Beside("todo.txt".into()),
            ],
        };
        for locale in Locale::ALL {
            let told = agreed_list(&agreed, locale.strings());
            for name in ["out/0.log", "out/19.log", "src/old.rs", "../todo.txt"] {
                assert!(told.contains(name), "{told}");
            }
            assert_eq!(told.split(", ").filter(|n| n.contains(" (")).count(), 3);
            assert!(!told.contains("{}"), "{told}");
        }
    }

    #[test]
    fn why_a_copy_stays_is_told_in_plain_words() {
        for locale in Locale::ALL {
            let t = locale.strings();
            let mut said = Vec::new();
            for (trouble, name) in [
                (Trouble::Hidden("a.txt".into()), "a.txt"),
                (Trouble::Elsewhere("/work/hot".into()), "/work/hot"),
                (Fault::Unread("app/locked".into()).into(), "app/locked"),
                (Fault::Untrashed("no room".into()).into(), "no room"),
                (Fault::LeftAside("app.leaving".into()).into(), "VYRON"),
                (Trouble::Tagged("v1.0".into()), "v1.0"),
                (
                    Fault::HalfTrashed("denied".into(), "/data/app-1".into()).into(),
                    "/data/app-1",
                ),
            ] {
                let text = trouble.text(t);
                assert!(text.contains(name) && !text.contains("{}"), "{text}");
                assert!(!said.contains(&text), "{text}");
                said.push(text);
            }
        }
    }

    #[test]
    fn a_wait_is_told_in_few_figures_and_never_too_short() {
        for (millis, said) in [
            (0, "1 s"),
            (44_100, "45 s"),
            (59_900, "1 min"),
            (90_000, "2 min"),
            (3_600_000, "1 h"),
            (3_601_000, "2 h"),
        ] {
            assert_eq!(wait_text(Duration::from_millis(millis)), said);
        }
    }

    /// The window, the first screen and the guide name every host VYRON lists.
    #[test]
    fn every_host_is_named_before_an_address_is_asked() {
        for locale in Locale::ALL {
            let t = locale.strings();
            for text in [t.ol_intro, t.ol_welcome, t.ol_guide, t.ac_guide] {
                for host in [
                    "GitHub",
                    "GitLab",
                    "Gitea",
                    "Forgejo",
                    "Bitbucket",
                    "Azure DevOps",
                ] {
                    assert!(text.contains(host), "{host}: {text}");
                }
            }
        }
    }

    #[test]
    fn the_rights_told_are_those_the_list_takes() {
        for locale in Locale::ALL {
            for kind in forge::Kind::ALL {
                let text = rights(git_kind(kind), locale.strings());
                for right in forge::boxes(kind, PURPOSE) {
                    assert!(text.contains(right), "{text}");
                }
            }
        }
    }
}
