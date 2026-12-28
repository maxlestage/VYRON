//! The extensions installed: each in its folder, under the folder of
//! extensions, as it was installed; which are turned off, and the
//! fingerprints of each as it was installed, in `state.toml` beside them.
//!
//! An extension whose files no longer match their fingerprints was changed
//! behind the back of VYRON, or put there without being installed: it is
//! turned off and runs no more until it is installed again.

use crate::kept::{self, Found, Held};
use crate::manifest::{MANIFEST, Manifest, ManifestError, Permission};
use crate::sandbox::{Code, Means, Outcome, Reply, Request, RunError, Sandbox};
use crate::service::Talk;
use crate::storage::{self, Drawer};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// The file the extensions turned off are kept in.
const STATE: &str = "state.toml";
/// The README an extension may come with.
const README: &str = "README.md";

/// An extension ready to be installed.
#[derive(Debug, Clone, PartialEq)]
pub struct Package {
    /// What it says of itself.
    pub manifest: Manifest,
    /// Its `extension.toml`, as written.
    pub manifest_text: String,
    /// What it runs: its WebAssembly module, or its program in Rythme.
    pub wasm: Vec<u8>,
    /// Its README, if it has one.
    pub readme: Option<String>,
}

/// Why an extension cannot be installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallError {
    /// The folder has no `extension.toml`.
    NoManifest,
    /// Its `extension.toml` is refused.
    Manifest(ManifestError),
    /// Its module is missing: its name.
    NoModule(String),
    /// Its module cannot run.
    Module(RunError),
    /// It could not be written or removed: why.
    Disk(String),
    /// A newer VYRON wrote what is turned off: nothing was changed.
    Newer,
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InstallError::NoManifest => write!(f, "no {MANIFEST} in this folder"),
            InstallError::Manifest(e) => e.fmt(f),
            InstallError::NoModule(name) => write!(f, "no module {name}"),
            InstallError::Module(e) => e.fmt(f),
            InstallError::Disk(e) => f.write_str(e),
            InstallError::Newer => f.write_str("a newer VYRON wrote the list of the extensions"),
        }
    }
}

impl Package {
    /// An extension from its manifest and its module, checked: that this
    /// VYRON can run it and that its module is one it can run, made for the
    /// version of the interface its manifest says.
    pub fn new(
        sandbox: &Sandbox,
        manifest_text: &str,
        wasm: Vec<u8>,
        readme: Option<String>,
    ) -> Result<Package, InstallError> {
        let package = Package::unchecked(manifest_text, wasm, readme)?;
        sandbox
            .check(&package.wasm, &package.manifest)
            .map_err(InstallError::Module)?;
        Ok(package)
    }

    /// An extension whose manifest alone is checked.
    pub(crate) fn unchecked(
        manifest_text: &str,
        wasm: Vec<u8>,
        readme: Option<String>,
    ) -> Result<Package, InstallError> {
        Ok(Package {
            manifest: Manifest::parse(manifest_text).map_err(InstallError::Manifest)?,
            manifest_text: manifest_text.to_owned(),
            wasm,
            readme,
        })
    }

    /// The extension in a folder: its `extension.toml` and its module
    /// beside it.
    pub fn from_folder(sandbox: &Sandbox, folder: &Path) -> Result<Package, InstallError> {
        let text =
            std::fs::read_to_string(folder.join(MANIFEST)).map_err(|_| InstallError::NoManifest)?;
        let manifest = Manifest::parse(&text).map_err(InstallError::Manifest)?;
        let wasm = std::fs::read(folder.join(&manifest.main))
            .map_err(|_| InstallError::NoModule(manifest.main.clone()))?;
        let readme = std::fs::read_to_string(folder.join(README)).ok();
        Package::new(sandbox, &text, wasm, readme)
    }
}

