//! Who asks for a large file, and where.
//!
//! Git downloads none of them: they are asked by HTTP, in another crate. What
//! says who the person is leaves this one in a [`SignIn`] alone. It is for one
//! address, and nothing shows it.
//!
//! It is the token, when there is one. Else nothing is said first: many
//! projects are public. When the host wants to know, the person's own Git is
//! asked (`git credential fill`), or their SSH is, for a project that goes
//! through it. VYRON does not keep what they answer, nor has Git keep it.

use super::access::{Until, authorization, fault, long_until, nowhere, ssh_command};
use super::copy::{Copy, read_tree};
use super::{Access, Address, Fault, OnProgress, Step};
use crate::run_in_own_with_input as run_with_input;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use std::io::Write;
use std::process::Command;

/// Where a project says that its large files are.
const CONFIG: &str = ".lfsconfig";
/// The settings of it that count, the first one first.
const PLACES: [&str; 2] = ["lfs.url", "remote.origin.lfsurl"];
/// A longer one is not read.
const LONGEST: u64 = 64 * 1024;
/// The name of the command Git runs SSH as.
const ALIAS: &str = "vyron-large";

/// Where to ask for the large files of a project, and what says who asks. The
/// headers are a password: they are for this address alone, and are neither in
/// what `Debug` shows, nor in a [`Fault`].
#[derive(Clone)]
pub struct SignIn {
    address: String,
    headers: Vec<(String, String)>,
    /// What the host answered by SSH.
    said: Option<Vec<u8>>,
    project: Address,
    in_clear: bool,
}

impl std::fmt::Debug for SignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SignIn(hidden)")
    }
}

impl SignIn {
    /// The address of the large files, on the host of the project, without a
    /// final `/`. The one in [`SignIn::said`] comes first.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// What the host answered by SSH, for a project that goes through it: the
    /// JSON of `git-lfs-authenticate`, with an address and its headers. They
    /// are a password too, and that address can be signed.
    pub fn said(&self) -> Option<&[u8]> {
        self.said.as_deref()
    }

    /// The headers that say who asks: names and values.
    pub fn headers(&self) -> impl Iterator<Item = (&str, &str)> {
        self.headers.iter().map(|(name, value)| (&**name, &**value))
    }

    /// Whether it says who asks.
    pub fn is_signed(&self) -> bool {
        !self.headers.is_empty() || self.said.is_some()
    }

    /// Whether these headers may go to `address` too: it is on the host of the
    /// project, and of the same account there.
    pub fn is_for(&self, address: &str) -> bool {
        self.project.large_at(address).is_ok()
    }

    /// Whether this computer may be answered in clear: the project is on it.
    pub fn is_in_clear(&self) -> bool {
        self.in_clear
    }
}

impl Copy {
    /// Where to ask for the large files of the project, and as who.
    ///
    /// The project can name an address of its own host. It cannot name another
    /// server, [`Fault::OtherServer`]: it would choose who gets the token.
    pub fn sign_in(&self, access: &Access, on: OnProgress) -> Result<SignIn, Fault> {
        if let Some(halfway) = self.halfway() {
            return Err(Fault::Halfway(halfway));
        }
        let project = self.address();
        let named = self.large_place(access, on)?;
        let chosen = named.is_some();
        let address = match named {
            Some(named) => project.large_at(&named).map_err(|server| {
                let unnamed = server.is_empty();
                Fault::OtherServer(if unnamed { CONFIG.into() } else { server })
            })?,
            None => project.large().ok_or(Fault::LargeGone)?,
        };
        let (token, said) = match access {
            Access::Token(token) => (Some(authorization(token, project)?), None),
            Access::Own if chosen => (None, None),
            Access::Own => (None, by_ssh(project, on)?),
        };
        Ok(SignIn {
            address,
            headers: token.into_iter().collect(),
            said,
            project: project.clone(),
            in_clear: project.is_in_clear(),
        })
    }

    /// The same as `asked`, that the host refused, with what the person's own
    /// Git signs in with there. [`Fault::SignIn`] when it knows nothing for
    /// this host.
    pub fn own_sign_in(&self, asked: &SignIn, on: OnProgress) -> Result<SignIn, Fault> {
        let web = asked.project.on_the_web().ok_or(Fault::SignIn)?;
        Ok(SignIn {
            headers: vec![own(&web, &asked.project, on)?],
            said: None,
            ..asked.clone()
        })
    }

