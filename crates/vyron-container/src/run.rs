//! A program of a terminal in the container. Its `docker` is started by the
//! terminal; what it runs there is ended with it.

use crate::description::Variable;
use crate::engine::{Docker, Fault, Inside, twin};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_core::process::{Entered, Room, moved, plain, unmarked};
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
        // The two may not be written the same way on Windows.
        let (inside, root) = (unmarked(folder), unmarked(&self.root));
        for name in inside.strip_prefix(&root).ok()? {
            place.push('/');
            place.push_str(name.to_str()?);
        }
        Some(if place.is_empty() { "/".into() } else { place })
    }

    /// What a program there wrote, the places of the project as they are
    /// here.
    pub fn text_here(&self, text: &str) -> String {
        String::from_utf8_lossy(&Room::text_here(self, text.as_bytes())).into_owned()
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

impl Room for Joined {
    fn name(&self) -> String {
        let id: String = self.inside.id.chars().take(12).collect();
        format!("container {id}")
    }

    fn enter(
        &self,
        command: &str,
        folder: &Path,
        env: &[(OsString, Option<OsString>)],
        mark: &str,
    ) -> Result<Entered, String> {
        let mut inside = self.inside.clone();
        inside.folder = self.there(folder).ok_or_else(|| {
            let folder = folder.display();
            format!("{folder} is not a folder of the container. Nothing was run.")
        })?;
        for (name, value) in env {
            let name = name.to_string_lossy().into_owned();
            inside.shell_env.retain(|v| v.name != name);
            inside.env.retain(|v| v.name != name);
            inside.env.push(Variable {
                name,
                value: value.as_ref().map(|v| v.to_string_lossy().into_owned()),
                // It may be a secret.
                from_here: true,
            });
        }
        let gone = taken_away(&mut inside);
        let mut exec = self.docker.exec(&inside, false, Some(mark));
        // A language server is written to: without it, it hears the end.
        exec.args.insert(1, "-i".into());
        let mut words = vec![exec.program.into_os_string()];
        let shell = ["/bin/sh".to_owned(), "-c".to_owned(), command.to_owned()];
        let rest = exec.args.into_iter().chain(gone).chain(shell);
        words.extend(rest.map(OsString::from));
        let env = exec.env.into_iter();
        let env = env.map(|(name, value)| (name.into(), value.map(Into::into)));
        Ok(Entered {
            words,
            env: env.collect(),
        })
    }

    fn end(&self, mark: &str) {
        // Gone with the container, it needs no end.
        let _ = self.docker.end(&self.inside, mark);
    }

    fn there(&self, path: &Path) -> Option<String> {
        Joined::there(self, path)
    }

    fn here(&self, named: &str) -> Option<PathBuf> {
        if named == self.inside.folder.trim_end_matches('/') {
            return Some(self.root.clone());
        }
        Joined::here(self, named)
    }

    fn text_here(&self, text: &[u8]) -> Vec<u8> {
        let here = plain(&self.root).to_string_lossy().replace('\\', "/");
        moved(text, &self.inside.folder, &here)
    }

    fn lend(&self, folder: &Path, there: &str) -> Result<(), String> {
        let lent = self.docker.lend(&self.inside, folder, there);
        lent.map_err(said)
    }

    fn bring(&self, there: &str, folder: &Path) {
        // What does not come is not read, and the tests say what they said.
        let _ = self.docker.bring(&self.inside.id, there, folder);
    }

    fn copy(&self, there: &str, to: &Path) -> Result<(), String> {
        let copied = self.docker.copy(&self.inside.id, there, to);
        copied.map_err(said)
    }

    fn of_copy(&self, copy: &Path, stop: &AtomicBool) -> Result<Arc<dyn Room>, String> {
        twin::of_copy(self, copy, stop)
    }
}

pub(crate) fn said(fault: Fault) -> String {
    match fault {
        Fault::Silent(why) | Fault::Failed { said: why, .. } => why,
        Fault::NoDocker
        | Fault::Stopped
        | Fault::Tool(..)
        | Fault::Asks(_)
        | Fault::More(_)
        | Fault::Unfit(_) => "Docker is no longer there.".into(),
    }
}

/// Takes out the variables the project takes away, and gives the words that
/// take them away there before a program: this computer can have one of the
/// same name.
fn taken_away(inside: &mut Inside) -> Vec<String> {
    let env = std::mem::take(&mut inside.env);
    let (kept, gone): (Vec<_>, Vec<_>) = env.into_iter().partition(|v| v.value.is_some());
    inside.env = kept;
    let is_name = |n: &String| n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    let gone: Vec<String> = gone.into_iter().map(|v| v.name).filter(is_name).collect();
    if gone.is_empty() {
        return Vec::new();
    }
    let script = format!("unset {}; exec \"$0\" \"$@\"", gone.join(" "));
    vec!["/bin/sh".into(), "-c".into(), script]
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
        let gone = taken_away(&mut inside);
        let exec = self.joined.docker.exec(&inside, true, Some(&self.mark));
        let mut words = exec.args;
        words.extend(gone);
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
            let _ = joined.docker.end(&joined.inside, &mark);
        });
    }
}

#[cfg(test)]
mod tests;
