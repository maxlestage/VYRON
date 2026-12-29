//! Whether a file is the one its author signed: asked to the program that
//! knows the keys the person accepted. No key is ever fetched.

use super::{Unsigned, ran};
use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use vyron_core::process::Ended;
use vyron_git::signing::{Kind, Signers};

/// What a signature says of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seen {
    /// It is the file of someone whose key the person accepted.
    Known {
        /// Who.
        who: String,
        /// What tells their key from another.
        key: String,
    },
    /// It is the file of whoever has this key, and nobody here says who that
    /// is.
    Stranger {
        /// Who the key itself claims to be of.
        who: Option<String>,
        /// What tells it from another.
        key: String,
    },
    /// The key is too old, was taken back, or is refused here.
    Refused {
        /// Who it is of.
        who: Option<String>,
        /// What tells it from another.
        key: String,
    },
    /// The key is not here: nothing can be said.
    NoKey(String),
    /// The file is not the one that was signed.
    Broken,
}

/// Of what this signature is made. None when it is of a kind VYRON does not
/// check.
pub fn kind_of(signature: &Path) -> Option<Kind> {
    let mut start = Vec::new();
    let file = File::open(signature).ok()?;
    file.take(64).read_to_end(&mut start).ok()?;
    if start.starts_with(b"-----BEGIN SSH SIGNATURE-----") {
        return Some(Kind::Ssh);
    }
    // Or not written as text: a packet of OpenPGP that is a signature, of the
    // old form or of the new one.
    let packet = matches!(start.first(), Some(0x88..=0x8a | 0xc2));
    let text = start.starts_with(b"-----BEGIN PGP SIGNATURE-----");
    (text || packet).then_some(Kind::OpenPgp)
}

fn words(words: &[&str]) -> Vec<OsString> {
    words.iter().map(OsString::from).collect()
}

/// What the lines of `gpg --status-fd` say. None when they say nothing.
fn read_gpg(lines: &[String]) -> Option<Seen> {
    // One for each signature of the file.
    let mut all: Vec<Seen> = Vec::new();
    for line in lines {
        let Some(line) = line.strip_prefix("[GNUPG:] ") else {
            continue;
        };
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let (id, who) = rest.split_once(' ').unwrap_or((rest, ""));
        let (key, name) = (id.to_owned(), who.trim().to_owned());
        let who = (!name.is_empty()).then_some(name);
        match word {
            "GOODSIG" => all.push(Seen::Stranger { who, key }),
            "EXPSIG" | "EXPKEYSIG" | "REVKEYSIG" => all.push(Seen::Refused { who, key }),
            "BADSIG" => all.push(Seen::Broken),
            // Its key is not here, or it is of a kind this program is too old
            // for.
            "ERRSIG" => all.push(Seen::NoKey(key)),
            "VALIDSIG" => {
                // The whole print, in place of its end.
                if let Some(Seen::Stranger { key: of, .. } | Seen::Refused { key: of, .. }) =
                    all.last_mut()
                {
                    *of = key;
                }
            }
            "TRUST_FULLY" | "TRUST_ULTIMATE" => {
                if let Some(Seen::Stranger { who, key }) = all.last().cloned() {
                    let who = who.unwrap_or_else(|| key.clone());
                    all.pop();
                    all.push(Seen::Known { who, key });
                }
            }
            "TRUST_NEVER" => {
                if let Some(Seen::Stranger { who, key }) = all.last().cloned() {
                    all.pop();
                    all.push(Seen::Refused { who, key });
                }
            }
            _ => {}
        }
    }
    // One that is broken is enough to refuse the file.
    all.into_iter().min_by_key(|seen| match seen {
        Seen::Broken => 0,
        Seen::Known { .. } => 1,
        Seen::Stranger { .. } => 2,
        Seen::Refused { .. } => 3,
        Seen::NoKey(_) => 4,
    })
}

/// The key a line of `ssh-keygen` ends with.
fn key_of(lines: &[String]) -> Option<String> {
    let good = lines.iter().find(|line| line.starts_with("Good "))?;
    Some(good.rsplit_once(" key ")?.1.trim().to_owned())
}

/// Says of whom `file` is, from `signature`, made of `kind`. `signers` are the
/// people whose SSH keys the person accepted; for OpenPGP, `gpg` knows them.
///
/// The programs are the ones of the computer, never those a project names.
pub fn of_whom(
    (file, signature, kind): (&Path, &Path, Kind),
    signers: &Signers,
    stop: &AtomicBool,
) -> Result<Seen, Unsigned> {
    let name = match kind {
        Kind::Ssh => "ssh-keygen",
        Kind::OpenPgp => "gpg",
    };
    let program = super::program(name)?;
    let folder = std::env::temp_dir();
    let run = |args: Vec<OsString>, input: Option<&Path>| {
        let mut through = vec![program.clone().into_os_string()];
        through.extend(args);
        let input = input.map(File::open).transpose()?;
        ran(through, (&folder, input), &|| true, stop)
    };
    let failed = |lines: Vec<String>| {
        let why = lines.last().cloned();
        Err(Unsigned::Failed(why.unwrap_or_else(|| name.to_owned())))
    };
    if kind == Kind::OpenPgp {
        let mut args = words(&["--batch", "--status-fd", "1", "--no-auto-key-retrieve"]);
        args.extend(words(&["--disable-dirmngr", "--verify", "--"]));
        args.extend([signature.into(), file.into()]);
        let (_, lines) = run(args, None)?;
        return match read_gpg(&lines) {
            Some(seen) => Ok(seen),
            None => failed(lines),
        };
    }
    let mut args = words(&["-Y", "check-novalidate", "-n", "file", "-s"]);
    args.push(signature.into());
    let (ended, lines) = run(args, Some(file))?;
    let key = match ended {
        Ended::Succeeded => key_of(&lines).unwrap_or_default(),
        _ if lines
            .iter()
            .any(|line| line.contains("incorrect signature")) =>
        {
            return Ok(Seen::Broken);
        }
        _ => return failed(lines),
    };
    let Some(allowed) = signers.allowed.as_deref().filter(|path| path.is_file()) else {
        return Ok(Seen::Stranger { who: None, key });
    };
    let of_allowed = |what: &str| {
        let mut args = words(&["-Y", what, "-f"]);
        args.push(allowed.into());
        args.push("-s".into());
        args.push(signature.into());
        args
    };
    let (ended, names) = run(of_allowed("find-principals"), None)?;
    let Some(who) = names.first().filter(|_| ended == Ended::Succeeded) else {
        return Ok(Seen::Stranger { who: None, key });
    };
    let mut args = of_allowed("verify");
    args.extend(words(&["-n", "file", "-I", who]));
    if let Some(revoked) = &signers.revoked {
        args.extend(["-r".into(), revoked.into()]);
    }
    let (ended, _) = run(args, Some(file))?;
    let who = who.clone();
    Ok(match ended {
        Ended::Succeeded => Seen::Known { who, key },
        _ => Seen::Refused {
            who: Some(who),
            key,
        },
    })
}

#[cfg(test)]
mod tests;