    /// The address the project itself gives for its large files.
    fn large_place(&self, access: &Access, on: OnProgress) -> Result<Option<String>, Fault> {
        // It may say another server: the host of the project is not asked.
        let unread = || Fault::OtherServer(CONFIG.into());
        let place = self.folder().join(CONFIG);
        // A link is not followed.
        let here = std::fs::symlink_metadata(&place).ok();
        let text = match here.filter(|meta| meta.is_file()) {
            Some(meta) if meta.len() > LONGEST => return Err(unread()),
            Some(_) => std::fs::read(&place)?,
            // It is in the project, and not on the disk.
            None => {
                let tree = self.ask(&["ls-tree", "-z", "--full-tree", "HEAD", "--", CONFIG])?;
                let entry = read_tree(&tree).map(|(_, entry)| entry).next();
                let Some(entry) = entry.filter(|entry| entry.mode.is_file()) else {
                    return Ok(None);
                };
                self.fetch_missing(&[entry.id.clone()].into(), access, on)?;
                self.content(&entry.id)?
            }
        };
        if text.len() as u64 > LONGEST {
            return Err(unread());
        }
        let mut c = nowhere();
        c.args(["config", "-z", "--no-includes", "--file", "-", "--list"]);
        let out = run_with_input(c, &text).map_err(|_| unread())?;
        let out = String::from_utf8_lossy(&out.stdout).into_owned();
        let said = |place: &str| {
            // The last one counts.
            let entries = out.split('\0').filter_map(|entry| entry.split_once('\n'));
            let found = entries.rev().find(|(key, _)| *key == place);
            let value = found.map(|(_, value)| value.trim().to_owned());
            value.filter(|value| !value.is_empty())
        };
        Ok(PLACES.into_iter().find_map(said))
    }
}

/// Asks the person's own Git who they are for the host of `web`, an address of
/// a project. Whatever it answers stays in memory: Git is told neither that it
/// was good nor that it was wrong, as it would then keep it or forget it.
fn own(web: &str, project: &Address, on: OnProgress) -> Result<(String, String), Fault> {
    let (scheme, rest) = web.split_once("://").ok_or(Fault::SignIn)?;
    let (host, path) = rest.split_once('/').ok_or(Fault::SignIn)?;
    let mut c = nowhere();
    c.args(["credential", "fill"]);
    // By its input: an argument can be seen by the other programs. It is short
    // enough to be there before anyone reads it.
    let (input, mut writer) = std::io::pipe()?;
    writer.write_all(format!("protocol={scheme}\nhost={host}\npath={path}\n\n").as_bytes())?;
    drop(writer);
    c.stdin(input);
    let said = long_until(c, &Access::Own, Step::Asking, on, Until::TooLong)?;
    let said = said.ok_or(Fault::SignIn)?;
    let out = String::from_utf8(said.out).unwrap_or_default();
    let value = |name: &str| {
        let mut lines = out.lines().filter_map(|line| line.split_once('='));
        lines.find(|(key, _)| *key == name).map(|(_, value)| value)
    };
    match (said.ok, value("username"), value("password")) {
        (true, Some(user), Some(password)) => {
            let both = STANDARD.encode(format!("{user}:{password}"));
            Ok(("Authorization".into(), format!("Basic {both}")))
        }
        // Its words are not told: they are about a question nobody saw.
        _ => match fault(&said.err, project) {
            Fault::NoGit(e) => Err(Fault::NoGit(e)),
            _ => Err(Fault::SignIn),
        },
    }
}

/// Asks the host by SSH where its large files are, and with what to ask for
/// them. None when the project does not go through SSH, or when its host knows
/// no such command: the web is asked then, as Git LFS does.
fn by_ssh(project: &Address, on: OnProgress) -> Result<Option<Vec<u8>>, Fault> {
    let Some(c) = ssh_command().and_then(|ssh| authenticate(&ssh, project)) else {
        return Ok(None);
    };
    // Here the host writes to VYRON itself, with no Git between.
    let said = long_until(c, &Access::Own, Step::Asking, on, Until::TooLong)?;
    let said = said.ok_or_else(|| Fault::Unreadable(project.host().to_owned()))?;
    if said.ok {
        return Ok(Some(said.out));
    }
    if said.err.contains("git-lfs-authenticate") {
        // The host, or its shell, speaks of the command itself.
        return Ok(None);
    }
    match fault(&said.err, project) {
        // Nothing that is known: the host may only let a few commands in, and
        // each has its own words for it.
        Fault::Git(_) | Fault::Page => Ok(None),
        known => Err(known),
    }
}

/// The question to the host of a project, with `ssh`: a line for a shell, as
/// the person can have set. Git runs it, as one of its aliases: it has a shell
/// on Windows too. None when something in the address could be read by that
/// shell.
fn authenticate(ssh: &str, project: &Address) -> Option<Command> {
    let (who, port, path) = project.for_ssh()?;
    let port = port.map_or(String::new(), |port| format!(" -p {port}"));
    let line = format!("!{ssh}{port} '{who}' 'git-lfs-authenticate {path} download'");
    let mut c = nowhere();
    c.arg("-c").arg(format!("alias.{ALIAS}={line}")).arg(ALIAS);
    Some(c)
}
