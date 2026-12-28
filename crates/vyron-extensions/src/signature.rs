//! Who answers for an extension.
//!
//! An author signs an extension with a key of theirs: `extension.sig`, beside
//! its `extension.toml`, holds the public key and the signature of its files.
//! VYRON knows no author, and says so: what it knows is that the next version
//! comes from the one who made the first. An update signed by another key, or
//! no longer signed, is refused, whatever it says of itself.
//!
//! What comes with VYRON, or from its catalog, which it signs, is answered for
//! by VYRON.

use crate::library::fingerprint;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The file of the signature, beside `extension.toml`.
pub const SIGNATURE: &str = "extension.sig";

/// The version of its format this VYRON reads.
pub const FORMAT: u32 = 1;

/// What is signed: these bytes, then a line for each file. A signature of an
/// extension is never that of anything else.
const SIGNED_AS: &str = "VYRON extension\n";

/// The most a signature may weigh.
pub const MOST_SIGNATURE: usize = 4096;

/// What stands for VYRON where the one who answers is kept.
const VYRON: &str = "vyron";

/// The public key of an author, in base64.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorKey(String);

impl fmt::Display for AuthorKey {
    /// A few signs a person can compare with those the author publishes.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let print = fingerprint(self.0.as_bytes()).to_uppercase();
        for (i, c) in print.chars().take(20).enumerate() {
            if i > 0 && i % 4 == 0 {
                f.write_str(" ")?;
            }
            write!(f, "{c}")?;
        }
        Ok(())
    }
}

/// Who answers for an extension.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Signer {
    /// Nobody: it has no signature, or it was installed before VYRON looked.
    #[default]
    Nobody,
    /// VYRON: it comes with it, or is in the catalog it signs.
    Vyron,
    /// Whoever has this key.
    Author(AuthorKey),
}

impl Signer {
    /// As it is kept; none for nobody.
    pub(crate) fn kept(&self) -> Option<String> {
        match self {
            Signer::Nobody => None,
            Signer::Vyron => Some(VYRON.to_owned()),
            Signer::Author(key) => Some(key.0.clone()),
        }
    }

    /// From what was kept.
    pub(crate) fn from_kept(kept: Option<&str>) -> Signer {
        match kept {
            None => Signer::Nobody,
            Some(VYRON) => Signer::Vyron,
            Some(key) => Signer::Author(AuthorKey(key.to_owned())),
        }
    }

    /// Whether an extension of this one may take the place of one of `there`;
    /// `vouched` when VYRON has it in its catalog.
    pub(crate) fn may_replace(&self, vouched: bool, there: &Signer) -> bool {
        match there {
            Signer::Nobody => true,
            Signer::Vyron => vouched,
            Signer::Author(_) => self == there,
        }
    }
}

/// Why a signature is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BadSignature {
    /// One of the files is not the one that was signed.
    Changed,
    /// It is of a format this VYRON does not read: which.
    Format(u32),
    /// It cannot be read: why.
    Unreadable(String),
}

impl fmt::Display for BadSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BadSignature::Changed => write!(
                f,
                "{SIGNATURE} is not the signature of these files: one of them changed since"
            ),
            BadSignature::Format(format) => write!(
                f,
                "{SIGNATURE} is of format {format}, this VYRON reads {FORMAT}: update VYRON"
            ),
            BadSignature::Unreadable(why) => write!(f, "{SIGNATURE} cannot be read: {why}"),
        }
    }
}

/// What `extension.sig` says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Signed {
    /// The version of its format.
    format: u32,
    /// The public key of the author.
    key: String,
    /// The signature of the files.
    signature: String,
}

/// The bytes signed for the files of an extension.
fn signed(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut bytes = SIGNED_AS.to_owned();
    for (name, file) in files {
        bytes.push_str(&format!("{} {name}\n", fingerprint(file)));
    }
    bytes.into_bytes()
}

/// Whose signature this is, of these files; or why it is not one.
pub(crate) fn check(text: &str, files: &[(&str, &[u8])]) -> Result<Signer, BadSignature> {
    #[derive(Deserialize)]
    struct Head {
        format: u32,
    }
    let unread = |e: toml::de::Error| BadSignature::Unreadable(e.message().to_owned());
    let head: Head = toml::from_str(text).map_err(unread)?;
    if head.format != FORMAT {
        return Err(BadSignature::Format(head.format));
    }
    let said: Signed = toml::from_str(text).map_err(unread)?;
    if !vyron_update::verify(&signed(files), &said.signature, &[&said.key]) {
        return Err(BadSignature::Changed);
    }
    Ok(Signer::Author(AuthorKey(said.key)))
}

/// The text of `extension.sig` for these files, with a private key.
pub fn sign(private: &str, files: &[(&str, &[u8])]) -> Result<String, String> {
    let said = Signed {
        format: FORMAT,
        key: vyron_update::public_key(private)?,
        signature: vyron_update::sign(&signed(files), private)?,
    };
    toml::to_string(&said).map_err(|e| e.to_string())
}

