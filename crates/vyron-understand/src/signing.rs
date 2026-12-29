//! Signing a file with the key the person signs their commits with: VYRON has
//! no key of theirs, and starts the program that has it, as Git does. And
//! checking what someone else signed ([`check`]).

pub mod check;

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use vyron_core::process::{self, Ended, Order, Outputs, Step};
use vyron_git::signing::{Kind, SigningKey};
use vyron_platform_core::TaskId;

/// How long the person has to give the word of their key, to the window that
/// asks for it.
const LIMIT: Duration = Duration::from_secs(180);

/// The lines kept to tell why it was not signed.
const LAST: usize = 6;

/// The lines read: these programs say a few.
const MOST: usize = 400;

/// Why there is no signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unsigned {
    /// This program is not here.
    Missing(String),
    /// What the program said, or the system.
    Failed(String),
    /// The person asked to stop.
    Stopped,
}

impl From<io::Error> for Unsigned {
    fn from(why: io::Error) -> Unsigned {
        Unsigned::Failed(why.to_string())
    }
}

/// How the file of a signature ends, for a key of this kind.
pub fn ending(kind: Kind) -> &'static str {
    match kind {
        Kind::Ssh => ".sig",
        Kind::OpenPgp => ".asc",
    }
}

/// A folder of the person alone, gone with it.
struct Aside(PathBuf);

impl Aside {
    fn new() -> io::Result<Aside> {
        let id = TaskId::random().map_err(io::Error::other)?;
        let folder = std::env::temp_dir().join(format!("vyron-sign-{id}"));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&folder)?;
        Ok(Aside(folder))
    }
}

