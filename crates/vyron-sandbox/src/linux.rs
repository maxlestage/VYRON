//! The wall of Linux, put up by a program around itself.
//!
//! Three parts, each for what the others leave open:
//! - **Landlock** says which files are read and written, and keeps signals
//!   and the sockets without a file inside. It is the wall itself: without
//!   it, nothing runs.
//! - **A filter of system calls** (seccomp) closes what Landlock does not
//!   know: the network, the sockets that are files, the keys the kernel
//!   keeps, the ways around the filter.
//! - **A network, a shared memory, a view of the disk of its own**
//!   (namespaces), where the system allows them, so that a server started by
//!   a test answers that test, and that the rights and the date of a file
//!   outside, which Landlock does not know, stay as they are. Without them, a
//!   program has no network at all.

use crate::{Asked, Network};
use landlock::{
    ABI, Access, AccessFs, BitFlags, CompatLevel, Compatible, PathBeneath, PathFd, Ruleset,
    RulesetAttr, RulesetCreatedAttr, RulesetStatus, Scope,
};
use nix::mount::{MsFlags, mount};
use nix::sched::{CloneFlags, unshare};
use rustix::net::{AddressFamily, RecvFlags, SendFlags, SocketType, recv, send, socket};
use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
    SeccompRule, apply_filter,
};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};

/// What the wall needs of Landlock: before it (Linux 6.2), a file outside
/// could still be emptied.
const NEEDED: ABI = ABI::V3;

/// The most this program knows how to ask; an older Linux gives less.
const KNOWN: ABI = ABI::V9;

/// The files of `/dev` every program uses.
const DEVICES: &[&str] = &[
    "/dev/full",
    "/dev/null",
    "/dev/random",
    "/dev/urandom",
    "/dev/zero",
];

/// Where programs share memory by name.
const SHARED: &str = "/dev/shm";

/// The most memory they share there.
const SHARED_ROOM: &str = "size=1g";

/// Nothing is put up: the system only says whether it could.
pub(crate) fn possible() -> bool {
    Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessFs::from_all(NEEDED))
        .and_then(Ruleset::create)
        .is_ok()
}

/// Puts up the wall and becomes the program; comes back only to say why not.
pub(crate) fn become_it(asked: &Asked) -> String {
    let ready = put_up(asked).and_then(|()| {
        // The folder it starts in must be one it can read.
        std::env::current_dir().map_err(|e| format!("its folder: {e}"))
    });
    match ready {
        Ok(_) => {
            let failed = std::process::Command::new(&asked.program)
                .args(&asked.args)
                .exec();
            format!("{}: {failed}", asked.program.display())
        }
        Err(why) => why,
    }
}

fn put_up(asked: &Asked) -> Result<(), String> {
    // First: the filter and Landlock forbid it afterwards.
    let apart = apart(asked);
    files(asked, apart.shares).map_err(|e| format!("files: {e}"))?;
    calls(asked.network, &apart).map_err(|e| format!("system calls: {e}"))
}

/// What the program has to itself.
#[derive(Default)]
struct Apart {
    /// Its network, where only what it starts is.
    network: bool,
    /// The memory shared by name, and the queues of messages.
    shares: bool,
}

/// Takes what the system gives, in this order: some give the first part and
/// refuse the next.
fn apart(asked: &Asked) -> Apart {
    let network = asked.network;
    let mut apart = Apart::default();
    let (user, group) = (nix::unistd::getuid(), nix::unistd::getgid());
    let mut parts = CloneFlags::CLONE_NEWUSER | CloneFlags::CLONE_NEWNS | CloneFlags::CLONE_NEWIPC;
    if network == Network::Own {
        parts |= CloneFlags::CLONE_NEWNET;
    }
    if unshare(parts).is_err() {
        return apart;
    }
    // The person keeps their name inside.
    let _ = std::fs::write("/proc/self/setgroups", "deny");
    let _ = std::fs::write("/proc/self/uid_map", format!("{user} {user} 1"));
    let _ = std::fs::write("/proc/self/gid_map", format!("{group} {group} 1"));
    let private = MsFlags::MS_REC | MsFlags::MS_PRIVATE;
    if mount(NO, "/", NO, private, NO).is_err() {
        return apart;
    }
    fixed(&asked.write);
    apart.shares = memory().is_ok();
    apart.network = network == Network::Own && loopback().is_some();
    apart
}