/// An extension installed.
#[derive(Debug, Clone)]
pub struct Installed {
    /// What it says of itself.
    pub manifest: Manifest,
    /// Its folder.
    pub folder: PathBuf,
    /// Whether it is turned on: its commands are in the palette.
    pub enabled: bool,
    /// Whether its files changed since it was installed, or it was never
    /// installed by VYRON: then it is off, and runs no more.
    pub modified: bool,
    /// Its README, if it has one.
    pub readme: Option<String>,
    /// The size of what it keeps from one command to the next, in bytes, as
    /// last looked at.
    pub kept: u64,
    /// What it runs, once ready: its module is compiled the first time.
    module: Arc<OnceLock<Result<Code, RunError>>>,
    /// The fingerprint of its module, as it was installed.
    fingerprint: String,
}

impl Installed {
    /// What runs its commands, on another thread if need be.
    pub fn runner(&self, sandbox: &Sandbox) -> Runner {
        Runner {
            sandbox: sandbox.clone(),
            manifest: self.manifest.clone(),
            wasm: self.folder.join(&self.manifest.main),
            module: self.module.clone(),
            fingerprint: (!self.modified).then(|| self.fingerprint.clone()),
            drawer: self
                .folder
                .parent()
                .map(|extensions| Drawer::of(extensions, &self.folder, &self.manifest.id)),
            talk: None,
        }
    }
}

/// What runs the commands of an extension.
#[derive(Debug, Clone)]
pub struct Runner {
    sandbox: Sandbox,
    manifest: Manifest,
    wasm: PathBuf,
    module: Arc<OnceLock<Result<Code, RunError>>>,
    /// What its module must hash to; none when it was modified.
    fingerprint: Option<String>,
    /// Where it keeps something.
    drawer: Option<Drawer>,
    /// How it talks to its service.
    talk: Option<Talk>,
}

impl Runner {
    /// The same, with a project open: the name what VYRON keeps of it has.
    /// Without one, it keeps nothing for the project.
    pub fn in_project(mut self, project: Option<String>) -> Runner {
        self.drawer = self.drawer.map(|drawer| drawer.with_project(project));
        self
    }

    /// The same, that may talk to its service, if it has one: the person asked
    /// for its command. Without this, nothing leaves.
    pub fn talking(mut self, talk: Talk) -> Runner {
        self.talk = Some(talk);
        self
    }

    /// Runs a command, in a project or none; compiles the module the first
    /// time.
    pub fn run(&self, project: Option<&Path>, request: Request) -> Result<Outcome, RunError> {
        let (reply, logs) = self.run_logged(project, request);
        reply.map(|reply| Outcome { reply, logs })
    }

    /// Runs a command as [`Runner::run`] does, and gives what it logged
    /// whatever came of it.
    pub fn run_logged(
        &self,
        project: Option<&Path>,
        request: Request,
    ) -> (Result<Reply, RunError>, Vec<String>) {
        let module = self.module.get_or_init(|| {
            let bytes = std::fs::read(&self.wasm)
                .map_err(|e| RunError::Invalid(format!("{}: {e}", self.wasm.display())))?;
            // What runs is what was installed, not what is there now.
            if self.fingerprint.as_deref() != Some(&fingerprint(&bytes)) {
                return Err(RunError::Modified);
            }
            self.sandbox.load(bytes, &self.manifest)
        });
        match module {
            Ok(code) => {
                let means = Means {
                    drawer: self.drawer.clone(),
                    talk: self.talk.clone(),
                };
                self.sandbox
                    .run_code(code, &self.manifest, project, means, request)
            }
            Err(e) => (Err(e.clone()), Vec::new()),
        }
    }

    /// One text that changes with the module and its rights. None when what it
    /// answers may change without it: it reads the project or what it keeps, it
    /// talks to a service, or its files were modified.
    pub fn print(&self) -> Option<String> {
        let may = |permission| self.manifest.may(permission);
        let elsewhere = [
            Permission::ProjectRead,
            Permission::Storage,
            Permission::Service,
        ];
        if elsewhere.into_iter().any(may) {
            return None;
        }
        let module = self.fingerprint.as_ref()?;
        let rights = self.manifest.permissions_sorted();
        let rights: Vec<&str> = rights.into_iter().map(Permission::key).collect();
        let Manifest { id, version, .. } = &self.manifest;
        Some(format!("{id} {version} {module} {}", rights.join(",")))
    }

