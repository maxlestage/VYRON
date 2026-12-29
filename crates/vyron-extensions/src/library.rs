//! The extensions installed: each in its folder, under the folder of
//! extensions, as it was installed; which are turned off, and the
//! fingerprints of each as it was installed, in `state.toml` beside them.
//!
//! An extension whose files no longer match their fingerprints was changed
//! behind the back of VYRON, or put there without being installed: it is
//! turned off and runs no more until it is installed again.

use crate::kept::{self, Found, Held};
use crate::manifest::{MANIFEST, Manifest, ManifestError, Moment, Permission};
use crate::needs::{self, Unmet};
use crate::sandbox::{Code, Means, Outcome, Ran, Reply, Request, RunError, Sandbox};
use crate::service::Talk;
use crate::signature::{self, BadSignature, SIGNATURE, Signer};
use crate::storage::{self, Drawer};
use crate::used::{self, Ledger, Uses};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use vyron_filesystem::Exclude;

/// The file the extensions turned off are kept in.
const STATE: &str = "state.toml";
/// The README an extension may come with.
const README: &str = "README.md";
/// What the names of the folders beside that of an extension end with, while
/// it changes: the new version being written, then the one before, until the
/// new one is in its place and known. No id has a `+`.
const NEW: &str = "+new";
const BEFORE: &str = "+before";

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
    /// Its `extension.sig`, as written, if it is signed.
    pub signature: Option<String>,
    /// Who answers for it.
    pub signer: Signer,
    /// Whether VYRON has it in the catalog it signs, whoever signed it.
    pub vouched: bool,
    /// The address of the catalog it was brought from, when the person added
    /// it.
    pub from: Option<String>,
}

/// The files of an extension, before anything is made of them.
#[derive(Debug, Clone, Default)]
pub(crate) struct Files {
    /// Its `extension.toml`.
    pub manifest: String,
    /// The name of what it runs, and what it is.
    pub main: (String, Vec<u8>),
    /// Its README, if it has one.
    pub readme: Option<Vec<u8>>,
    /// Its `extension.sig`, if it has one.
    pub signature: Option<String>,
}

impl Files {
    /// The files of the extension in a folder.
    pub(crate) fn of_folder(folder: &Path) -> Result<Files, InstallError> {
        let manifest =
            std::fs::read_to_string(folder.join(MANIFEST)).map_err(|_| InstallError::NoManifest)?;
        let parsed = Manifest::parse(&manifest).map_err(InstallError::Manifest)?;
        let (runs, name) = (parsed.runs(), parsed.main);
        // One that only brings themes has an empty module.
        let main = match std::fs::read(folder.join(&name)) {
            Ok(main) => main,
            Err(_) if !runs => Vec::new(),
            Err(_) => return Err(InstallError::NoModule(name)),
        };
        // One there that cannot be read is not one that is not there.
        let signature = match std::fs::read_to_string(folder.join(SIGNATURE)) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(BadSignature::Unreadable(e.to_string()).into()),
        };
        Ok(Files {
            manifest,
            main: (name, main),
            readme: std::fs::read(folder.join(README)).ok(),
            signature,
        })
    }

    /// Those that are signed, by their names.
    pub(crate) fn list(&self) -> Vec<(&str, &[u8])> {
        let (name, main) = &self.main;
        let mut list: Vec<(&str, &[u8])> = vec![
            (MANIFEST, self.manifest.as_bytes()),
            (name.as_str(), main.as_slice()),
        ];
        list.extend(self.readme.as_deref().map(|readme| (README, readme)));
        list
    }

    /// The same, without its signature.
    pub(crate) fn unsigned(mut self) -> Files {
        self.signature = None;
        self
    }

    /// The extension, checked, with the one who signed it.
    pub(crate) fn into_package(self, sandbox: &Sandbox) -> Result<Package, InstallError> {
        // Whose it is comes first: what changed on the way is not looked at.
        let signer = match &self.signature {
            Some(text) => signature::check(text, &self.list())?,
            None => Signer::Nobody,
        };
        let readme = self.readme.as_deref().map(String::from_utf8_lossy);
        let readme = readme.map(std::borrow::Cow::into_owned);
        let mut package = Package::new(sandbox, &self.manifest, self.main.1, readme)?;
        package.signature = self.signature;
        package.signer = signer;
        Ok(package)
    }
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
    /// Its signature is not one, or not that of its files: why.
    Signature(BadSignature),
    /// The one there is answered for by another: who, and who for this one.
    Another {
        /// Who answers for the one installed.
        there: Signer,
        /// Who answers for the one refused.
        new: Signer,
    },
    /// Something it needs of the others is missing: what.
    Needs(Vec<Unmet>),
}