/// What `mount` is not told.
const NO: Option<&str> = None;

/// Makes the whole disk one that is only read, but these folders. Landlock
/// keeps what the files hold; this keeps their rights and their date too.
fn fixed(write: &[PathBuf]) -> Option<()> {
    for path in write {
        mount(Some(path), path, NO, MsFlags::MS_BIND | MsFlags::MS_REC, NO).ok()?;
    }
    let all = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    for line in all.lines() {
        let mut words = line.split(' ').skip(4);
        let (place, options) = (told(words.next()?), words.next()?);
        if write.iter().any(|path| place.starts_with(path)) {
            continue;
        }
        let only = MsFlags::MS_REMOUNT | MsFlags::MS_BIND | MsFlags::MS_RDONLY;
        // One hidden under another cannot be reached: nobody writes there.
        let _ = mount(NO, &place, NO, only | kept(options), NO);
    }
    // By its name again: the program would stay in the one that is read.
    let here = std::env::current_dir().ok()?;
    std::env::set_current_dir(here).ok()
}

/// A path as the kernel lists it: a space is `\040`.
fn told(path: &str) -> PathBuf {
    let mut parts = path.split('\\');
    let mut bytes = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        let code = part.get(..3).and_then(|c| u8::from_str_radix(c, 8).ok());
        match code {
            Some(code) => {
                bytes.push(code);
                bytes.extend(&part.as_bytes()[3..]);
            }
            None => {
                bytes.push(b'\\');
                bytes.extend(part.as_bytes());
            }
        }
    }
    OsString::from_vec(bytes).into()
}

/// What was set on a disk and has to stay: the system refuses to take it off.
fn kept(options: &str) -> MsFlags {
    let mut kept = MsFlags::empty();
    for option in options.split(',') {
        kept |= match option {
            "nosuid" => MsFlags::MS_NOSUID,
            "nodev" => MsFlags::MS_NODEV,
            "noexec" => MsFlags::MS_NOEXEC,
            "noatime" => MsFlags::MS_NOATIME,
            "nodiratime" => MsFlags::MS_NODIRATIME,
            "relatime" => MsFlags::MS_RELATIME,
            _ => MsFlags::empty(),
        };
    }
    if !kept.intersects(MsFlags::MS_NOATIME | MsFlags::MS_RELATIME) {
        kept |= MsFlags::MS_STRICTATIME;
    }
    kept
}

/// A shared memory of its own, seen by nobody else.
fn memory() -> nix::Result<()> {
    mount(
        Some("shm"),
        SHARED,
        Some("tmpfs"),
        MsFlags::MS_NOSUID | MsFlags::MS_NODEV,
        Some(SHARED_ROOM),
    )
}

/// Turns on `lo`, the only card of a new network: the address 127.0.0.1.
fn loopback() -> Option<()> {
    const NEW_LINK: u16 = 16;
    const REQUEST_AND_ANSWER: u16 = 1 | 4;
    const UP: u32 = 1;
    let socket = socket(AddressFamily::NETLINK, SocketType::RAW, None).ok()?;
    let mut ask = Vec::with_capacity(32);
    // The header: its length, what is asked, how, and no number.
    ask.extend(32_u32.to_ne_bytes());
    ask.extend(NEW_LINK.to_ne_bytes());
    ask.extend(REQUEST_AND_ANSWER.to_ne_bytes());
    ask.extend([0; 8]);
    // The card: the first one, its state and what changes in it.
    ask.extend([0; 4]);
    ask.extend(1_i32.to_ne_bytes());
    ask.extend(UP.to_ne_bytes());
    ask.extend(UP.to_ne_bytes());
    send(&socket, &ask, SendFlags::empty()).ok()?;
    let mut answer = [0_u8; 64];
    let (length, _) = recv(&socket, &mut answer[..], RecvFlags::empty()).ok()?;
    let error = answer.get(16..20).filter(|_| length >= 20)?;
    (error == [0; 4]).then_some(())
}

