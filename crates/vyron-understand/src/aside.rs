//! A folder of the person alone, beside the project, for what a program makes
//! there.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};
use vyron_platform_core::TaskId;

/// How long one that was left stays: a terminal may still read it.
const LEFT: Duration = Duration::from_secs(24 * 3600);

/// The folder, gone with it unless it is [left](Aside::leave).
#[derive(Debug)]
pub struct Aside {
    folder: PathBuf,
    left: AtomicBool,
}

impl Aside {
    /// A new one, whose name says what it is for.
    pub fn new(what: &str) -> io::Result<Aside> {
        let id = TaskId::random().map_err(io::Error::other)?;
        let folder = std::env::temp_dir().join(format!("vyron-{what}-{id}"));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&folder)?;
        Ok(Aside {
            folder,
            left: AtomicBool::new(false),
        })
    }

    /// Where it is.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Leaves it there: a program that goes on without us reads it.
    pub fn leave(&self) {
        self.left.store(true, Ordering::Relaxed);
    }

    /// Removes those that were left for this, a day ago or more.
    pub fn sweep(what: &str) {
        let start = format!("vyron-{what}-");
        let there = std::fs::read_dir(std::env::temp_dir());
        for entry in there.into_iter().flatten().flatten() {
            let name = entry.file_name();
            let id = name.to_str().and_then(|name| name.strip_prefix(&start));
            let ours = id.is_some_and(is_an_id);
            // What a link leads to is not looked at.
            let told = entry.metadata().ok().filter(|told| ours && told.is_dir());
            let since = told.and_then(|told| told.modified().ok());
            let since = since.and_then(|at| SystemTime::now().duration_since(at).ok());
            if since.is_some_and(|since| since > LEFT) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// Whether this is how a [`TaskId`] is written.
fn is_an_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Drop for Aside {
    fn drop(&mut self) {
        if !self.left.load(Ordering::Relaxed) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_unless_it_is_left() {
        let gone = Aside::new("aside").unwrap();
        let there = gone.folder().to_path_buf();
        std::fs::write(there.join("a"), "a").unwrap();
        drop(gone);
        assert!(!there.exists());
        let left = Aside::new("aside").unwrap();
        let there = left.folder().to_path_buf();
        left.leave();
        drop(left);
        assert!(there.exists());
        // Today's is still read.
        Aside::sweep("aside");
        assert!(there.exists());
        std::fs::remove_dir_all(there).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn an_old_one_is_swept_and_nothing_else() {
        let old = Aside::new("swept").unwrap();
        old.leave();
        let there = old.folder().to_path_buf();
        let other = std::env::temp_dir().join(format!("vyron-swept-mine-{}", std::process::id()));
        std::fs::create_dir_all(&other).unwrap();
        let long_ago = SystemTime::now() - LEFT - Duration::from_secs(60);
        for folder in [&there, &other] {
            let folder = std::fs::File::open(folder).unwrap();
            folder.set_modified(long_ago).unwrap();
        }
        Aside::sweep("swept");
        assert!(!there.exists() && other.exists());
        std::fs::remove_dir_all(other).unwrap();
    }
}
