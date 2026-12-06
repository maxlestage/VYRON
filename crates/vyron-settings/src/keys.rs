//! The keys of the providers of the assistant, kept apart from the
//! settings: in a file of their own (`keys.toml`) that only the user can
//! read, never in `config.toml`, which people share, and never in a
//! project.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The keys the user gave, by provider.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keys {
    keys: BTreeMap<String, String>,
    /// Where they are kept; none: in memory only.
    path: Option<PathBuf>,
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
        }
    }

    /// The key of a provider.
    pub fn get(&self, provider: &str) -> Option<&str> {
        self.keys
            .get(provider)
            .map(|k| k.trim())
            .filter(|k| !k.is_empty())
    }

    /// Keeps the key of a provider, or forgets it (`None`, or empty).
    pub fn set(&mut self, provider: &str, key: Option<&str>) -> std::io::Result<()> {
        match key.map(str::trim).filter(|k| !k.is_empty()) {
            Some(k) => self.keys.insert(provider.to_owned(), k.to_owned()),
            None => self.keys.remove(provider),
        };
        let Some(path) = &self.path else {
            return Ok(());
        };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_kept_for_the_user_alone() {
        let dir = std::env::temp_dir().join(format!("vyron-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("keys.toml");
        let mut keys = Keys::load(&path);
        assert_eq!(keys.get("groq"), None);
        keys.set("groq", Some("  gsk_123 ")).unwrap();
        keys.set("openai", Some("sk-1")).unwrap();
        keys.set("openai", Some("")).unwrap();
        let again = Keys::load(&path);
        assert_eq!(again.get("groq"), Some("gsk_123"));
        assert_eq!(again.get("openai"), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let mut memory = Keys::default();
        memory.set("groq", Some("k")).unwrap();
        assert_eq!(memory.get("groq"), Some("k"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