/// Which files are read and written.
fn files(asked: &Asked, shares: bool) -> Result<(), String> {
    let said = |e: landlock::RulesetError| e.to_string();
    let all = AccessFs::from_all(KNOWN);
    let read = AccessFs::from_read(ABI::V8);
    let device = AccessFs::ReadFile | AccessFs::WriteFile | AccessFs::Truncate | AccessFs::IoctlDev;
    let mut rules = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessFs::from_all(NEEDED))
        .map_err(said)?
        .set_compatibility(CompatLevel::BestEffort)
        .handle_access(all)
        .map_err(said)?
        .scope(Scope::from_all(KNOWN))
        .map_err(said)?
        .create()
        .map_err(said)?;
    let mut allow = |path: &Path, access, needed: bool| -> Result<(), String> {
        let place = match PathFd::new(path) {
            Ok(place) => place,
            // A folder this system does not have.
            Err(_) if !needed => return Ok(()),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        // What was opened, not what the name leads to now: a program still
        // going on could have put a link there.
        if needed && opened(&place).as_deref() != Some(path) {
            return Err(format!("{} is reached through a link", path.display()));
        }
        let access = if path.is_dir() {
            access
        } else {
            access & AccessFs::from_file(KNOWN)
        };
        (&mut rules)
            .add_rule(PathBeneath::new(place, access))
            .map(|_| ())
            .map_err(said)
    };
    for path in &asked.write {
        allow(path, all, true)?;
    }
    for path in &asked.read {
        for (path, access) in open_but(path, &asked.hide, read) {
            allow(&path, access, false)?;
        }
    }
    for path in DEVICES {
        allow(Path::new(path), device, false)?;
    }
    if shares {
        allow(Path::new(SHARED), all, false)?;
    }
    let status = rules.restrict_self().map_err(said)?;
    if status.ruleset == RulesetStatus::NotEnforced || !status.no_new_privs {
        return Err("the system did not keep it".to_owned());
    }
    Ok(())
}

/// Where a file that is open is.
fn opened(file: &PathFd) -> Option<PathBuf> {
    let number = file.as_fd().as_raw_fd();
    std::fs::read_link(format!("/proc/self/fd/{number}")).ok()
}

/// What to open to give a folder but these files. Landlock gives a folder
/// with all it holds, and takes nothing back: where one is hidden, the names
/// are given, then each of the others apart.
fn open_but(
    path: &Path,
    hide: &[PathBuf],
    read: BitFlags<AccessFs>,
) -> Vec<(PathBuf, BitFlags<AccessFs>)> {
    if hide.iter().any(|hidden| path.starts_with(hidden)) {
        return Vec::new();
    }
    if !hide.iter().any(|hidden| hidden.starts_with(path)) {
        return vec![(path.to_path_buf(), read)];
    }
    let mut open = vec![(path.to_path_buf(), AccessFs::ReadDir.into())];
    for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
        // Where a link leads is given with its own folder, or is not.
        if entry.file_type().is_ok_and(|kind| !kind.is_symlink()) {
            open.extend(open_but(&entry.path(), hide, read));
        }
    }
    open
}