impl From<BadSignature> for InstallError {
    fn from(why: BadSignature) -> InstallError {
        InstallError::Signature(why)
    }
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
            InstallError::Signature(why) => why.fmt(f),
            InstallError::Another { .. } => {
                f.write_str("it is not from the one who made the version installed")
            }
            InstallError::Needs(list) => {
                let list: Vec<String> = list.iter().map(Unmet::to_string).collect();
                f.write_str(&list.join("; "))
            }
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
        match package.manifest.runs() {
            true => sandbox
                .check(&package.wasm, &package.manifest)
                .map_err(InstallError::Module)?,
            // What nothing would ever run is not installed.
            false if !package.wasm.is_empty() => {
                return Err(InstallError::Manifest(ManifestError::BadCommands));
            }
            false => {}
        }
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
            signature: None,
            signer: Signer::Nobody,
            vouched: false,
            from: None,
        })
    }

    /// The same, that VYRON answers for: it comes with it, or is in the
    /// catalog it signs. Its author still is the one who signed it.
    pub(crate) fn vouched(mut self) -> Package {
        self.vouched = true;
        if self.signer == Signer::Nobody {
            self.signer = Signer::Vyron;
        }
        self
    }

    /// The extension in a folder: its `extension.toml` and its module
    /// beside it.
    pub fn from_folder(sandbox: &Sandbox, folder: &Path) -> Result<Package, InstallError> {
        Files::of_folder(folder)?.into_package(sandbox)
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
    /// What it did with its permissions, as last looked at.
    pub used: Uses,
    /// Who answers for it, as when it was installed.
    pub signer: Signer,
    /// The address of the catalog it was brought from, when the person added
    /// it: newer versions come from there.
    pub from: Option<String>,
    /// What it runs, once ready: its module is compiled the first time.
    module: Arc<OnceLock<Result<Code, RunError>>>,
    /// The fingerprint of its module, as it was installed.
    fingerprint: String,
}

impl Installed {
    /// Looks at what it keeps and what it did, under the folder of them all.
    fn look(&mut self, extensions: &Path) {
        self.kept = storage::size(extensions, &self.manifest.id);
        self.used = used::read(extensions, &self.manifest.id);
    }

    /// Whether a package may take its place: it is of the same author, or
    /// VYRON answers for it as it does for this one.
    pub fn may_become(&self, package: &Package) -> bool {
        package.signer.may_replace(package.vouched, &self.signer)
    }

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
            looks: false,
            exclude: usually_left_out(),
            alone: None,
            ledger: self.folder.parent().map(|extensions| {
                let id = &self.manifest.id;
                Arc::new(Ledger::of(extensions, &self.folder, id))
            }),
        }
    }
}

/// What the settings leave out of the files when a person changed nothing.
fn usually_left_out() -> Exclude {
    Exclude::new(&vyron_settings::Settings::default().files.exclude)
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
    /// Whether it only looks: what it would change is not changed.
    looks: bool,
    /// What the list of the files of the project leaves out.
    exclude: Exclude,
    /// What made it run, when nobody asked for it.
    alone: Option<Moment>,
    /// Where what it does is counted.
    ledger: Option<Arc<Ledger>>,
}

