//! The wall of macOS, put up by the system around a program: Seatbelt, which
//! holds the applications of the App Store too. `sandbox-exec` takes a list
//! of what is allowed; the kernel refuses the rest, to the program and to all
//! it starts.
//!
//! Apple gives no other way to an application that starts any program, and
//! says that this one may change. Where it is gone, there is no wall and it
//! is said; where it no longer understands the list, nothing runs.
//!
//! macOS has no network for a program alone: without that of the computer, it
//! has none.

use crate::{Asked, Network};
use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The program of the system that puts up the wall.
const SEATBELT: &str = "/usr/bin/sandbox-exec";

/// What every program needs. The folders come after it.
///
/// The size and the date of any file can be asked for, as on Linux: without
/// them, a program cannot tell where it is. What it holds, and what a folder
/// holds, cannot.
const RULES: &str = r#"(version 1)
(deny default)
(allow process-fork)
(allow process-info* (target same-sandbox))
(allow signal (target same-sandbox))
(allow file-read-metadata)
(allow file-read-data (literal "/"))
(allow file-read* (subpath "/dev/fd") (literal "/dev/random") (literal "/dev/urandom"))
(allow file-read* file-write-data file-ioctl
  (literal "/dev/null") (literal "/dev/zero") (literal "/dev/dtracehelper"))
(allow file-write-data (subpath "/dev/fd"))
(allow ipc-posix-sem)
(allow mach-lookup (global-name "com.apple.system.opendirectoryd.libinfo"))
(allow sysctl-read
  (sysctl-name-prefix "hw.")
  (sysctl-name-prefix "machdep.cpu.")
  (sysctl-name
    "kern.argmax" "kern.boottime" "kern.hostname" "kern.hv_vmm_present"
    "kern.iossupportversion" "kern.maxfiles" "kern.maxfilesperproc" "kern.maxproc"
    "kern.maxprocperuid" "kern.ngroups" "kern.osproductversion"
    "kern.osproductversioncompat" "kern.osrelease" "kern.ostype" "kern.osvariant_status"
    "kern.osversion" "kern.secure_kernel" "kern.usrstack64" "kern.version"
    "sysctl.proc_cputype" "sysctl.proc_translated" "vm.loadavg"))
"#;

/// The network of the computer, and what tells names and certificates apart.
/// The sockets that are files stay closed, but the one of the names.
const ONLINE: &str = r#"(allow system-socket)
(allow network-outbound (remote ip) (literal "/private/var/run/mDNSResponder"))
(allow network-bind network-inbound (local ip))
(allow mach-lookup
  (global-name "com.apple.SystemConfiguration.DNSConfiguration")
  (global-name "com.apple.SystemConfiguration.configd")
  (global-name "com.apple.trustd")
  (global-name "com.apple.trustd.agent"))
"#;

/// Nothing is put up: the system only says whether it could.
pub(crate) fn possible() -> bool {
    Path::new(SEATBELT).is_file()
}

/// Puts up the wall and becomes the program; comes back only to say why not.
pub(crate) fn become_it(asked: &Asked) -> String {
    let (rules, folders) = match list(asked) {
        Ok(ready) => ready,
        Err(why) => return why,
    };
    let mut wall = Command::new(SEATBELT);
    wall.arg("-p").arg(rules);
    for (name, folder) in folders {
        let mut said = OsString::from(format!("{name}="));
        said.push(folder);
        wall.arg("-D").arg(said);
    }
    let failed = wall.arg(&asked.program).args(&asked.args).exec();
    format!("{SEATBELT}: {failed}")
}

/// The list of what is allowed, and the folders it names. They are given
/// aside: whatever is in a path, it adds nothing to the list.
fn list(asked: &Asked) -> Result<(String, Vec<(String, PathBuf)>), String> {
    let mut rules = RULES.to_owned();
    let mut folders = Vec::new();
    // The last rule that knows a file decides: what is read, then what is
    // hidden of it, then what is written, whatever it holds.
    const READ: &str = "file-read* file-map-executable process-exec*";
    let mut rule = |what: &str, kind: &str, path: PathBuf| {
        let name = format!("{kind}{}", folders.len());
        rules.push_str(&format!("({what} (subpath (param \"{name}\")))\n"));
        folders.push((name, path));
    };
    // The system knows a folder by its real path: `/tmp` is `/private/tmp`.
    // One that went away since is left out.
    for path in asked.read.iter().filter_map(|p| p.canonicalize().ok()) {
        rule(&format!("allow {READ}"), "READ", path);
    }
    for path in asked.hide.iter().filter_map(|p| p.canonicalize().ok()) {
        let closed = "deny file-read-data file-read-xattr file-map-executable process-exec*";
        rule(closed, "HIDE", path);
    }
    for path in &asked.write {
        let there = path.canonicalize();
        let there = there.map_err(|e| format!("a folder to write in: {e}"))?;
        // A program still going on could have put a link there.
        if there != *path {
            return Err(format!("{} is reached through a link", path.display()));
        }
        // What was closed by its name is opened by its name: `file-read*`
        // alone would leave the rule above in force.
        let open = format!("allow {READ} file-read-data file-read-xattr file-write* file-ioctl");
        rule(&open, "WRITE", there);
    }
    if asked.network == Network::Computer {
        rules.push_str(ONLINE);
    }
    Ok((rules, folders))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_adds_nothing_to_the_list() {
        let dir = std::env::temp_dir().join(format!(
            "vyron-seatbelt-{}\")(allow default)(\"",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let mut asked = Asked {
            write: vec![dir.clone()],
            read: vec!["/usr/bin".into(), "/not/there".into()],
            hide: vec!["/usr/bin/true".into()],
            network: Network::Own,
            program: "/usr/bin/true".into(),
            args: Vec::new(),
        };
        let (rules, folders) = list(&asked).unwrap();
        assert!(!rules.contains("allow default"), "{rules}");
        assert!(!rules.contains("network"), "{rules}");
        assert_eq!(folders[0], ("READ0".to_owned(), "/usr/bin".into()));
        assert_eq!(folders[1], ("HIDE1".to_owned(), "/usr/bin/true".into()));
        assert_eq!(folders[2], ("WRITE2".to_owned(), dir.clone()));
        assert_eq!(folders.len(), 3);
        let place = |word: &str| rules.find(word).unwrap();
        assert!(place("READ0") < place("HIDE1") && place("HIDE1") < place("WRITE2"));
        // A name that leads elsewhere gives nothing to write in.
        let link = dir.with_extension("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        asked.write = vec![link.clone()];
        assert!(list(&asked).is_err());
        std::fs::remove_file(link).unwrap();
        asked.write = vec![dir.clone()];
        asked.network = Network::Computer;
        assert!(list(&asked).unwrap().0.contains("network-outbound"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(list(&asked).is_err());
    }
}