impl Drop for Aside {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The arguments that sign the file `name`, beside which the signature goes.
fn arguments(key: &SigningKey, name: &str, root: &Path) -> Vec<OsString> {
    let words = |words: &[&str]| words.iter().map(OsString::from).collect::<Vec<_>>();
    match key.kind {
        Kind::Ssh => {
            let mut all = words(&["-Y", "sign", "-n", "file", "-f"]);
            match key.itself() {
                // In the folder, and the other half is with an agent.
                Some(_) => all.extend(words(&["key.pub", "-U"])),
                // Git reads the name of a file from the project.
                None => all.push(root.join(&key.key).into()),
            }
            all.push(name.into());
            all
        }
        Kind::OpenPgp => {
            let mut all = words(&["--batch", "--yes", "--armor", "--detach-sign"]);
            all.extend(words(&["--local-user", &key.key]));
            all.extend(words(&["--output", &format!("{name}{}", ending(key.kind))]));
            all.push(name.into());
            all
        }
    }
}

/// Where this program is.
fn program(name: &str) -> Result<PathBuf, Unsigned> {
    let found = process::which(name).or_else(|| vyron_git::signing::brought_by_git(name));
    found.ok_or_else(|| Unsigned::Missing(name.to_owned()))
}

/// Runs a program to its end in this folder, and reads what it says. `input`
/// is what it reads.
fn ran(
    through: Vec<OsString>,
    (folder, input): (&Path, Option<File>),
    may: &dyn Fn() -> bool,
    stop: &AtomicBool,
) -> Result<(Ended, Vec<String>), Unsigned> {
    let order = Order {
        id: TaskId::random().map_err(io::Error::other)?,
        command: String::new(),
        through,
        folder: folder.to_path_buf(),
        room: None,
        limit: Some(LIMIT),
        env: Vec::new(),
        outputs: Outputs::Together,
        may,
    };
    let mut lines: Vec<String> = Vec::new();
    let mut say = |step: Step| {
        if let Step::Line(line) = step {
            let line = crate::observatory::shown(&String::from_utf8_lossy(line));
            if !line.trim().is_empty() && lines.len() < MOST {
                lines.push(line.trim().to_owned());
            }
        }
    };
    let done = match input {
        Some(input) => process::run_on(input, order, stop, &mut say),
        None => process::run(order, stop, &mut say),
    };
    match done.ended() {
        Ended::Stopped => Err(Unsigned::Stopped),
        Ended::NotStarted(why) => Err(Unsigned::Failed(why.clone())),
        ended => Ok((ended.clone(), lines)),
    }
}

/// Signs `content`, the file `name` of a release of the project at `root`:
/// the content of its signature. The word of the key is asked by its own
/// program, never by VYRON.
///
/// It starts a program that the settings of Git name: whoever calls it asked
/// first whether the project may run something. `may` says whether it still
/// can.
pub fn sign(
    key: &SigningKey,
    (name, content): (&str, &[u8]),
    root: &Path,
    may: &dyn Fn() -> bool,
    stop: &AtomicBool,
) -> Result<Vec<u8>, Unsigned> {
    let program = program(&key.program)?;
    let aside = Aside::new()?;
    std::fs::write(aside.0.join(name), content)?;
    if let Some(itself) = key.itself() {
        std::fs::write(aside.0.join("key.pub"), format!("{itself}\n"))?;
    }
    let mut through = vec![program.into_os_string()];
    through.extend(arguments(key, name, root));
    let (ended, lines) = ran(through, (&aside.0, None), may, stop)?;
    if ended != Ended::Succeeded {
        let last = &lines[lines.len().saturating_sub(LAST)..];
        return Err(Unsigned::Failed(match last {
            [] => key.program.clone(),
            last => last.join(" "),
        }));
    }
    let signature = aside.0.join(format!("{name}{}", ending(key.kind)));
    let signature = std::fs::read(signature)?;
    match signature.starts_with(b"-----BEGIN ") {
        true => Ok(signature),
        false => Err(Unsigned::Failed(key.program.clone())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    const SUMS: &[u8] = b"0123  shop.zip\n";

    pub(in crate::signing) fn ran(program: &str, args: &[&str], folder: &Path) -> bool {
        let mut command = Command::new(program);
        let command = process::no_window(&mut command);
        let command = command.args(args).current_dir(folder);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    /// A key made for the test; none where there is no OpenSSH of this age.
    pub(in crate::signing) fn made(folder: &Path, word: &str) -> Option<SigningKey> {
        let args = ["-q", "-t", "ed25519", "-N", word, "-C", "nora@example.com"];
        let made = ran("ssh-keygen", &[&args[..], &["-f", "nora"]].concat(), folder);
        made.then(|| SigningKey {
            kind: Kind::Ssh,
            key: folder.join("nora.pub").to_string_lossy().into_owned(),
            program: "ssh-keygen".into(),
        })
    }

    fn signs(key: &SigningKey, root: &Path) -> Result<Vec<u8>, Unsigned> {
        let stop = AtomicBool::new(false);
        sign(key, ("SHA256SUMS", SUMS), root, &|| true, &stop)
    }

    #[test]
    fn a_key_of_ssh_signs_what_ssh_then_checks() {
        let aside = Aside::new().unwrap();
        let Some(mut key) = made(&aside.0, "") else {
            return;
        };
        let good = signs(&key, &aside.0).unwrap();
        let text = String::from_utf8(good.clone()).unwrap();
        assert!(text.starts_with("-----BEGIN SSH SIGNATURE-----"), "{text}");
        // Another file is not what was signed.
        std::fs::write(aside.0.join("SHA256SUMS.sig"), good).unwrap();
        for (content, right) in [(SUMS, true), (&b"4567  shop.zip\n"[..], false)] {
            let file = aside.0.join("SHA256SUMS");
            std::fs::write(&file, content).unwrap();
            let args = ["-Y", "check-novalidate", "-n", "file"];
            let mut command = Command::new("ssh-keygen");
            let command = process::no_window(&mut command).args(args);
            let command = command.args(["-s", "SHA256SUMS.sig"]).current_dir(&aside.0);
            let command = command.stdin(std::fs::File::open(file).unwrap());
            let done = command.output().unwrap();
            assert_eq!(done.status.success(), right, "{done:?}");
        }
        // Named from the project.
        key.key = "nora.pub".into();
        assert!(signs(&key, &aside.0).is_ok());
    }

    #[test]
    fn what_the_program_says_is_told() {
        let aside = Aside::new().unwrap();
        let Some(mut key) = made(&aside.0, "") else {
            return;
        };
        key.key = "nobody.pub".into();
        let Err(Unsigned::Failed(why)) = signs(&key, &aside.0) else {
            panic!()
        };
        assert!(why.contains("nobody.pub"), "{why}");
    }

    #[test]
    fn a_program_that_is_not_here_is_named() {
        let key = SigningKey {
            kind: Kind::OpenPgp,
            key: "Nora".into(),
            program: "vyron-no-such-program".into(),
        };
        let missing = Unsigned::Missing("vyron-no-such-program".into());
        assert_eq!(signs(&key, Path::new(".")), Err(missing));
    }

    #[test]
    fn the_word_of_a_key_is_never_asked_nor_written_by_vyron() {
        let key = |kind, key: &str| SigningKey {
            kind,
            key: key.into(),
            program: String::new(),
        };
        let told = |key| {
            let all = arguments(&key, "SHA256SUMS", Path::new("shop"));
            let all: Vec<_> = all.iter().map(|one| one.to_string_lossy()).collect();
            all.join(" ").replace('\\', "/")
        };
        assert_eq!(
            told(key(Kind::Ssh, "nora.pub")),
            "-Y sign -n file -f shop/nora.pub SHA256SUMS"
        );
        assert_eq!(
            told(key(Kind::Ssh, "key::ssh-ed25519 AAAA")),
            "-Y sign -n file -f key.pub -U SHA256SUMS"
        );
        assert_eq!(
            told(key(Kind::OpenPgp, "-ABCD")),
            "--batch --yes --armor --detach-sign --local-user -ABCD --output SHA256SUMS.asc SHA256SUMS"
        );
    }
}
