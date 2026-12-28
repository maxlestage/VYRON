//! A program of a terminal in the container. Its `docker` is started by the
//! terminal; what it runs there is ended with it.

use crate::engine::{Docker, Inside};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_platform_core::TaskId;

/// The container of a project that runs, for all that use it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Joined {
    /// Who runs it.
    pub docker: Docker,
    /// How commands run in it.
    pub inside: Inside,
    /// The name of the container.
    pub name: String,
    /// The folder of the project here.
    pub root: PathBuf,
}

impl Joined {
    /// Where a folder of the project is there; none for one that is not of
    /// the project.
    pub fn there(&self, folder: &Path) -> Option<String> {
        let mut place = self.inside.folder.trim_end_matches('/').to_owned();
        for name in folder.strip_prefix(&self.root).ok()? {
            place.push('/');
            place.push_str(name.to_str()?);
        }
        Some(if place.is_empty() { "/".into() } else { place })
    }

    /// What a program there wrote, the places of the project as they are
    /// here.
    pub fn text_here(&self, text: &str) -> String {
        let there = format!("{}/", self.inside.folder.trim_end_matches('/'));
        if there.len() == 1 {
            return text.to_owned();
        }
        let here = format!("{}/", self.root.display());
        text.replace(&there, &here)
    }

    /// Where a file named there is here; none for one that is not of the
    /// project.
    pub fn here(&self, named: &str) -> Option<PathBuf> {
        let folder = self.inside.folder.trim_end_matches('/');
        let rest = named.strip_prefix(folder)?.strip_prefix('/')?;
        let mut path = self.root.clone();
        for name in rest.split('/').filter(|n| !n.is_empty() && *n != ".") {
            // A name of there can be a way out here.
            if name == ".." || name.contains(['\\', ':']) {
                return None;
            }
            path.push(name);
        }
        Some(path)
    }
}

/// One program of a terminal there.
#[derive(Debug)]
pub struct Run {
    joined: Arc<Joined>,
    folder: String,
    mark: String,
    began: AtomicBool,
}

impl Run {
    /// One in this folder of the project; none for a folder that is not
    /// there.
    pub fn new(joined: Arc<Joined>, folder: &Path) -> Option<Run> {
        Some(Run {
            folder: joined.there(folder)?,
            mark: TaskId::random().ok()?.to_string(),
            joined,
            began: AtomicBool::new(false),
        })
    }

    /// Another one, in the same folder.
    pub fn again(&self) -> Option<Run> {
        Some(Run {
            joined: self.joined.clone(),
            folder: self.folder.clone(),
            mark: TaskId::random().ok()?.to_string(),
            began: AtomicBool::new(false),
        })
    }

    /// Where it runs.
    pub fn of(&self) -> &Joined {
        &self.joined
    }

    /// The program to start here, its arguments and its variables, for this
    /// one to run there.
    pub fn start(
        &self,
        program: &str,
        args: &[String],
    ) -> (String, Vec<String>, Vec<(String, String)>) {
        let mut inside = self.joined.inside.clone();
        inside.folder.clone_from(&self.folder);
        // What the project takes away is taken away there: this computer can
        // have a variable of the same name.
        let (kept, gone) = inside.env.into_iter().partition(|v| v.value.is_some());
        inside.env = kept;
        let gone: Vec<String> = gone.into_iter().map(|v| v.name).collect();
        let exec = self.joined.docker.exec(&inside, true, Some(&self.mark));
        let mut words = exec.args;
        let is_name = |n: &String| n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        let gone: Vec<String> = gone.into_iter().filter(is_name).collect();
        if !gone.is_empty() {
            let script = format!("unset {}; exec \"$0\" \"$@\"", gone.join(" "));
            words.extend(["/bin/sh".into(), "-c".into(), script]);
        }
        words.push(program.to_owned());
        words.extend(args.iter().cloned());
        let env = exec.env.into_iter();
        let env = env.filter_map(|(name, value)| Some((name, value?)));
        let docker = exec.program.to_string_lossy().into_owned();
        (docker, words, env.collect())
    }

    /// It was started.
    pub fn began(&self) {
        self.began.store(true, Ordering::Relaxed);
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        if !*self.began.get_mut() {
            return;
        }
        let (joined, mark) = (self.joined.clone(), std::mem::take(&mut self.mark));
        // Docker takes a moment to answer. As VYRON closes, this thread ends
        // with it: the container is then stopped whole.
        let ending = std::thread::Builder::new().name("vyron-container-end".into());
        let _ = ending.spawn(move || {
            let _ = joined.docker.end(&joined.inside.id, &mark);
        });
    }
}

#[cfg(test)]
mod tests;