/// The key a private key answers for.
pub fn author(private: &str) -> Result<AuthorKey, String> {
    vyron_update::public_key(private).map(AuthorKey)
}

/// Makes the key of an author, in a file only they can read, never over
/// another; and never beside an extension, whose folder is given away.
pub fn new_key(path: &Path) -> Result<AuthorKey, String> {
    let said = |e: io::Error| format!("{}: {e}", path.display());
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty());
    let folder = folder.unwrap_or(Path::new("."));
    if folder.join(crate::MANIFEST).exists() {
        let folder = folder.display();
        return Err(format!(
            "{folder} is the folder of an extension: keep your key elsewhere, or it leaves with it"
        ));
    }
    let (private, _) = vyron_update::new_key()?;
    let key = author(&private)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path).map_err(said)?;
    file.write_all(private.as_bytes()).map_err(said)?;
    file.sync_all().map_err(said)?;
    Ok(key)
}

/// Signs the extension of a folder with the key of a file: writes its
/// `extension.sig`, and gives the key and where it was written.
pub fn sign_folder(folder: &Path, key: &Path) -> Result<(AuthorKey, PathBuf), String> {
    let private = std::fs::read_to_string(key).map_err(|e| format!("{}: {e}", key.display()))?;
    let private = private.trim();
    let author = author(private).map_err(|e| format!("{}: {e}", key.display()))?;
    let files = crate::library::Files::of_folder(folder);
    let files = files.map_err(|e| format!("{}: {e}", folder.display()))?;
    let text = sign(private, &files.list())?;
    let path = folder.join(SIGNATURE);
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((author, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [(&str, &[u8]); 2] = [("extension.toml", b"id = 1"), ("main.ry", b"fn run")];

    fn private() -> String {
        vyron_update::new_key().expect("a key").0
    }

    #[test]
    fn a_signature_is_of_these_files_by_this_key() {
        let private = private();
        let text = sign(&private, &FILES).expect("signed");
        let signer = check(&text, &FILES).expect("checked");
        assert_eq!(signer, Signer::Author(author(&private).expect("a key")));

        let changed: [(&str, &[u8]); 2] = [FILES[0], ("main.ry", b"fn ruN")];
        let renamed: [(&str, &[u8]); 2] = [FILES[0], ("main.rs", b"fn run")];
        for files in [
            &changed[..],
            &renamed[..],
            &FILES[..1],
            &[FILES[1], FILES[0]],
        ] {
            assert_eq!(check(&text, files), Err(BadSignature::Changed));
        }
        // Another key put in the place of the author's.
        let other = sign(&self::private(), &FILES).expect("signed");
        let line = |text: &str, name: &str| {
            let mut lines = text.lines();
            lines.find(|l| l.starts_with(name)).expect(name).to_owned()
        };
        let mixed = text.replace(&line(&text, "key"), &line(&other, "key"));
        assert!(check(&mixed, &FILES).is_err());
    }

    #[test]
    fn what_is_not_a_signature_is_said() {
        for (text, why) in [
            ("", "missing field"),
            ("format = 2\nmore = true", "is of format 2"),
            ("format = 1\nkey = \"\"", "missing field `signature`"),
            (
                "format = 1\nkey = \"\"\nsignature = \"\"",
                "not the signature",
            ),
        ] {
            let refused = check(text, &FILES).expect_err("refused").to_string();
            assert!(refused.contains(why), "{text:?}: {refused}");
        }
    }

    #[test]
    fn a_key_is_read_by_a_person() {
        let key = AuthorKey("Tm9yYQ==".into()).to_string();
        assert_eq!(key.split(' ').count(), 5, "{key}");
        let good = |c: char| c.is_ascii_digit() || c.is_ascii_uppercase();
        assert!(key.split(' ').all(|g| g.len() == 4 && g.chars().all(good)));
    }

    #[test]
    fn only_the_same_one_takes_the_place() {
        let nora = Signer::Author(AuthorKey("nora".into()));
        let other = Signer::Author(AuthorKey("other".into()));
        for (new, vouched, there, may) in [
            (&Signer::Nobody, false, &Signer::Nobody, true),
            (&nora, false, &Signer::Nobody, true),
            (&nora, false, &nora, true),
            (&other, false, &nora, false),
            (&other, true, &nora, false),
            (&Signer::Nobody, false, &nora, false),
            (&Signer::Vyron, true, &nora, false),
            (&Signer::Vyron, true, &Signer::Vyron, true),
            (&nora, true, &Signer::Vyron, true),
            (&nora, false, &Signer::Vyron, false),
            (&Signer::Nobody, false, &Signer::Vyron, false),
        ] {
            assert_eq!(new.may_replace(vouched, there), may, "{new:?} {there:?}");
        }
        for signer in [&nora, &Signer::Vyron, &Signer::Nobody] {
            assert_eq!(&Signer::from_kept(signer.kept().as_deref()), signer);
        }
    }
}
