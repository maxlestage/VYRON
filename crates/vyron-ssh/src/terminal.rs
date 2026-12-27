//! A terminal there: the `ssh` of the system in a terminal of this computer,
//! and the shell of the account at its other end, in the folder asked for.

use crate::address::Address;
use crate::link::{Ssh, Why};
use std::ffi::OsString;
use std::fmt::Write;

/// What to start in a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    /// The `ssh` of the system.
    pub program: String,
    /// Its arguments.
    pub args: Vec<String>,
    /// How it asks the person, and where it finds its programs.
    pub variables: Vec<(String, String)>,
}

/// What `ssh` ends with when it is the connection that did, and not the shell.
pub const NO_LINE: i32 = 255;

impl Ssh {
    /// The terminal in this folder: a path from the root there.
    pub fn terminal(&self, address: &Address, folder: &str) -> Result<Start, Why> {
        let text = |text: OsString| {
            let said = |text: OsString| Why::NotStarted(text.to_string_lossy().into_owned());
            text.into_string().map_err(said)
        };
        let mut args = self.options(address, "-t");
        let line = shell_in(folder, address.host());
        args.extend(["--", address.host(), &line].map(OsString::from));
        let variables = self.variables().map(|(name, value)| {
            let pair = (text(name)?, text(value)?);
            Ok::<_, Why>(pair)
        });
        Ok(Start {
            program: text(self.program().into())?,
            args: args.into_iter().map(text).collect::<Result<_, _>>()?,
            variables: variables.collect::<Result<_, _>>()?,
        })
    }
}

/// What the other computer runs: the shell of the account, as at a login, in
/// this folder. The shell that reads it can be any, `fish` or `csh` too: the
/// folder is written in octal, which none of them understands before `sh`.
///
/// First it gives the terminal its title, the name of the computer: whoever
/// started it knows by this that the person is let in. `ssh` itself writes
/// its errors in the terminal too, but never a title.
fn shell_in(folder: &str, title: &str) -> String {
    let (folder, title) = (octal(folder), octal(title));
    // The `x`: `$(…)` takes away the ends of line a name can end with. The
    // oldest `sh` do not know `-l`.
    format!(
        "exec sh -c 'printf \"\\033]2;{title}\\007\"; \
         d=$(printf \"{folder}x\"); cd \"${{d%x}}\" || exit 1; \
         COLORTERM=truecolor; export COLORTERM; \
         case \"${{SHELL:=/bin/sh}}\" in */sh|*/dash) exec \"$SHELL\";; \
         *) exec \"$SHELL\" -l;; esac'"
    )
}

fn octal(text: &str) -> String {
    let mut octal = String::with_capacity(text.len() * 4);
    for byte in text.bytes() {
        let _ = write!(octal, "\\{byte:03o}");
    }
    octal
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(ssh: &Ssh, folder: &str) -> Start {
        let address = Address::read("nora@workshop:2222/srv/shop").unwrap();
        ssh.terminal(&address, folder).unwrap()
    }

    #[test]
    fn a_terminal_lends_nothing_either() {
        let ssh = Ssh::at("ssh".into()).with_variable("SSH_ASKPASS", "vyron");
        let start = start(&ssh, "/srv/shop");
        let has = |wanted: &str| start.args.iter().any(|a| a == wanted);
        for wanted in ["-t", "-a", "-x", "ClearAllForwardings=yes", "Tunnel=no"] {
            assert!(has(wanted), "{wanted}: {:?}", start.args);
        }
        // Else a pasted `~.` would end it, and `~C` open a way through.
        assert!(has("EscapeChar=none"));
        assert!(!has("-T") && !has("BatchMode=yes"));
        let end = start.args.iter().position(|a| a == "--").unwrap();
        assert_eq!(start.args[end + 1], "workshop");
        assert_eq!(start.args.len(), end + 3);
        let asks = ("SSH_ASKPASS".to_owned(), "vyron".to_owned());
        assert!(start.variables.contains(&asks));
    }

    #[test]
    fn no_folder_is_read_as_a_command() {
        let name = "/srv/a'b \"$(touch oops)\" \\ `id` %s\n;é!";
        let line = shell_in(name, "workshop");
        for bad in ["touch", "id", "%s", ";é", "a'b", "\n"] {
            assert!(!line.contains(bad), "{bad}: {line}");
        }
        assert_eq!(line.matches('\'').count(), 2);
    }

    /// With the shells of this computer in the place of those there.
    #[cfg(unix)]
    #[test]
    fn the_shell_of_the_account_starts_in_the_folder() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::{Command, Stdio};
        let top = std::env::temp_dir().join(format!("vyron-ssh-shell-{}", std::process::id()));
        let folder = top.join("it's $(touch oops) \\ é %d\n");
        std::fs::create_dir_all(&folder).unwrap();
        let folder = std::fs::canonicalize(&folder).unwrap();
        // A shell that only says how it was started.
        for (name, wanted) in [("fish", "-l"), ("sh", ""), ("dash", "")] {
            let own = top.join(name);
            std::fs::write(&own, "#!/bin/sh\nprintf '%s|' \"$*\" \"$COLORTERM\"; pwd\n").unwrap();
            std::fs::set_permissions(&own, std::fs::Permissions::from_mode(0o755)).unwrap();
            for login in ["sh", "bash", "zsh", "fish", "dash", "ksh", "csh"] {
                let Some(login) = vyron_core::process::find(login) else {
                    continue;
                };
                let mut command = Command::new(login);
                vyron_core::process::no_window(&mut command);
                let line = shell_in(folder.to_str().unwrap(), "workshop");
                let out = command
                    .args(["-c", &line])
                    .env("SHELL", &own)
                    .stdin(Stdio::null())
                    .output()
                    .unwrap();
                let said = String::from_utf8_lossy(&out.stdout).into_owned();
                let expected = format!(
                    "\x1b]2;workshop\x07{wanted}|truecolor|{}\n",
                    folder.display()
                );
                assert_eq!(said, expected, "{}", String::from_utf8_lossy(&out.stderr));
            }
        }
        let gone = Command::new("sh")
            .args(["-c", &shell_in("/no/such/folder", "workshop")])
            .stderr(Stdio::null())
            .status();
        assert_eq!(gone.unwrap().code(), Some(1));
        let _ = std::fs::remove_dir_all(&top);
    }
}