    /// Whether its files are those that were installed: it runs only then.
    pub fn is_whole(&self) -> bool {
        self.fingerprint.is_some()
    }

    /// The extension it runs.
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }
}

/// What installing did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// It was not there.
    Installed,
    /// Another version was: which.
    Updated(semver::Version),
    /// The same version was.
    Reinstalled,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    disabled: Vec<String>,
    /// The fingerprints of each extension as it was installed.
    installed: BTreeMap<String, Fingerprints>,
    /// What a newer VYRON keeps here, written again as it is.
    #[serde(flatten)]
    rest: toml::Table,
}

impl State {
    /// Turns an extension on or off.
    fn turn(&mut self, id: &str, on: bool) {
        self.disabled.retain(|off| off != id);
        if !on {
            self.disabled.push(id.to_owned());
        }
    }

    /// Keeps the fingerprints of an extension. What a newer VYRON knows of
    /// the one there stays with the same files only: another package is not
    /// given what was agreed for that one.
    fn put(&mut self, id: &str, mut prints: Fingerprints) {
        if let Some(there) = self.installed.remove(id)
            && there.is_of(&prints)
        {
            prints.rest = there.rest;
        }
        self.installed.insert(id.to_owned(), prints);
    }
}

/// The fingerprints of the files of an extension.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Fingerprints {
    manifest: String,
    module: String,
    /// What a newer VYRON keeps here. Nothing is decided on it.
    #[serde(flatten)]
    rest: toml::Table,
}

impl Fingerprints {
    fn of(manifest: &[u8], module: &[u8]) -> Fingerprints {
        Fingerprints {
            manifest: fingerprint(manifest),
            module: fingerprint(module),
            rest: toml::Table::new(),
        }
    }

    /// Whether the files are the same.
    fn is_of(&self, other: &Fingerprints) -> bool {
        self.manifest == other.manifest && self.module == other.module
    }
}