impl Runner {
    /// What runs the commands of an extension that is not installed, from its
    /// own folder; what it keeps goes under `scratch`.
    pub(crate) fn to_try(
        sandbox: &Sandbox,
        folder: &Path,
        package: &Package,
        scratch: &Path,
    ) -> Runner {
        let id = &package.manifest.id;
        let extensions = scratch.join("extensions");
        Runner {
            sandbox: sandbox.clone(),
            manifest: package.manifest.clone(),
            wasm: folder.join(&package.manifest.main),
            module: Arc::default(),
            fingerprint: Some(fingerprint(&package.wasm)),
            drawer: Some(Drawer::of(&extensions, folder, id)),
            talk: None,
            looks: false,
            exclude: usually_left_out(),
            alone: None,
            ledger: None,
        }
    }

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

    /// The same, that is not told of these files of the project: those the
    /// person left out in the settings.
    pub fn leaving_out(mut self, exclude: Exclude) -> Runner {
        self.exclude = exclude;
        self
    }

    /// The same, that only looks: whoever runs it does not write what it
    /// answers, nor shows its panel.
    pub fn looking(mut self) -> Runner {
        self.looks = true;
        self
    }

    /// The same, for a command that runs by itself: what made it run.
    pub fn alone(mut self, moment: Moment) -> Runner {
        self.alone = Some(moment);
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
        let mut ran = match module {
            Ok(code) => {
                let means = Means {
                    drawer: self.drawer.clone(),
                    talk: self.talk.clone(),
                    looks: self.looks,
                    exclude: self.exclude.clone(),
                };
                let document = request.path.clone().unwrap_or_default();
                let ran_alone = |ran: &Ran| ran.reply != Err(RunError::Secret);
                let mut ran =
                    (self.sandbox).run_code(code, &self.manifest, project, means, request);
                if let Some(moment) = self.alone.filter(|_| ran_alone(&ran)) {
                    ran.uses.did(moment.permission(), &document);
                }
                ran
            }
            Err(e) => Ran::failed(e.clone()),
        };
        if let Some(ledger) = &self.ledger {
            ledger.add(std::mem::take(&mut ran.uses));
        }
        (ran.reply, ran.logs)
    }

    /// One text that changes with the module and its rights. None when what it
    /// answers may change without it: it reads the project or what it keeps, it
    /// talks to a service, it draws by chance, or its files were modified.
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
        if std::fs::read(&self.wasm).is_ok_and(|bytes| crate::go::draws(&bytes)) {
            return None;
        }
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
    /// Who answers for it: the public key of its author, or `vyron`. None when
    /// nobody does, or when it was installed before VYRON looked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    signer: Option<String>,
    /// The address of the catalog it was brought from, when the person added
    /// it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<String>,
    /// What a newer VYRON keeps here. Nothing is decided on it.
    #[serde(flatten)]
    rest: toml::Table,
}

impl Fingerprints {
    fn of(manifest: &[u8], module: &[u8]) -> Fingerprints {
        Fingerprints {
            manifest: fingerprint(manifest),
            module: fingerprint(module),
            signer: None,
            from: None,
            rest: toml::Table::new(),
        }
    }

