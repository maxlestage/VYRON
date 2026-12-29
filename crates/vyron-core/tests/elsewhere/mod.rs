//! A made-up place where commands run, for the tests of what uses one: the
//! same computer, where the project has another name, and one more variable.

use std::ffi::OsString;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use vyron_core::process::{Entered, Room, moved};

/// The place. Its commands have `ELSEWHERE=yes`.
#[derive(Debug)]
pub struct Elsewhere {
    root: PathBuf,
    /// The other name of the project.
    pub there: String,
    /// What was asked of it.
    pub asked: Mutex<Vec<String>>,
    /// Why it makes no place for a copy, when it makes none.
    pub refuses: Option<String>,
    /// The places made for copies.
    pub made: Mutex<Vec<Arc<Elsewhere>>>,
}

impl Elsewhere {
    /// One for this project; `beside` is a folder that is not in it, where
    /// `there` is made, unless the project is a link to it.
    pub fn of(root: &Path, beside: &Path) -> Elsewhere {
        let there = beside.join("there");
        if !there.exists() {
            symlink(root, &there).unwrap();
        }
        Elsewhere {
            root: root.to_path_buf(),
            there: there.to_string_lossy().into_owned(),
            asked: Mutex::default(),
            refuses: None,
            made: Mutex::default(),
        }
    }

    fn asks(&self, what: String) {
        self.asked.lock().unwrap().push(what);
    }
}

impl Room for Elsewhere {
    fn name(&self) -> String {
        "container of-the-tests".into()
    }

    fn enter(
        &self,
        command: &str,
        folder: &Path,
        env: &[(OsString, Option<OsString>)],
        mark: &str,
    ) -> Result<Entered, String> {
        self.asks(format!("run {command}"));
        let inside = folder.strip_prefix(&self.root).map_err(|e| e.to_string())?;
        let script = "cd \"$0\" && export ELSEWHERE=yes MARK=\"$1\" && eval \"$2\"";
        let there = Path::new(&self.there).join(inside);
        let words = ["/bin/sh", "-c", script].map(OsString::from);
        let rest = [there.into(), mark.into(), command.into()];
        Ok(Entered {
            words: words.into_iter().chain(rest).collect(),
            env: env.to_vec(),
        })
    }

    fn end(&self, _: &str) {
        self.asks("end".into());
    }

    fn there(&self, path: &Path) -> Option<String> {
        let inside = path.strip_prefix(&self.root).ok()?;
        let there = Path::new(&self.there).join(inside);
        Some(there.to_str()?.trim_end_matches('/').to_owned())
    }

    fn here(&self, named: &str) -> Option<PathBuf> {
        let inside = Path::new(named).strip_prefix(&self.there).ok()?;
        Some(self.root.components().chain(inside.components()).collect())
    }

    fn text_here(&self, text: &[u8]) -> Vec<u8> {
        moved(text, &self.there, &self.root.to_string_lossy())
    }

    fn lend(&self, folder: &Path, there: &str) -> Result<(), String> {
        self.asks("lend".into());
        std::fs::create_dir(there).map_err(|e| e.to_string())?;
        copy_all(folder, Path::new(there));
        Ok(())
    }

    fn bring(&self, there: &str, folder: &Path) {
        self.asks("bring".into());
        let there = Path::new(there);
        if there.is_dir() {
            copy_all(there, folder);
            std::fs::remove_dir_all(there).unwrap();
        } else if there.is_file() {
            std::fs::copy(there, folder).unwrap();
            std::fs::remove_file(there).unwrap();
        }
    }

    fn copy(&self, there: &str, to: &Path) -> Result<(), String> {
        self.asks(format!("copy {there}"));
        std::fs::copy(there, to)
            .map(drop)
            .map_err(|e| e.to_string())
    }

    fn of_copy(&self, copy: &Path, _: &AtomicBool) -> Result<Arc<dyn Room>, String> {
        if let Some(why) = &self.refuses {
            return Err(why.clone());
        }
        let mut made = self.made.lock().unwrap();
        let beside = PathBuf::from(format!("{}-{}", self.there, made.len()));
        std::fs::create_dir(&beside).map_err(|e| e.to_string())?;
        let twin = Arc::new(Elsewhere::of(copy, &beside));
        made.push(twin.clone());
        Ok(twin)
    }

    fn over(&self) {
        self.asks("over".into());
    }
}

fn copy_all(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap() {
        let from = entry.unwrap().path();
        let to = to.join(from.file_name().unwrap());
        if from.is_dir() {
            std::fs::create_dir_all(&to).unwrap();
            copy_all(&from, &to);
        } else {
            std::fs::copy(from, to).unwrap();
        }
    }
}
