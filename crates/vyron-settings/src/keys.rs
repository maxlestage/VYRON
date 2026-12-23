//! The keys of the providers of the assistant, kept apart from the
//! settings, never in `config.toml`, which people share, and never in a
//! project: in the keychain of the system (Keychain on macOS, the
//! Credential Manager on Windows, the Secret Service on Linux) when there
//! is one, else in a file of their own (`keys.toml`) that only the user can
//! read.
//!
//! The keys found in `keys.toml` move to the keychain when it works: each
//! is written there, read back, and only then taken out of the file.
//!
//! The tokens of the Git hosts are in the keychain or nowhere: they go
//! through [`Keys::keep_safe`] and [`Keys::read_safe`], which never use the
//! file.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The name the keys of VYRON have in the keychain of the system.
pub const SERVICE: &str = "VYRON";

/// A safe place for the keys, outside the files of VYRON.
pub trait Vault: Send + Sync {
    /// Whether it can be used here.
    fn available(&self) -> bool;
    /// The key of a provider, if there is one.
    fn get(&self, provider: &str) -> Result<Option<String>, String>;
    /// Keeps the key of a provider, or forgets it (`None`).
    fn set(&self, provider: &str, key: Option<&str>) -> Result<(), String>;
}

/// The keychain of the system.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemVault;

impl SystemVault {
    fn entry(provider: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, provider).map_err(|e| e.to_string())
    }
}

impl Vault for SystemVault {
    fn available(&self) -> bool {
        keyring::Entry::store_status().is_ok()
    }

    fn get(&self, provider: &str) -> Result<Option<String>, String> {
        match Self::entry(provider)?.get_password() {
            Ok(key) => Ok(Some(key)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn set(&self, provider: &str, key: Option<&str>) -> Result<(), String> {
        let entry = Self::entry(provider)?;
        match key {
            Some(key) => entry.set_password(key).map_err(|e| e.to_string()),
            None => match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(e.to_string()),
            },
        }
    }
}

/// Where the key of a provider is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// In the keychain of the system.
    Keychain,
    /// In `keys.toml`, which only the user can read.
    File,
}

/// What the keychain answers for a secret kept there and nowhere else.
///
/// No `Debug`: the secret would show in a message.
#[derive(Clone, PartialEq, Eq)]
pub enum Safe {
    /// The secret.
    Found(String),
    /// The keychain holds none by this name.
    Absent,
    /// The keychain is there but does not answer: it is locked, or refused.
    Locked,
    /// This computer has no keychain that works.
    NoKeychain,
}

/// Why a secret could not be kept in the keychain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotKept {
    /// The keychain refused it: it is locked.
    Locked,
    /// This computer has no keychain that works.
    NoKeychain,
}

/// The name of the token of a Git host in the keychain. `origin` is its
/// scheme, its name and its port: the token of a host is not that of
/// another one.
pub fn git_id(origin: &str) -> String {
    format!("git:{origin}")
}

/// The keys the user gave, by provider.
#[derive(Clone, Default)]
pub struct Keys {
    /// The keys of `keys.toml`.
    keys: BTreeMap<String, String>,
    /// Where they are kept; none: in memory only.
    path: Option<PathBuf>,
    /// The keychain, when there is one that works.
    vault: Option<Arc<dyn Vault>>,
    /// What the keychain answered, by provider: it is asked once.
    seen: Arc<Mutex<BTreeMap<String, Option<String>>>>,
    /// How many keys moved from `keys.toml` to the keychain on opening.
    moved: usize,
}

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the keys themselves.
        f.debug_struct("Keys")
            .field("in_file", &self.keys.keys().collect::<Vec<_>>())
            .field("path", &self.path)
            .field("keychain", &self.vault.is_some())
            .finish()
    }
}

fn clean(key: Option<&str>) -> Option<&str> {
    key.map(str::trim).filter(|k| !k.is_empty())
}

