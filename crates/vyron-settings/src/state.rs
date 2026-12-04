//! What VYRON remembers between two launches.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The most recent folders kept.
const RECENT: usize = 10;

/// What VYRON remembers between two launches.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// The folders opened lately, the most recent first.
    pub recent_folders: Vec<PathBuf>,
}

impl State {
    /// Reads the state; an empty one when the file is missing or broken.
    pub fn load(path: &Path) -> State {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Writes the state.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, text)
    }

    /// Puts a folder first among the recent ones.
    pub fn remember_folder(&mut self, folder: &Path) {
        self.recent_folders.retain(|f| f != folder);
        self.recent_folders.insert(0, folder.to_path_buf());
        self.recent_folders.truncate(RECENT);
    }

    /// Forgets the folders that no longer exist.
    pub fn forget_missing(&mut self) {
        self.recent_folders.retain(|f| f.is_dir());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_folders_are_unique_and_limited() {
        let mut s = State::default();
        for i in 0..15 {
            s.remember_folder(Path::new(&format!("/p{i}")));
        }
        s.remember_folder(Path::new("/p7"));
        assert_eq!(s.recent_folders.len(), RECENT);
        assert_eq!(s.recent_folders[0], Path::new("/p7"));
        assert_eq!(
            s.recent_folders
                .iter()
                .filter(|p| **p == Path::new("/p7"))
                .count(),
            1
        );
    }

    #[test]
    fn reads_back_what_it_writes() {
        let path = std::env::temp_dir().join(format!("vyron-state-{}.toml", std::process::id()));
        let mut s = State::default();
        s.remember_folder(Path::new("/home/me/project"));
        s.save(&path).unwrap();
        assert_eq!(State::load(&path), s);
        std::fs::write(&path, "not = [toml").unwrap();
        assert_eq!(State::load(&path), State::default());
        let _ = std::fs::remove_file(path);
    }
}