    /// Those of the extension in a folder, if there is one.
    fn in_folder(folder: &Path) -> Option<Fingerprints> {
        let text = std::fs::read_to_string(folder.join(MANIFEST)).ok()?;
        let manifest = Manifest::parse(&text).ok()?;
        let main = std::fs::read(folder.join(&manifest.main)).ok()?;
        Some(Fingerprints::of(text.as_bytes(), &main))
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

/// Ends what VYRON was doing when it stopped in the middle of an update: the
/// version that is known is the one in place, the other goes. Returns those it
/// could not put back, and why.
fn put_back(folder: &Path, installed: &BTreeMap<String, Fingerprints>) -> Vec<(String, String)> {
    let mut left = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let (before, name) = (entry.path(), entry.file_name());
        let Some(id) = name.to_str().and_then(|name| name.strip_suffix(BEFORE)) else {
            continue;
        };
        let place = folder.join(id);
        let known = |dir: &Path| {
            let there = Fingerprints::in_folder(dir);
            there.is_some_and(|there| installed.get(id).is_some_and(|kept| kept.is_of(&there)))
        };
        if known(&place) || (place.exists() && !known(&before)) {
            let _ = std::fs::remove_dir_all(&before);
            continue;
        }
        let _ = std::fs::remove_dir_all(&place);
        if let Err(e) = kept::rename(&before, &place) {
            left.push((id.to_owned(), e.to_string()));
        }
    }
    left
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
        // Without the lock, another window is at it.
        if library.newer.is_none() && held.as_ref().is_none_or(Option::is_some) {
            library.broken = put_back(folder, &state.installed);
        }
        drop(held);
        let Ok(entries) = std::fs::read_dir(folder) else {
            return library;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if !path.is_dir() || name.ends_with(NEW) || name.ends_with(BEFORE) {
                continue;
            }
            let text = std::fs::read_to_string(path.join(MANIFEST));
            let manifest = text
                .as_ref()
                .map_err(|_| InstallError::NoManifest)
                .and_then(|text| Manifest::parse(text).map_err(InstallError::Manifest));
            match manifest {
                Ok(manifest) if manifest.id == name => {
                    let text = text.as_deref().unwrap_or_default();
                    let main = std::fs::read(path.join(&manifest.main)).unwrap_or_default();
                    let now = Fingerprints::of(text.as_bytes(), &main);
                    let kept = state.installed.get(&manifest.id);
                    let modified = kept.is_none_or(|kept| !kept.is_of(&now));
                    let from = kept.and_then(|kept| kept.from.clone());
                    let signer = match Signer::from_kept(kept.and_then(|k| k.signer.as_deref())) {
                        Signer::Nobody if crate::catalog::has(text, &main) => Signer::Vyron,
                        signer => signer,
                    };
                    library.list.push(Installed {
                        enabled: !modified && !state.disabled.contains(&manifest.id),
                        modified,
                        readme: std::fs::read_to_string(path.join(README)).ok(),
                        kept: storage::size(folder, &manifest.id),
                        used: used::read(folder, &manifest.id),
                        signer,
                        from,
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
                // Half written by a VYRON that called it so.
                Ok(manifest) if name.strip_suffix(".partial") == Some(&manifest.id) => {}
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

    /// Installs an extension, in place of another version of it. Written
    /// beside, then put in place: whatever fails, and whenever VYRON stops,
    /// the one before is there, whole, with what it keeps.
    pub fn install(&mut self, package: &Package) -> Result<Change, InstallError> {
        self.may_change()?;
        self.may_install(package)?;
        let unmet = self.unmet(&package.manifest, &[]);
        if !unmet.is_empty() {
            return Err(InstallError::Needs(unmet));
        }
        let id = &package.manifest.id;
        let disk = |e: std::io::Error| InstallError::Disk(e.to_string());
        let partial = self.folder.join(format!("{id}{NEW}"));
        let _ = std::fs::remove_dir_all(&partial);
        std::fs::create_dir_all(&partial).map_err(disk)?;
        let written = (|| {
            std::fs::write(partial.join(MANIFEST), &package.manifest_text)?;
            std::fs::write(partial.join(&package.manifest.main), &package.wasm)?;
            if let Some(readme) = &package.readme {
                std::fs::write(partial.join(README), readme)?;
            }
            if let Some(signature) = &package.signature {
                std::fs::write(partial.join(SIGNATURE), signature)?;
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
            used::erase(&self.folder, id).map_err(disk)?;
        }
        let folder = self.folder.join(id);
        let change = match self.get(id) {
            None => Change::Installed,
            Some(old) if old.manifest.version == package.manifest.version => Change::Reinstalled,
            Some(old) => Change::Updated(old.manifest.version.clone()),
        };
        // What was turned off stays off; what was modified is put back on.
        let enabled = self.get(id).is_none_or(|e| e.enabled || e.modified);
        let mut prints = Fingerprints::of(package.manifest_text.as_bytes(), &package.wasm);
        prints.signer = package.signer.kept();
        prints.from = package.from.clone();
        let before = self.folder.join(format!("{id}{BEFORE}"));
        // No other window opens this folder meanwhile.
        let held = Held::lock(&self.folder.join(STATE));
        let mut moved = false;
        let there = folder.exists();
        let placed = (|| {
            if there {
                let _ = std::fs::remove_dir_all(&before);
                kept::rename(&folder, &before).map_err(disk)?;
                moved = true;
            }
            kept::rename(&partial, &folder).map_err(disk)?;
            self.write_state(|state| {
                state.put(id, prints.clone());
                state.turn(id, enabled);
            })
        })();
        if let Err(e) = placed {
            if moved || !there {
                let _ = std::fs::remove_dir_all(&folder);
            }
            if moved {
                let _ = kept::rename(&before, &folder);
            }
            let _ = std::fs::remove_dir_all(&partial);
            return Err(e);
        }
        let _ = std::fs::remove_dir_all(&before);
        drop(held);
        self.list.retain(|e| &e.manifest.id != id);
        self.list.push(Installed {
            manifest: package.manifest.clone(),
            folder,
            enabled,
            modified: false,
            readme: package.readme.clone(),
            kept: storage::size(&self.folder, id),
            used: used::read(&self.folder, id),
            signer: package.signer.clone(),
            from: package.from.clone(),
            module: Arc::default(),
            fingerprint: prints.module.clone(),
        });
        self.installed.insert(id.clone(), prints);
        self.broken.retain(|(name, _)| name != id);
        self.sort();
        Ok(change)
    }

    /// Whether an extension may be installed: one that is there is replaced
    /// only by one of whoever made it.
    pub fn may_install(&self, package: &Package) -> Result<(), InstallError> {
        let id = &package.manifest.id;
        // One removed is forgotten: whoever has the name next is another.
        if !self.folder.join(id).exists() {
            return Ok(());
        }
        // Another window may have installed it since.
        let state = match kept::read(&self.folder.join(STATE), parse) {
            Found::Good(state) | Found::Previous(state) => state.installed,
            _ => BTreeMap::new(),
        };
        let kept = state.get(id).or_else(|| self.installed.get(id));
        let there = match Signer::from_kept(kept.and_then(|k| k.signer.as_deref())) {
            Signer::Nobody => self.get(id).map(|e| e.signer.clone()).unwrap_or_default(),
            signer => signer,
        };
        if package.signer.may_replace(package.vouched, &there) {
            return Ok(());
        }
        Err(InstallError::Another {
            there,
            new: package.signer.clone(),
        })
    }

    /// What an extension misses of the others; `offered` are those that can be
    /// installed, to know what they would need.
    pub fn unmet(&self, manifest: &Manifest, offered: &[&Manifest]) -> Vec<Unmet> {
        needs::unmet(manifest, &self.list, offered)
    }

    /// The extensions that need this one, turned on or not.
    pub fn needed_by(&self, id: &str) -> impl Iterator<Item = &Installed> {
        self.list
            .iter()
            .filter(move |e| e.manifest.needs.contains_key(id))
    }

    /// Looks again at the size of what an extension keeps and at what it did
    /// with its permissions: it ran.
    pub fn look_at_kept(&mut self, id: &str) {
        for e in self.list.iter_mut().filter(|e| e.manifest.id == id) {
            e.look(&self.folder);
        }
    }

    /// Looks again at each of them, as [`Library::look_at_kept`] does.
    pub fn look_at_all(&mut self) {
        for e in &mut self.list {
            e.look(&self.folder);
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
        let erased = storage::erase(&self.folder, id).and(used::erase(&self.folder, id));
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
        // Worth keeping even if another window is stuck.
        let _held = Held::lock(&self.folder.join(STATE));
        self.write_state(change)
    }

    /// [`Library::save_state`], by who has the lock.
    fn write_state(&self, change: impl FnOnce(&mut State)) -> Result<(), InstallError> {
        let disk = |e: std::io::Error| InstallError::Disk(e.to_string());
        let file = self.folder.join(STATE);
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
