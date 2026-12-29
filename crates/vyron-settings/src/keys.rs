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
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use vyron_core::safe_file::{self, Found, Held, How, Parsed};

/// The name the keys of VYRON have in the keychain of the system.
pub const SERVICE: &str = "VYRON";

/// How long another window has to finish writing the file.
const LOCKED: Duration = Duration::from_millis(200);
/// No copy before: it would keep a key the person took away.
const HOW: How = How {
    private: true,
    previous: false,
};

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
    fn entry(provider: &str) -> Result<keyring_core::Entry, String> {
        Self::opened().as_ref().map_err(Clone::clone)?;
        keyring_core::Entry::new(SERVICE, provider).map_err(|e| e.to_string())
    }

    /// Finds the keychain of the system, once: or why there is none.
    fn opened() -> &'static Result<(), String> {
        #[cfg(target_os = "macos")]
        use apple_native_keyring_store::keychain::Store;
        #[cfg(windows)]
        use windows_native_keyring_store::Store;
        #[cfg(all(unix, not(target_os = "macos")))]
        use zbus_secret_service_keyring_store::Store;
        static OPENED: OnceLock<Result<(), String>> = OnceLock::new();
        OPENED.get_or_init(|| {
            keyring_core::set_default_store(Store::new().map_err(|e| e.to_string())?);
            Ok(())
        })
    }
}

impl Vault for SystemVault {
    fn available(&self) -> bool {
        Self::opened().is_ok()
    }