impl Keys {
    /// The keys kept in this file: none if it does not exist, or cannot be
    /// read.
    pub fn load(path: &Path) -> Keys {
        let keys = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| toml::from_str::<BTreeMap<String, String>>(&text).ok())
            .unwrap_or_default();
        Keys {
            keys,
            path: Some(path.to_path_buf()),
            ..Keys::default()
        }
    }

    /// The keys of this file and of `vault`, when it works here; those of
    /// the file move to the vault.
    pub fn open(path: &Path, vault: Arc<dyn Vault>) -> Keys {
        let mut keys = Keys::load(path);
        if vault.available() {
            keys.vault = Some(vault);
            keys.move_to_vault();
        }
        keys
    }

    /// Moves the keys of the file to the vault: each written, read back,
    /// then taken out of the file. One that does not go stays in the file.
    fn move_to_vault(&mut self) {
        let Some(vault) = self.vault.clone() else {
            return;
        };
        let mut moved = Vec::new();
        for (provider, key) in &self.keys {
            let Some(key) = clean(Some(key)) else {
                moved.push(provider.clone());
                continue;
            };
            if vault.set(provider, Some(key)).is_ok()
                && vault.get(provider).ok().flatten().as_deref() == Some(key)
            {
                self.remember(provider, Some(key));
                moved.push(provider.clone());
                self.moved += 1;
            }
        }
        if moved.is_empty() {
            return;
        }
        for provider in &moved {
            self.keys.remove(provider);
        }
        // A file left with keys it no longer holds would let them be read.
        let _ = self.write();
    }

    fn remember(&self, provider: &str, key: Option<&str>) {
        if let Ok(mut seen) = self.seen.lock() {
            seen.insert(provider.to_owned(), key.map(str::to_owned));
        }
    }

    /// How many keys moved from `keys.toml` to the keychain on opening.
    pub fn moved(&self) -> usize {
        self.moved
    }

    /// Whether the keychain of the system is used.
    pub fn in_keychain(&self) -> bool {
        self.vault.is_some()
    }

    /// The key of a provider: from the keychain, else from the file.
    pub fn get(&self, provider: &str) -> Option<String> {
        if let Some(vault) = &self.vault {
            let known = self.seen.lock().ok().and_then(|s| s.get(provider).cloned());
            let found = match known {
                Some(found) => found,
                None => {
                    let found = vault.get(provider).ok().flatten();
                    self.remember(provider, found.as_deref());
                    found
                }
            };
            if let Some(key) = clean(found.as_deref()) {
                return Some(key.to_owned());
            }
        }
        clean(self.keys.get(provider).map(String::as_str)).map(str::to_owned)
    }

    /// Where the key of a provider is kept, if there is one.
    pub fn place(&self, provider: &str) -> Option<Place> {
        if clean(self.keys.get(provider).map(String::as_str)).is_some() {
            return Some(Place::File);
        }
        self.get(provider).map(|_| Place::Keychain)
    }

    /// Keeps the key of a provider, or forgets it (`None`, or empty): in
    /// the keychain when there is one, else in the file. Says where.
    pub fn set(&mut self, provider: &str, key: Option<&str>) -> std::io::Result<Option<Place>> {
        let key = clean(key);
        if let Some(vault) = self.vault.clone() {
            match vault.set(provider, key) {
                Ok(()) => {
                    self.remember(provider, key);
                    // Not in the file any more.
                    if self.keys.remove(provider).is_some() {
                        self.write()?;
                    }
                    return Ok(key.map(|_| Place::Keychain));
                }
                Err(_) if key.is_none() => {
                    self.remember(provider, None);
                }
                // The keychain refused it: the file keeps it.
                Err(_) => {}
            }
        }
        match key {
            Some(k) => self.keys.insert(provider.to_owned(), k.to_owned()),
            None => self.keys.remove(provider),
        };
        self.write()?;
        Ok(key.map(|_| Place::File))
    }

    /// Keeps a secret in the keychain, or forgets it (`None`, or empty).
    /// Never in the file: with no keychain, it is not kept. The keychain may
    /// take time to answer: not to be called while drawing.
    pub fn keep_safe(&self, id: &str, secret: Option<&str>) -> Result<(), NotKept> {
        let vault = self.vault.as_ref().ok_or(NotKept::NoKeychain)?;
        let secret = clean(secret);
        vault.set(id, secret).map_err(|_| NotKept::Locked)?;
        // Some keychains say yes and keep nothing.
        match vault.get(id) {
            Ok(kept) if clean(kept.as_deref()) == secret => Ok(()),
            _ => Err(NotKept::Locked),
        }
    }

    /// Reads a secret kept with [`Keys::keep_safe`]. A keychain that is
    /// locked is told apart from one that does not hold it. The keychain may
    /// take time to answer: not to be called while drawing.
    pub fn read_safe(&self, id: &str) -> Safe {
        let Some(vault) = &self.vault else {
            return Safe::NoKeychain;
        };
        match vault.get(id) {
            Ok(found) => match clean(found.as_deref()) {
                Some(secret) => Safe::Found(secret.to_owned()),
                None => Safe::Absent,
            },
            Err(_) => Safe::Locked,
        }
    }

    /// Writes the keys of the file; with none left, the file goes.
    fn write(&self) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if self.keys.is_empty() && self.vault.is_some() {
            return match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string(&self.keys).map_err(std::io::Error::other)?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(path)?;
        // Made before, by someone else: only the user reads it from now.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(
            format!(
                "# The keys of the providers of the assistant of VYRON.\n# Keep this file to yourself.\n\n{text}"
            )
            .as_bytes(),
        )
    }
}