/// The SHA-256 of some bytes, in hexadecimal.
pub fn fingerprint(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The extensions installed.
#[derive(Debug, Clone)]
pub struct Library {
    folder: PathBuf,
    /// The engine they run in.
    pub sandbox: Sandbox,
    /// The extensions, by name.
    pub list: Vec<Installed>,
    /// The folders that hold no extension VYRON can run, and why.
    pub broken: Vec<(String, String)>,
    /// What is turned off was read from the copy of its file, which was
    /// damaged.
    pub from_previous: bool,
    /// The file of what is turned off, when a newer VYRON wrote it: it is not
    /// changed. Read so, every extension is off; noticed later, those that are
    /// on can still be turned off, until VYRON closes.
    pub newer: Option<PathBuf>,
    /// The fingerprints of what was installed.
    installed: BTreeMap<String, Fingerprints>,
}

/// Reads the file of what is turned off.
fn parse(bytes: &[u8]) -> Option<State> {
    toml::from_slice(bytes).ok()
}

impl Library {
    /// The extensions in a folder; none if it does not exist yet.
    pub fn open(folder: &Path) -> Library {
        let mut library = Library {
            folder: folder.to_path_buf(),
            sandbox: Sandbox::new(),
            list: Vec::new(),
            broken: Vec::new(),
            from_previous: false,
            newer: None,
            installed: BTreeMap::new(),
        };
        let file = folder.join(STATE);
        // Another window does not write it while it is read.
        let held = file.exists().then(|| Held::lock(&file));
        let state = match kept::read(&file, parse) {
            Found::Good(state) => state,
            Found::Previous(state) => {
                library.from_previous = true;
                state
            }
            Found::Newer => {
                library.newer = Some(file.clone());
                State::default()
            }
            Found::Missing | Found::Damaged | Found::Unreadable(_) => State::default(),
        };
        drop(held);
        let Ok(entries) = std::fs::read_dir(folder) else {
            return library;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() || path.extension().is_some_and(|e| e == "partial") {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(path.join(MANIFEST));
            let manifest = text
                .as_ref()
                .map_err(|_| InstallError::NoManifest)
                .and_then(|text| Manifest::parse(text).map_err(InstallError::Manifest));
            match manifest {
                Ok(manifest) if manifest.id == name => {
                    let now = Fingerprints::of(
                        text.as_deref().unwrap_or_default().as_bytes(),
                        &std::fs::read(path.join(&manifest.main)).unwrap_or_default(),
                    );
                    let kept = state.installed.get(&manifest.id);
                    let modified = kept.is_none_or(|kept| !kept.is_of(&now));
                    library.list.push(Installed {
                        enabled: !modified && !state.disabled.contains(&manifest.id),
                        modified,
                        readme: std::fs::read_to_string(path.join(README)).ok(),
                        kept: storage::size(folder, &manifest.id),
                        fingerprint: state
                            .installed
                            .get(&manifest.id)
                            .map(|f| f.module.clone())
                            .unwrap_or_default(),
                        manifest,
                        folder: path,
                        module: Arc::default(),
                    });
                }
                Ok(manifest) => library
                    .broken
                    .push((name, format!("its id is {}", manifest.id))),
                Err(e) => library.broken.push((name, e.to_string())),
            }
        }
        library.installed = state.installed;
        library.sort();
        library
    }

    fn sort(&mut self) {
        self.list.sort_by(|a, b| {
            a.manifest
                .name
                .to_lowercase()
                .cmp(&b.manifest.name.to_lowercase())
                .then_with(|| a.manifest.id.cmp(&b.manifest.id))
        });
    }

    /// The folder they are kept in.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// An extension installed, by its id.
    pub fn get(&self, id: &str) -> Option<&Installed> {
        self.list.iter().find(|e| e.manifest.id == id)
    }

    /// Installs an extension, in place of another version of it: written
    /// beside, then put in place, so that a failure leaves the old one.
    pub fn install(&mut self, package: &Package) -> Result<Change, InstallError> {
        self.may_change()?;
        let id = &package.manifest.id;
        let disk = |e: std::io::Error| InstallError::Disk(e.to_string());
        let partial = self.folder.join(format!("{id}.partial"));
        let _ = std::fs::remove_dir_all(&partial);
        std::fs::create_dir_all(&partial).map_err(disk)?;
        let written = (|| {
            std::fs::write(partial.join(MANIFEST), &package.manifest_text)?;
            std::fs::write(partial.join(&package.manifest.main), &package.wasm)?;
            if let Some(readme) = &package.readme {
                std::fs::write(partial.join(README), readme)?;
            }
            Ok(())
        })();
        if let Err(e) = written {
            let _ = std::fs::remove_dir_all(&partial);
            return Err(disk(e));
        }
        // What another of this name kept, removed without VYRON, is not for it.
        if self.get(id).is_none() && !self.broken.iter().any(|(name, _)| name == id) {
            storage::erase(&self.folder, id).map_err(disk)?;
        }
        let folder = self.folder.join(id);
        let change = match self.get(id) {
            None => Change::Installed,
            Some(old) if old.manifest.version == package.manifest.version => Change::Reinstalled,
            Some(old) => Change::Updated(old.manifest.version.clone()),
        };
        if folder.exists() {
            std::fs::remove_dir_all(&folder).map_err(disk)?;
        }
        std::fs::rename(&partial, &folder).map_err(disk)?;
        // What was turned off stays off; what was modified is put back on.
        let enabled = self.get(id).is_none_or(|e| e.enabled || e.modified);
        let prints = Fingerprints::of(package.manifest_text.as_bytes(), &package.wasm);
        self.list.retain(|e| &e.manifest.id != id);
        self.list.push(Installed {
            manifest: package.manifest.clone(),
            folder,
            enabled,
            modified: false,
            readme: package.readme.clone(),
            kept: storage::size(&self.folder, id),
            module: Arc::default(),
            fingerprint: prints.module.clone(),
        });
        self.installed.insert(id.clone(), prints.clone());
        self.broken.retain(|(name, _)| name != id);
        self.sort();
        self.save_state(|state| {
            state.put(id, prints);
            state.turn(id, enabled);
        })?;
        Ok(change)
    }

    /// Looks again at the size of what an extension keeps: it ran.
    pub fn look_at_kept(&mut self, id: &str) {
        if let Some(e) = self.list.iter_mut().find(|e| e.manifest.id == id) {
            e.kept = storage::size(&self.folder, id);
        }
    }

    /// Erases what an extension keeps.
    pub fn erase_kept(&mut self, id: &str) -> Result<(), InstallError> {
        let erased = storage::erase(&self.folder, id);
        self.look_at_kept(id);
        erased.map_err(|e| InstallError::Disk(e.to_string()))
    }

    /// Removes an extension, its folder with it and all it kept.
    pub fn uninstall(&mut self, id: &str) -> Result<(), InstallError> {
        self.may_change()?;
        let Some(at) = self.list.iter().position(|e| e.manifest.id == id) else {
            return Ok(());
        };
        std::fs::remove_dir_all(&self.list[at].folder)
            .map_err(|e| InstallError::Disk(e.to_string()))?;
        let erased = storage::erase(&self.folder, id);
        self.list.remove(at);
        self.installed.remove(id);
        self.save_state(|state| {
            state.installed.remove(id);
            state.turn(id, true);
        })?;
        erased.map_err(|e| InstallError::Disk(e.to_string()))
    }

    /// Turns an extension on or off; one that was modified stays off.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<(), InstallError> {
        let may = self.may_change();
        // One can always be stopped here, whatever the file says.
        if (may.is_ok() || !enabled)
            && let Some(e) = self.list.iter_mut().find(|e| e.manifest.id == id)
        {
            e.enabled = enabled && !e.modified;
        }
        may?;
        let on = self.get(id).is_none_or(|e| e.enabled);
        self.save_state(|state| state.turn(id, on))
    }

    /// Whether what is turned off can be written: asked before the files of an
    /// extension change, for a newer VYRON may have passed since.
    fn may_change(&mut self) -> Result<(), InstallError> {
        let file = self.folder.join(STATE);
        self.newer = kept::is_newer(&file).then_some(file);
        match self.newer {
            Some(_) => Err(InstallError::Newer),
            None => Ok(()),
        }
    }

    /// Writes what is turned off and what was installed, with a change made
    /// to the file as it is now: another window may have turned one off
    /// since. What is off here stays off there.
    fn save_state(&self, change: impl FnOnce(&mut State)) -> Result<(), InstallError> {
        let disk = |e: std::io::Error| InstallError::Disk(e.to_string());
        std::fs::create_dir_all(&self.folder).map_err(disk)?;
        let file = self.folder.join(STATE);
        // Worth keeping even if another window is stuck.
        let _held = Held::lock(&file);
        let mut state = match kept::read(&file, parse) {
            Found::Good(state) | Found::Previous(state) => state,
            Found::Unreadable(e) => return Err(disk(e)),
            Found::Newer => return Err(InstallError::Newer),
            Found::Missing | Found::Damaged => State {
                disabled: Vec::new(),
                installed: self.installed.clone(),
                rest: toml::Table::new(),
            },
        };
        for off in self.list.iter().filter(|e| !e.enabled) {
            state.turn(&off.manifest.id, false);
        }
        change(&mut state);
        let text = toml::to_string(&state).map_err(|e| InstallError::Disk(e.to_string()))?;
        kept::write(&file, text.as_bytes()).map_err(disk)
    }
}