    fn get(&self, provider: &str) -> Result<Option<String>, String> {
        match Self::entry(provider)?.get_password() {
            Ok(key) => Ok(Some(key)),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn set(&self, provider: &str, key: Option<&str>) -> Result<(), String> {
        let entry = Self::entry(provider)?;
        match key {
            Some(key) => entry.set_password(key).map_err(|e| e.to_string()),
            None => match entry.delete_credential() {
                Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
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

/// A part of the keychain: what it holds is kept under a name that starts
/// with that of the part, and nothing else can be read with it. With no
/// keychain, nothing is kept.
#[derive(Debug, Clone, Default)]
pub struct Drawer {
    name: &'static str,
    keys: Keys,
}

impl Drawer {
    /// Reads what this name holds: [`Keys::read_safe`]. In the background:
    /// the keychain can wait for the person.
    pub fn read(&self, id: &str) -> Safe {
        self.keys.read_safe(&format!("{}:{id}", self.name))
    }

    /// Keeps it, or forgets it: [`Keys::keep_safe`]. In the background too.
    pub fn keep(&self, id: &str, secret: Option<&str>) -> Result<(), NotKept> {
        self.keys.keep_safe(&format!("{}:{id}", self.name), secret)
    }
}

/// The name of the token of a Git host in the keychain. `key` is its scheme,
/// its name and its port, and on Azure DevOps the organization, or the
/// collection of a server, too: the token of one is not that of another.
pub fn git_id(key: &str) -> String {
    format!("git:{key}")
}

/// The new key of each provider; none for one taken away.
type Changes = BTreeMap<String, Option<String>>;

/// The keys the user gave, by provider.
#[derive(Clone, Default)]
pub struct Keys {
    /// The keys of `keys.toml`.
    keys: BTreeMap<String, String>,
    /// What else that file holds, which only a newer VYRON knows: written
    /// again as it is.
    rest: toml::Table,
    /// The changes that could not be written there: they last until VYRON
    /// closes, and go with the next one.
    unwritten: Changes,
    /// Where they are kept; none: in memory only.
    path: Option<PathBuf>,
    /// The keychain, when there is one that works.
    vault: Option<Arc<dyn Vault>>,
    /// What the keychain answered, by provider: it is asked once.
    seen: Arc<Mutex<BTreeMap<String, Option<String>>>>,
    /// How many keys moved from `keys.toml` to the keychain on opening.
    moved: usize,
    /// Where the file is, when its keys could not be read.
    lost: Option<PathBuf>,
    /// A newer VYRON wrote that file: it is not written over.
    newer: bool,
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
    /// read. A damaged one is set aside: the next key does not erase it.
    pub fn load(path: &Path) -> Keys {
        let mut this = Keys {
            path: Some(path.to_path_buf()),
            ..Keys::default()
        };
        match safe_file::read(path, HOW, parse) {
            Found::Good((keys, rest)) => (this.keys, this.rest) = (keys, rest),
            Found::Damaged(Some(aside)) => this.lost = Some(aside),
            Found::Damaged(None) | Found::Unreadable(_) => this.lost = this.path.clone(),
            Found::Newer => this.newer = true,
            Found::Missing | Found::Previous(_) => {}
        }
        this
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
        // A file left with keys it no longer holds would let them be read.
        let _ = self.change(moved.into_iter().map(|provider| (provider, None)));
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

    /// Where the file of the keys is, when they could not be read: damaged,
    /// it was set aside.
    pub fn lost(&self) -> Option<&Path> {
        self.lost.as_deref()
    }

    /// The file of the keys, when a newer VYRON wrote it: a key given now
    /// lasts until VYRON closes, unless the keychain takes it.
    pub fn newer(&self) -> Option<&Path> {
        self.path.as_deref().filter(|_| self.newer)
    }

    /// Whether the key of a provider only serves until VYRON closes: it could
    /// not be written.
    pub fn is_for_now(&self, provider: &str) -> bool {
        let given = self.unwritten.get(provider).cloned().flatten();
        given.is_some() && given == self.get(provider)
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
                    if self.keys.contains_key(provider) {
                        self.change([(provider.to_owned(), None)])?;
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
        self.change([(provider.to_owned(), key.map(str::to_owned))])?;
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

    /// The part of the keychain of this name. It knows none of the keys held
    /// here.
    pub fn drawer(&self, name: &'static str) -> Drawer {
        let keys = Keys {
            vault: self.vault.clone(),
            ..Keys::default()
        };
        Drawer { name, keys }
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

    /// Changes the keys of the file as it is now: another window may have
    /// changed them since. One that cannot be read is not written over: the
    /// keys then last until VYRON closes.
    fn change(
        &mut self,
        changes: impl IntoIterator<Item = (String, Option<String>)>,
    ) -> io::Result<()> {
        self.unwritten.extend(changes);
        let Some(path) = self.path.clone() else {
            self.apply();
            return Ok(());
        };
        // Worth keeping even if another window is stuck.
        let _held = Held::lock(&path, LOCKED);
        let read = safe_file::read(&path, HOW, parse);
        self.newer = matches!(read, Found::Newer);
        let there = match read {
            Found::Good((keys, rest)) => {
                (self.keys, self.rest) = (keys, rest);
                Ok(())
            }
            // The last key was taken away in another window, or the person
            // deleted the file: those in memory are not to come back.
            Found::Missing => {
                self.keys.clear();
                self.rest.clear();
                Ok(())
            }
            Found::Newer => Err(io::ErrorKind::Unsupported.into()),
            Found::Unreadable(e) => Err(e),
            Found::Damaged(None) => Err(io::Error::other(format!(
                "{} is damaged and cannot be moved",
                path.display()
            ))),
            Found::Damaged(Some(_)) | Found::Previous(_) => Ok(()),
        };
        let changes = self.unwritten.clone();
        self.apply();
        if let Err(e) = there.and_then(|()| self.write(&path)) {
            self.unwritten = changes;
            return Err(e);
        }
        Ok(())
    }

    /// Makes the changes to the keys in memory.
    fn apply(&mut self) {
        for (provider, key) in std::mem::take(&mut self.unwritten) {
            match key {
                Some(key) => self.keys.insert(provider, key),
                None => self.keys.remove(&provider),
            };
        }
    }

    /// Writes the keys of the file; with none left, the file goes.
    fn write(&self, path: &Path) -> io::Result<()> {
        if self.keys.is_empty() && self.rest.is_empty() && self.vault.is_some() {
            return match std::fs::remove_file(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let mut all = self.rest.clone();
        let keys = self.keys.iter();
        all.extend(keys.map(|(provider, key)| (provider.clone(), key.as_str().into())));
        let text = toml::to_string(&all).map_err(io::Error::other)?;
        let text = format!(
            "# The keys of the providers of the assistant of VYRON.\n# Keep this file to yourself.\n\n{text}"
        );
        safe_file::write(path, text.as_bytes(), HOW, |_| false)
    }
}

/// The last version of the file this VYRON reads. It writes none: the day an
/// older one would misread it, `version = 2` says so.
const VERSION: i64 = 1;

/// Reads the keys of a file, and apart what is no key. The reason one cannot
/// be read is not told: it would quote the line, and the key on it.
fn parse(bytes: &[u8]) -> Parsed<(BTreeMap<String, String>, toml::Table)> {
    let Ok(table) = toml::from_slice::<toml::Table>(bytes) else {
        return Parsed::Bad;
    };
    let version = table.get("version").and_then(toml::Value::as_integer);
    if version.is_some_and(|v| v > VERSION) {
        return Parsed::Newer;
    }
    let (mut keys, mut rest) = (BTreeMap::new(), toml::Table::new());
    for (name, value) in table {
        match value {
            toml::Value::String(key) => drop(keys.insert(name, key)),
            value => drop(rest.insert(name, value)),
        }
    }
    Parsed::Good((keys, rest))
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

    /// The keychain itself, with what speaks to it: a key is kept, read from
    /// several threads at once, changed and forgotten. By hand, or in the CI,
    /// in a session of its own:
    ///
    /// `dbus-run-session -- bash -c 'printf trial | gnome-keyring-daemon
    /// --unlock --components=secrets; cargo test -p vyron-settings --lib
    /// the_keychain -- --ignored'`
    #[test]
    #[ignore = "needs a keychain made for it"]
    fn the_keychain_keeps_changes_and_forgets_a_key() {
        let vault = SystemVault;
        assert!(vault.available(), "{:?}", SystemVault::opened());
        let name = format!("vyron-trial-{}", std::process::id());
        assert_eq!(vault.get(&name), Ok(None));
        for key in ["made-up-one", "made-up-two"] {
            vault.set(&name, Some(key)).unwrap();
            std::thread::scope(|s| {
                for _ in 0..8 {
                    s.spawn(|| assert_eq!(vault.get(&name), Ok(Some(key.to_owned()))));
                }
            });
        }
        vault.set(&name, None).unwrap();
        assert_eq!(vault.get(&name), Ok(None));
        vault.set(&name, None).unwrap();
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
    fn a_drawer_sees_its_part_of_the_keychain_and_never_a_file() {
        let dir = dir("drawer");
        let path = dir.join("keys.toml");
        let vault = Arc::new(MemoryVault::default());
        let mut keys = Keys::open(&path, vault.clone());
        keys.set("groq", Some("gsk_1")).unwrap();
        let drawer = keys.drawer("workflow");
        drawer.keep("p:TOKEN", Some("t-1")).unwrap();
        assert!(matches!(drawer.read("p:TOKEN"), Safe::Found(k) if k == "t-1"));
        // Not that of the assistant, whose name has another beginning.
        assert!(matches!(drawer.read("groq"), Safe::Absent));
        assert_eq!(
            vault.get("workflow:p:TOKEN").unwrap().as_deref(),
            Some("t-1")
        );
        assert!(!format!("{drawer:?}").contains("t-1"));
        drawer.keep("p:TOKEN", None).unwrap();
        assert!(matches!(drawer.read("p:TOKEN"), Safe::Absent));
        // Without a keychain, nothing is written anywhere.
        let bare = Keys::load(&path).drawer("workflow");
        assert!(bare.keep("p:TOKEN", Some("t-1")).is_err());
        assert!(!path.exists());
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

    #[test]
    fn a_damaged_file_is_set_aside_and_not_erased() {
        let dir = dir("damaged");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("keys.toml");
        let damaged = "groq = \"words, not a k";
        std::fs::write(&path, damaged).unwrap();
        let mut keys = Keys::load(&path);
        assert_eq!(keys.get("groq"), None);
        let aside = keys.lost().unwrap().to_path_buf();
        assert_ne!(aside, path);
        keys.set("openai", Some("other words")).unwrap();
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), damaged);
        let again = Keys::load(&path);
        assert_eq!(again.get("openai").as_deref(), Some("other words"));
        assert_eq!(again.lost(), None);
        assert!(!safe_file::previous_of(&path).exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for file in [&aside, &path] {
                let mode = std::fs::metadata(file).unwrap().permissions().mode();
                assert_eq!(mode & 0o777, 0o600);
            }
        }
        // One that cannot be read is left alone, and the key serves until
        // VYRON closes.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        let mut keys = Keys::load(&path);
        assert_eq!(keys.lost(), Some(path.as_path()));
        assert!(keys.set("groq", Some("words")).is_err());
        assert_eq!(keys.get("groq").as_deref(), Some("words"));
        assert!(path.is_dir());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_file_of_a_newer_vyron_is_left_as_it_is() {
        let dir = dir("newer");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("keys.toml");
        let newer = "version = 2\n[custom]\nkey = \"words\"\n";
        std::fs::write(&path, newer).unwrap();
        let there = || std::fs::read_to_string(&path).unwrap();
        let mut keys = Keys::load(&path);
        assert_eq!((keys.newer(), keys.lost()), (Some(path.as_path()), None));
        for key in [Some("other words"), None] {
            let e = keys.set("other", key).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::Unsupported);
            assert!(!e.to_string().contains("words"), "{e}");
            // It serves until VYRON closes.
            assert_eq!(keys.get("other").as_deref(), key);
            assert_eq!(keys.is_for_now("other"), key.is_some());
            assert_eq!(there(), newer);
        }
        // With a keychain and no key of its own, the file does not go.
        let vault = Arc::new(MemoryVault::default());
        let mut keys = Keys::open(&path, vault.clone());
        assert_eq!((keys.moved(), keys.get("custom")), (0, None));
        keys.set("other", Some("other words")).unwrap();
        assert!(!keys.is_for_now("other"));
        keys.set("other", None).unwrap();
        assert_eq!(there(), newer);
        assert!(!format!("{keys:?}").contains("words"));
        // It came while this window was open, with keys to take away.
        std::fs::write(&path, "custom = \"words\"\n").unwrap();
        let mut keys = Keys::load(&path);
        std::fs::write(&path, newer).unwrap();
        assert!(keys.set("custom", None).is_err());
        assert_eq!(
            (keys.newer(), there().as_str()),
            (Some(path.as_path()), newer)
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_is_no_key_stays_in_the_file_and_never_shows() {
        let dir = dir("rest");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("keys.toml");
        let text = "custom = \"words\"\nversion = 1\n[teams]\nshop = \"secret words\"\n";
        std::fs::write(&path, text).unwrap();
        let table = || -> toml::Table { std::fs::read_to_string(&path).unwrap().parse().unwrap() };
        let teams = table()["teams"].clone();
        let mut keys = Keys::load(&path);
        assert_eq!(
            (keys.lost(), keys.get("custom").as_deref()),
            (None, Some("words"))
        );
        assert!(!format!("{keys:?}").contains("words"));
        keys.set("other", Some("other words")).unwrap();
        assert_eq!(table()["teams"], teams);
        assert_eq!(table()["other"].as_str(), Some("other words"));
        // The keys move to the keychain: the rest keeps the file there.
        let keys = Keys::open(&path, Arc::new(MemoryVault::default()));
        assert_eq!(keys.moved(), 2);
        assert_eq!(table().keys().collect::<Vec<_>>(), ["teams", "version"]);
        assert_eq!(table()["teams"], teams);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn two_windows_do_not_erase_each_other() {
        let dir = dir("two");
        let path = dir.join("keys.toml");
        let (mut a, mut b) = (Keys::load(&path), Keys::load(&path));
        a.set("groq", Some("words")).unwrap();
        b.set("openai", Some("other words")).unwrap();
        assert_eq!(Keys::load(&path).get("groq").as_deref(), Some("words"));
        // One taken away does not come back with the other window.
        b.set("groq", None).unwrap();
        a.set("mistral", Some("more words")).unwrap();
        let there = Keys::load(&path);
        assert_eq!(there.get("groq"), None);
        assert_eq!(there.get("openai").as_deref(), Some("other words"));
        assert_eq!(there.get("mistral").as_deref(), Some("more words"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_last_key_taken_away_does_not_come_back_with_another_window() {
        let dir = dir("last");
        let path = dir.join("keys.toml");
        // The keychain is there and refuses: the file has the keys, and goes
        // with the last one.
        let refuses = || {
            Arc::new(MemoryVault {
                refuses: true,
                ..MemoryVault::default()
            })
        };
        Keys::open(&path, refuses())
            .set("groq", Some("words"))
            .unwrap();
        let mut a = Keys::open(&path, refuses());
        let mut b = Keys::open(&path, refuses());
        a.set("groq", None).unwrap();
        assert!(!path.exists());
        b.set("openai", Some("other words")).unwrap();
        assert_eq!(b.get("groq"), None);
        let there = Keys::load(&path);
        assert_eq!(there.get("groq"), None);
        assert_eq!(there.get("openai").as_deref(), Some("other words"));

        // A key that could not be written is not lost with it.
        std::fs::remove_file(&path).unwrap();
        let blocked = safe_file::beside(&path, "new");
        std::fs::create_dir(&blocked).unwrap();
        assert!(b.set("groq", Some("new words")).is_err());
        assert_eq!(b.get("groq").as_deref(), Some("new words"));
        std::fs::remove_dir(&blocked).unwrap();
        b.set("mistral", Some("more words")).unwrap();
        let there = Keys::load(&path);
        assert_eq!(there.get("groq").as_deref(), Some("new words"));
        assert_eq!(there.get("mistral").as_deref(), Some("more words"));
        assert_eq!(there.get("openai"), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