/// Which calls to the system are refused.
fn calls(network: Network, apart: &Apart) -> Result<(), String> {
    let mut refused: BTreeMap<i64, Vec<SeccompRule>> = [
        // Makes other calls without them being seen here.
        libc::SYS_io_uring_setup,
        libc::SYS_io_uring_enter,
        libc::SYS_io_uring_register,
        // The keys the kernel keeps for the person.
        libc::SYS_add_key,
        libc::SYS_keyctl,
        libc::SYS_request_key,
        // The memory and the files of another program.
        libc::SYS_kcmp,
        libc::SYS_pidfd_getfd,
        libc::SYS_process_vm_readv,
        libc::SYS_process_vm_writev,
        // Another view of the system, where less was looked at.
        libc::SYS_fsconfig,
        libc::SYS_fsmount,
        libc::SYS_fsopen,
        libc::SYS_fspick,
        libc::SYS_mount,
        libc::SYS_mount_setattr,
        libc::SYS_move_mount,
        libc::SYS_open_by_handle_at,
        libc::SYS_open_tree,
        libc::SYS_pivot_root,
        libc::SYS_setns,
        libc::SYS_umount2,
        libc::SYS_unshare,
        // The kernel itself.
        libc::SYS_bpf,
        libc::SYS_perf_event_open,
        libc::SYS_userfaultfd,
    ]
    .into_iter()
    .map(|call| (call, Vec::new()))
    .collect();
    if !apart.shares {
        // The memory and the messages of the other programs of the person.
        for call in [libc::SYS_shmat, libc::SYS_msgget, libc::SYS_semget] {
            refused.insert(call, Vec::new());
        }
    }
    // The sockets of the Internet only, on a network of its own or on one the
    // person allowed. Those that are files lead to the desktop, to the keys
    // of SSH, to containers. A pair of them, inside, is another call.
    let mut sockets = Vec::new();
    if network == Network::Computer || apart.network {
        let not = |family: i32| {
            #[expect(clippy::cast_sign_loss, reason = "a small constant")]
            let family = family as u64;
            SeccompCondition::new(0, SeccompCmpArgLen::Dword, SeccompCmpOp::Ne, family)
        };
        let both = [not(libc::AF_INET), not(libc::AF_INET6)];
        let both = both.into_iter().collect::<Result<_, _>>().map_err(said)?;
        sockets.push(SeccompRule::new(both).map_err(said)?);
    }
    refused.insert(libc::SYS_socket, sockets);
    // The same calls by the numbers of another way to call Linux.
    #[cfg(target_arch = "x86_64")]
    for call in refused.keys().copied().collect::<Vec<_>>() {
        refused.insert(call | 0x4000_0000, Vec::new());
    }
    // A program in its own view of the system, made with `clone`.
    let new_user = u64::from(libc::CLONE_NEWUSER.unsigned_abs());
    let asks = SeccompCondition::new(
        0,
        SeccompCmpArgLen::Qword,
        SeccompCmpOp::MaskedEq(new_user),
        new_user,
    );
    let asks = SeccompRule::new(vec![asks.map_err(said)?]).map_err(said)?;
    refused.insert(libc::SYS_clone, vec![asks]);
    filter(refused, libc::EPERM)?;
    // `clone3` hides what it asks from a filter: told that it does not exist,
    // programs come back to `clone`.
    let hidden = BTreeMap::from([(libc::SYS_clone3, Vec::new())]);
    filter(hidden, libc::ENOSYS)
}

fn said(e: seccompiler::BackendError) -> String {
    e.to_string()
}

/// Refuses these calls with this error, for this program and all it starts.
fn filter(refused: BTreeMap<i64, Vec<SeccompRule>>, error: i32) -> Result<(), String> {
    let filter = SeccompFilter::new(
        refused,
        SeccompAction::Allow,
        SeccompAction::Errno(error.unsigned_abs()),
        std::env::consts::ARCH.try_into().map_err(said)?,
    );
    let program: BpfProgram = filter.map_err(said)?.try_into().map_err(said)?;
    apply_filter(&program).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_is_read_as_the_kernel_lists_it() {
        assert_eq!(told("/home"), Path::new("/home"));
        assert_eq!(told(r"/a\040b\134c/\303\251"), Path::new(r"/a b\c/é"));
        assert_eq!(told(r"/a\zz"), Path::new(r"/a\zz"));
        let both = MsFlags::MS_NOSUID | MsFlags::MS_RELATIME;
        assert_eq!(kept("rw,nosuid,relatime"), both);
        assert_eq!(kept("ro"), MsFlags::MS_STRICTATIME);
    }
}
