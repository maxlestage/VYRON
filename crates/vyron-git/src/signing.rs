//! The key the person signs their commits and tags with: read from the
//! settings of Git, for what else they sign.

use crate::{Repo, run};

/// What a key is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Of OpenSSH.
    Ssh,
    /// Of GnuPG, or of what speaks as it does.
    OpenPgp,
}

/// A key, as the settings of Git name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SigningKey {
    /// What it is of.
    pub kind: Kind,
    /// Its file, or for SSH the public key itself; for OpenPGP, what names it.
    pub key: String,
    /// The program that signs with it.
    pub program: String,
}

impl SigningKey {
    /// The public key, when it is written in the settings of Git in place of
    /// the name of a file: an agent then has the other half.
    pub fn itself(&self) -> Option<&str> {
        let text = match self.key.strip_prefix("key::") {
            Some(text) => text,
            None => self.key.starts_with("ssh-").then_some(&*self.key)?,
        };
        (self.kind == Kind::Ssh).then_some(text)
    }
}

impl Repo {
    /// The key of the person for this project. None when they chose none, or
    /// one that only a company gives (X.509).
    pub fn signing_key(&self) -> Option<SigningKey> {
        let (kind, programs, usual) = match self.setting("gpg.format").as_deref() {
            None | Some("openpgp") => (
                Kind::OpenPgp,
                &["gpg.openpgp.program", "gpg.program"][..],
                "gpg",
            ),
            Some("ssh") => (Kind::Ssh, &["gpg.ssh.program"][..], "ssh-keygen"),
            Some(_) => return None,
        };
        let key = match kind {
            Kind::Ssh => self.setting_of_a_file("user.signingkey"),
            Kind::OpenPgp => self.setting("user.signingkey"),
        };
        let program = programs
            .iter()
            .find_map(|name| self.setting_of_a_file(name));
        Some(SigningKey {
            kind,
            key: key?,
            program: program.unwrap_or_else(|| usual.to_owned()),
        })
    }

    /// A setting that names a file, its `~` read.
    fn setting_of_a_file(&self, name: &str) -> Option<String> {
        let mut c = self.command();
        c.args(["config", "--type=path", "--get", name]);
        let out = run(c).ok()?;
        let value = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        (!value.is_empty()).then_some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Shop(PathBuf);

    impl Shop {
        fn new(name: &str) -> Shop {
            let id = std::process::id();
            let dir = std::env::temp_dir().join(format!("vyron-signing-{name}-{id}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let shop = Shop(dir);
            shop.git(&["init", "--quiet"]);
            // Whatever the computer that runs the tests has.
            for name in ["gpg.format", "user.signingkey"] {
                shop.git(&["config", name, ""]);
            }
            shop
        }

        fn git(&self, args: &[&str]) {
            let done = crate::git(&self.0).args(args).output().unwrap();
            assert!(done.status.success(), "{done:?}");
        }

        fn key(&self) -> Option<SigningKey> {
            Repo::discover(&self.0).unwrap().signing_key()
        }
    }

    impl Drop for Shop {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_key_of_the_person_is_read_from_git() {
        let shop = Shop::new("read");
        assert_eq!(shop.key(), None);
        shop.git(&["config", "user.signingkey", "ABCD 1234"]);
        shop.git(&["config", "gpg.program", "gpg2"]);
        let key = |kind, key: &str, program: &str| {
            Some(SigningKey {
                kind,
                key: key.into(),
                program: program.into(),
            })
        };
        assert_eq!(shop.key(), key(Kind::OpenPgp, "ABCD 1234", "gpg2"));
        shop.git(&["config", "gpg.format", "ssh"]);
        shop.git(&["config", "user.signingkey", "/keys/nora.pub"]);
        assert_eq!(shop.key(), key(Kind::Ssh, "/keys/nora.pub", "ssh-keygen"));
        assert_eq!(shop.key().unwrap().itself(), None);
        for (written, itself) in [
            ("ssh-ed25519 AAAA nora", "ssh-ed25519 AAAA nora"),
            ("key::ecdsa-sha2 AAAA", "ecdsa-sha2 AAAA"),
        ] {
            shop.git(&["config", "user.signingkey", written]);
            assert_eq!(shop.key().unwrap().itself(), Some(itself));
        }
        shop.git(&["config", "gpg.format", "x509"]);
        assert_eq!(shop.key(), None);
    }

    #[test]
    fn a_home_in_the_name_of_a_key_is_read() {
        let shop = Shop::new("home");
        shop.git(&["config", "gpg.format", "ssh"]);
        shop.git(&["config", "user.signingkey", "~/.ssh/nora.pub"]);
        let key = shop.key().unwrap().key;
        assert!(
            !key.contains('~') && key.ends_with("/.ssh/nora.pub"),
            "{key}"
        );
    }
}