/// A vault in memory, for the tests: it can be made to fail.
#[derive(Default)]
pub struct MemoryVault {
    /// The keys it holds.
    pub keys: Mutex<BTreeMap<String, String>>,
    /// Whether it is there at all.
    pub missing: bool,
    /// Whether it refuses to keep keys.
    pub refuses: bool,
    /// Whether it refuses to read them too.
    pub locked: bool,
}

impl Vault for MemoryVault {
    fn available(&self) -> bool {
        !self.missing
    }

    fn get(&self, provider: &str) -> Result<Option<String>, String> {
        if self.locked {
            return Err("locked".into());
        }
        let keys = self.keys.lock().map_err(|e| e.to_string())?;
        Ok(keys.get(provider).cloned())
    }

    fn set(&self, provider: &str, key: Option<&str>) -> Result<(), String> {
        if self.refuses || self.locked {
            return Err("locked".into());
        }
        let mut keys = self.keys.lock().map_err(|e| e.to_string())?;
        match key {
            Some(k) => keys.insert(provider.to_owned(), k.to_owned()),
            None => keys.remove(provider),
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-keys-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn keys_are_kept_for_the_user_alone() {
        let dir = dir("file");
        let path = dir.join("keys.toml");
        let mut keys = Keys::load(&path);
        assert_eq!(keys.get("groq"), None);
        assert_eq!(
            keys.set("groq", Some("  gsk_123 ")).unwrap(),
            Some(Place::File)
        );
        keys.set("openai", Some("sk-1")).unwrap();
        assert_eq!(keys.set("openai", Some("")).unwrap(), None);
        let again = Keys::load(&path);
        assert_eq!(again.get("groq").as_deref(), Some("gsk_123"));
        assert_eq!(again.get("openai"), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let mut memory = Keys::default();
        memory.set("groq", Some("k")).unwrap();
        assert_eq!(memory.get("groq").as_deref(), Some("k"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn keys_go_to_the_keychain_and_those_of_the_file_move_there() {
        let dir = dir("vault");
        let path = dir.join("keys.toml");
        // Saved by an older VYRON, in the file.
        Keys::load(&path).set("groq", Some("gsk_old")).unwrap();
        let vault = Arc::new(MemoryVault::default());
        let mut keys = Keys::open(&path, vault.clone());
        assert!(keys.in_keychain());
        assert_eq!(keys.moved(), 1);
        assert_eq!(vault.get("groq").unwrap().as_deref(), Some("gsk_old"));
        // The file held only it: it is gone.
        assert!(!path.exists());
        assert_eq!(keys.get("groq").as_deref(), Some("gsk_old"));
        assert_eq!(keys.place("groq"), Some(Place::Keychain));

        // A new key goes to the keychain, never to the file.
        assert_eq!(
            keys.set("openai", Some(" sk-2 ")).unwrap(),
            Some(Place::Keychain)
        );
        assert_eq!(vault.get("openai").unwrap().as_deref(), Some("sk-2"));
        assert!(!path.exists());
        // Forgotten, it leaves the keychain.
        keys.set("groq", None).unwrap();
        assert_eq!(vault.get("groq").unwrap(), None);
        assert_eq!(keys.get("groq"), None);
        // Opened again: read from the keychain.
        let again = Keys::open(&path, vault.clone());
        assert_eq!(again.moved(), 0);
        assert_eq!(again.get("openai").as_deref(), Some("sk-2"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn without_a_keychain_the_file_keeps_the_keys() {
        let dir = dir("fallback");
        let path = dir.join("keys.toml");
        // No keychain at all (a server without the Secret Service).
        let missing = Arc::new(MemoryVault {
            missing: true,
            ..MemoryVault::default()
        });
        let mut keys = Keys::open(&path, missing);
        assert!(!keys.in_keychain());
        assert_eq!(keys.set("groq", Some("gsk_1")).unwrap(), Some(Place::File));
        assert_eq!(Keys::load(&path).get("groq").as_deref(), Some("gsk_1"));

        // A keychain that refuses (locked): the file keeps them, nothing is lost.
        let refuses = Arc::new(MemoryVault {
            refuses: true,
            ..MemoryVault::default()
        });
        let mut keys = Keys::open(&path, refuses.clone());
        assert_eq!(keys.moved(), 0);
        assert_eq!(keys.get("groq").as_deref(), Some("gsk_1"));
        assert_eq!(keys.place("groq"), Some(Place::File));
        assert_eq!(keys.set("openai", Some("sk-3")).unwrap(), Some(Place::File));
        assert_eq!(Keys::load(&path).get("openai").as_deref(), Some("sk-3"));
        assert_eq!(refuses.get("openai").unwrap(), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_token_of_a_git_host_is_in_the_keychain_or_nowhere() {
        let dir = dir("safe");
        let path = dir.join("keys.toml");
        let id = git_id("https://git.example.com");
        assert_eq!(id, "git:https://git.example.com");

        let vault = Arc::new(MemoryVault::default());
        let keys = Keys::open(&path, vault.clone());
        assert!(keys.read_safe(&id) == Safe::Absent);
        assert_eq!(keys.keep_safe(&id, Some(" one ")), Ok(()));
        assert!(keys.read_safe(&id) == Safe::Found("one".into()));
        assert_eq!(vault.get(&id).unwrap().as_deref(), Some("one"));
        assert_eq!(keys.keep_safe(&id, None), Ok(()));
        assert!(keys.read_safe(&id) == Safe::Absent);

        // Locked, or not there: said, and never the file in its place.
        for (missing, refuses, locked, kept, read) in [
            (true, false, false, NotKept::NoKeychain, Safe::NoKeychain),
            (false, true, false, NotKept::Locked, Safe::Absent),
            (false, false, true, NotKept::Locked, Safe::Locked),
        ] {
            let vault = Arc::new(MemoryVault {
                missing,
                refuses,
                locked,
                ..MemoryVault::default()
            });
            let keys = Keys::open(&path, vault);
            assert_eq!(keys.keep_safe(&id, Some("two")), Err(kept));
            assert!(keys.read_safe(&id) == read);
            assert!(!path.exists());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_keys_never_show_in_the_debug_output() {
        let mut keys = Keys::default();
        keys.set("groq", Some("gsk_secret_value")).unwrap();
        let shown = format!("{keys:?}");
        assert!(shown.contains("groq"), "{shown}");
        assert!(!shown.contains("gsk_secret_value"), "{shown}");
    }
}
