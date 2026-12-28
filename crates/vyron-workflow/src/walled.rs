//! A step behind a wall: it reads the project, but for its private files, and
//! writes only in the folders the file names.

use crate::file::{Inside, Step};
use crate::print::Files;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_core::paths::real;
use vyron_core::process;
use vyron_filesystem::is_private;
use vyron_platform_core::TaskId;
use vyron_sandbox::{Network, Person, Project, Wall};
use vyron_security::secrets::mask_text;

/// Folders that hold the keys of a person, whatever their files are called.
const OF_KEYS: [&str; 5] = [".aws", ".docker", ".gnupg", ".kube", ".ssh"];

/// The largest file of settings of Git that is read: a longer one is hidden.
const LARGEST: u64 = 256 * 1024;

/// How the command of a step starts.
pub(crate) struct Start {
    /// What starts it, before the shell.
    pub(crate) through: Vec<OsString>,
    /// The variables that change for it.
    pub(crate) env: Vec<(OsString, Option<OsString>)>,
    /// What it keeps aside: it goes away with this.
    _own: Own,
}

/// The home and the temporary folder of a step.
struct Own(PathBuf);

impl Drop for Own {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Puts a wall around a step, by this program of VYRON. None when it is asked
/// to stop meanwhile.
pub(crate) fn start(
    step: &Step,
    inside: &Inside,
    root: &Path,
    vyron: &Path,
    stop: &AtomicBool,
) -> io::Result<Option<Start>> {
    let root = root.canonicalize()?;
    let writes = inside.writes.iter().map(|name| made(&root, name));
    let writes: Vec<PathBuf> = writes.collect::<io::Result<_>>()?;
    let mut look = Look {
        root: &root,
        writes: &writes,
        named: &step.files,
        stop,
        hides: Vec::new(),
    };
    if !look.goes_in(&root)? {
        return Ok(None);
    }
    let hides = look.hides;
    let own = std::env::temp_dir().canonicalize()?;
    let own = Own(own.join(format!("vyron-step-{}", TaskId::random()?)));
    for folder in ["home", "tmp"] {
        private_folder(&own.0.join(folder))?;
    }
    let home = std::env::home_dir().filter(|home| home.is_absolute());
    let home = home.ok_or_else(|| io::Error::other("the folder of the person is not known"))?;
    // The same folders of programs as the command will have.
    let var = |name: &str| match name {
        "PATH" => process::wide_path().or_else(|| std::env::var_os("PATH")),
        name => std::env::var_os(name),
    };
    let person = Person {
        home: &home,
        var: &var,
    };
    let network = match inside.internet {
        true => Network::Computer,
        false => Network::Own,
    };
    let project = Project {
        root: &root,
        writes,
        hides,
        variables: std::env::vars_os().map(|(name, _)| name).collect(),
    };
    let wall = Wall::in_project(project, &own.0, &person, network)?;
    Ok(Some(Start {
        through: wall.before(vyron),
        env: wall.env().to_vec(),
        _own: own,
    }))
}

/// A folder of the project to write in, made when it is not there. Never
/// through a link: the project would choose what to open on the computer.
fn made(root: &Path, name: &str) -> io::Result<PathBuf> {
    let mut path = root.to_path_buf();
    for part in name.split('/').filter(|part| !matches!(*part, "" | ".")) {
        path.push(part);
        match std::fs::symlink_metadata(&path) {
            Ok(there) if there.is_dir() => {}
            Ok(_) => {
                let why = format!("{} is not a folder of the project", path.display());
                return Err(io::Error::other(why));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => match std::fs::create_dir(&path) {
                // Another step made it at the same time.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                made => made?,
            },
            Err(e) => return Err(e),
        }
    }
    // The name the system gives it: some do not tell capitals apart.
    real(&path)
        .starts_with(root)
        .then(|| real(&path))
        .ok_or_else(|| io::Error::other(format!("{} is out of the project", path.display())))
}

fn private_folder(folder: &Path) -> io::Result<()> {
    let mut make = std::fs::DirBuilder::new();
    make.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    make.create(folder)
}

/// Looks for what is private in the project.
struct Look<'a> {
    root: &'a Path,
    /// What is there is its own.
    writes: &'a [PathBuf],
    /// The private file it reads all the same is named there, whole.
    named: &'a Files,
    stop: &'a AtomicBool,
    hides: Vec<PathBuf>,
}

impl Look<'_> {
    /// False when it is asked to stop.
    fn goes_in(&mut self, folder: &Path) -> io::Result<bool> {
        for entry in std::fs::read_dir(folder)? {
            if self.stop.load(Ordering::Relaxed) {
                return Ok(false);
            }
            let entry = entry?;
            let (path, kind) = (entry.path(), entry.file_type()?);
            if self.writes.contains(&path) {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if kind.is_dir() && !OF_KEYS.contains(&&*name) {
                if !self.goes_in(&path)? {
                    return Ok(false);
                }
            } else if (kind.is_dir() || is_private(&name) || self.leads_to_a_key(&path, &name))
                && !self.is_named(&path)
            {
                self.hides.push(path);
            }
        }
        Ok(true)
    }

    /// Whether these are settings of Git with a password in the address of a
    /// server, or in what is said to it.
    fn leads_to_a_key(&self, path: &Path, name: &str) -> bool {
        let of_git = |path: &Path| path.components().any(|part| part.as_os_str() == ".git");
        if !matches!(name, "config" | "config.worktree") || !of_git(path) {
            return false;
        }
        let short = std::fs::metadata(path).is_ok_and(|meta| meta.len() <= LARGEST);
        let text = std::fs::read_to_string(path).ok().filter(|_| short);
        text.is_none_or(|text| {
            let low = text.to_lowercase();
            low.contains("extraheader") || low.contains("password") || mask_text(&text) != text
        })
    }

    fn is_named(&self, path: &Path) -> bool {
        let inside = path.strip_prefix(self.root).ok().and_then(Path::to_str);
        let inside = inside.map(|path| path.replace('\\', "/"));
        inside.is_some_and(|path| self.named.written().contains(&path))
    }
}
