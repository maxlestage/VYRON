//! Giving a package of the project to others: what would leave is made ready
//! and shown first, then the tool of the language sends it, with the account
//! the person has there. VYRON sees neither their password nor their key.
//!
//! For npm and Python, what is sent is the very archive that was shown. Cargo
//! packs again when it sends, but refuses files that Git does not have.

mod archive;

use crate::aside::Aside;
use crate::next_version::is_apart;
use crate::observatory::shown;
use std::ffi::OsString;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use vyron_core::paths::real;
use vyron_core::process::{self, Ended, Order, Outputs, Step};
use vyron_core::python;
use vyron_core::script::quote;
pub use vyron_deps::packages::{Package, Registry};
use vyron_deps::packages::{in_a_file, packages};
use vyron_filesystem::is_private;
use vyron_filesystem::made_of::Manager;
use vyron_platform_core::TaskId;

/// The longest a package takes to be ready: it may be compiled first.
const LIMIT: Duration = Duration::from_secs(30 * 60);

/// The lines kept to tell why it is not ready.
const LAST: usize = 8;

/// The lines kept of what a tool says.
const MOST: usize = 200_000;

/// The largest file looked into for a secret.
const LARGEST: u64 = 1024 * 1024;

/// The address where a package of Python is sent.
const PYPI: &str = "https://upload.pypi.org/legacy/";

/// The program that gives the packages of JavaScript, whichever packs them.
const NPM: &str = "npm";

/// A file that leaves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaving {
    /// Its name in the archive.
    pub name: String,
    /// Its size; none for one that the tool writes then.
    pub size: Option<u64>,
}

/// An archive and what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Archive {
    /// Its name.
    pub name: String,
    /// Its files, by name.
    pub files: Vec<Leaving>,
}

/// How it is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
enum How {
    /// By Cargo, to the registry of this name.
    Cargo(String),
    /// By npm: the archive, and the setting that says where.
    Npm(PathBuf, String),
    /// By uv, or by twine with the Python that this starts.
    Python(Vec<PathBuf>, Option<String>),
}

/// A package ready to be sent, and all that would leave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    /// The package.
    pub package: Package,
    /// Its version.
    pub version: String,
    /// Where it goes, as a person names it: `crates.io`, `registry.npmjs.org`.
    pub place: String,
    /// What leaves.
    pub archives: Vec<Archive>,
    /// The files among them that are for the person alone.
    pub private: Vec<String>,
    /// The places where a secret seems to be written: the file, and the line
    /// from 1.
    pub secrets: Vec<(String, usize)>,
    how: How,
}

/// Why a package is not ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotReady {
    /// This program is not here.
    Missing(String),
    /// What the tool said, or the system.
    Failed(String),
    /// What was made says another name or another version: this one.
    Other(String),
    /// What the project names as a registry is not the address of one.
    Nowhere(String),
    /// The person asked to stop.
    Stopped,
}

impl From<io::Error> for NotReady {
    fn from(why: io::Error) -> NotReady {
        NotReady::Failed(why.to_string())
    }
}

/// The packages of the project at `root` that this version of it gives.
pub fn of_version(root: &Path, version: &str) -> Vec<Package> {
    let all = packages(root).into_iter();
    all.filter(|one| {
        let within = one.folder.strip_prefix(root).unwrap_or(&one.folder);
        // One made from the tag says it once it is made.
        let same = one.version.as_deref().is_none_or(|said| said == version);
        same && !is_apart(&within.join("manifest"))
    })
    .collect()
}

/// Whether a name holds only what a registry takes in one: it goes in a
/// command.
fn is_plain(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_.~@/".contains(c);
    !name.is_empty() && !name.starts_with('-') && name.chars().all(plain)
}

/// The place that an address names, without who asks: none when it holds a
/// password, or what a shell would read.
pub fn place_of(address: &str) -> Option<String> {
    let rest = ["https://", "http://"]
        .iter()
        .find_map(|start| address.strip_prefix(start))?;
    let plain = |c: char| c.is_ascii_graphic() && !"\"'`$\\%&|<>;^".contains(c);
    let host = rest.split(['/', '?', '#']).next()?;
    // A password there would be shown, and kept with the command.
    (!host.is_empty() && !host.contains('@') && rest.chars().all(plain)).then(|| host.to_owned())
}

/// The making of a package.
struct Making<'a> {
    /// The project.
    root: &'a Path,
    package: &'a Package,
    /// The version it has to say.
    version: &'a str,
    /// Where what is made goes.
    aside: PathBuf,
    may: &'a dyn Fn() -> bool,
    stop: &'a AtomicBool,
}

impl Making<'_> {
    /// What a program says, run to its good end in this folder.
    fn ran(&self, program: &Path, args: &[&str], folder: &Path) -> Result<Vec<String>, NotReady> {
        let mut through = vec![program.as_os_str().to_owned()];
        through.extend(args.iter().map(OsString::from));
        let set = |name: &str, value: &str| (name.into(), Some(value.into()));
        let order = Order {
            id: TaskId::random().map_err(io::Error::other)?,
            command: String::new(),
            through,
            folder: folder.to_path_buf(),
            room: None,
            limit: Some(LIMIT),
            env: vec![set("NO_COLOR", "1"), set("CARGO_TERM_COLOR", "never")],
            outputs: Outputs::Apart,
            may: self.may,
        };
        let mut lines: Vec<String> = Vec::new();
        let done = process::run(order, self.stop, &mut |step| {
            if let Step::Line(line) = step {
                let line = shown(&String::from_utf8_lossy(line));
                if !line.trim().is_empty() {
                    if lines.len() == MOST {
                        lines.remove(0);
                    }
                    lines.push(line);
                }
            }
        });
        match done.ended() {
            Ended::Succeeded => Ok(lines),
            Ended::Stopped => Err(NotReady::Stopped),
            Ended::NotStarted(why) => Err(NotReady::Failed(why.clone())),
            Ended::Failed(_) | Ended::TimedOut | Ended::Lost => {
                // The cause comes first, where it failed after.
                let cause = |line: &String| line.to_lowercase().contains("error");
                let end = lines.len().saturating_sub(LAST);
                let from = lines.iter().position(cause).unwrap_or(end);
                let said: Vec<String> = lines.into_iter().skip(from).take(LAST).collect();
                Err(NotReady::Failed(match &said[..] {
                    [] => program.to_string_lossy().into_owned(),
                    said => said.join("\n"),
                }))
            }
        }
    }

    fn cargo(&self) -> Result<Ready, NotReady> {
        let cargo = program("cargo")?;
        let place = self.package.place.as_deref().unwrap_or("crates-io");
        if !is_plain(&self.package.name) || !is_plain(place) {
            return Err(NotReady::Nowhere(place.to_owned()));
        }
        let manifest = text(&self.package.whole.join("Cargo.toml"));
        let one = self.named();
        let mut args = vec!["package", "--list", "--quiet"];
        args.extend(["--manifest-path", &manifest, "-p", &one]);
        // Even to list, it makes this folder: in the project, Git would see
        // a file more, and nothing could be published any more.
        let target = text(&self.aside.join("target"));
        args.extend(["--target-dir", &target]);
        args.extend(locked(self.package));
        let mut seen = Seen::default();
        // What it warns of is mixed with the names: those that are there, and
        // those that it writes itself.
        const WRITTEN: [&str; 4] = [
            ".cargo_vcs_info.json",
            "Cargo.lock",
            "Cargo.toml",
            "Cargo.toml.orig",
        ];
        for name in self.ran(&cargo, &args, self.root)? {
            let name = as_archived(name);
            let path = self.package.folder.join(&name);
            if WRITTEN.contains(&&*name) {
                seen.file(&name, None, None);
            } else if let Ok(mut file) = std::fs::File::open(&path) {
                let size = file.metadata().map(|told| told.len()).unwrap_or_default();
                seen.file(&name, Some(size), Some(&mut file));
                // Under its name, and that of the file a link leads to.
                if is_private(&real(&path).to_string_lossy()) {
                    seen.private(&name);
                }
            } else if self.package.whole.join(&name).is_file() || is_file_name(&name) {
                // The licence and the page that the manifest takes elsewhere.
                seen.file(&name, None, None);
            }
        }
        let name = format!("{}-{}.crate", self.package.name, self.version);
        seen.ends(name);
        let shown = match place {
            "crates-io" => "crates.io",
            other => other,
        };
        Ok(self.ready(seen, shown, How::Cargo(place.to_owned())))
    }

    /// The package and its version, as Cargo names both.
    fn named(&self) -> String {
        format!("{}@{}", self.package.name, self.version)
    }

    /// The setting of npm that says where the package goes, and that place.
    fn registry(&self, npm: &Path) -> Result<(String, String), NotReady> {
        let name = &self.package.name;
        let scope = name.split_once('/').map(|(scope, _)| scope);
        let key = match scope {
            Some(scope) => format!("{scope}:registry"),
            None => "registry".to_owned(),
        };
        if !is_plain(name) {
            return Err(NotReady::Nowhere(name.clone()));
        }
        let asked = |key: &str| -> Result<Option<String>, NotReady> {
            let args = ["config", "get", key, "--workspaces=false"];
            let said = self.ran(npm, &args, &self.package.folder)?;
            // What it warns of begins with its name.
            let mut said = said.into_iter().filter(|line| !line.starts_with("npm "));
            let said = said.next_back();
            Ok(said.filter(|said| said != "undefined" && said != "null"))
        };
        let address = match &self.package.place {
            Some(place) => place.clone(),
            None => match asked(&key)? {
                Some(said) => said,
                None => asked("registry")?.unwrap_or_default(),
            },
        };
        let place = place_of(&address).ok_or(NotReady::Nowhere(address.clone()))?;
        Ok((format!("--{key}={address}"), place))
    }

    fn npm(&self) -> Result<Ready, NotReady> {
        let npm = program(NPM)?;
        let folder = &self.package.folder;
        let (setting, place) = self.registry(&npm)?;
        let manager = Manager::of(folder, self.root);
        let packs = program(manager.program())?;
        // npm sends the archive as it is: what comes before is done now.
        if self.package.prepares {
            self.ran(&packs, &["run", "prepublishOnly"], folder)?;
        }
        let to = text(&self.aside);
        let file = text(&self.aside.join("package.tgz"));
        match manager {
            Manager::Npm | Manager::Pnpm => {
                self.ran(&packs, &["pack", "--pack-destination", &to], folder)?
            }
            Manager::Yarn => {
                let version = self.ran(&packs, &["--version"], folder)?;
                let old = version.last().is_some_and(|said| said.starts_with("1."));
                let out = if old { "--filename" } else { "--out" };
                self.ran(&packs, &["pack", out, &file], folder)?
            }
            Manager::Bun => self.ran(&packs, &["pm", "pack", "--destination", &to], folder)?,
        };
        let made = self.made(&[".tgz"])?;
        let [archive] = &made[..] else {
            return Err(NotReady::Failed(format!("{} pack", manager.program())));
        };
        let mut seen = Seen::default();
        let mut manifest = Vec::new();
        archive::read(archive, &mut |name, size, inside| {
            // The first folder is that of every package.
            let name = name.split_once('/').map_or(name, |(_, name)| name);
            match inside {
                Some(inside) if name == "package.json" => {
                    // Read twice: for what it says, and as the others.
                    let _ = inside.take(LARGEST).read_to_end(&mut manifest);
                    seen.file(name, Some(size), Some(&mut &manifest[..]));
                }
                inside => seen.file(name, Some(size), inside),
            }
        })?;
        let said: serde_json::Value = serde_json::from_slice(&manifest).unwrap_or_default();
        let field = |name: &str| said[name].as_str().unwrap_or_default().to_owned();
        let (name, version) = (field("name"), field("version"));
        if name != self.package.name || version != self.version {
            return Err(NotReady::Other(format!("{name} {version}")));
        }
        seen.ends(name_of(archive));
        Ok(self.ready(seen, &place, How::Npm(archive.clone(), setting)))
    }

    fn python(&self) -> Result<Ready, NotReady> {
        let folder = &self.package.folder;
        let to = text(&self.aside);
        let uv = process::which("uv");
        let other = match &uv {
            Some(uv) => {
                self.ran(uv, &["build", "--no-sources", "--out-dir", &to], folder)?;
                None
            }
            None => {
                let python = python::of_project(folder, self.root).or_else(python::of_computer);
                let python = python.ok_or_else(|| NotReady::Missing("uv".to_owned()))?;
                self.ran(&python, &["-m", "build", "--outdir", &to], folder)?;
                // Said now, rather than once everything was agreed.
                self.ran(&python, &["-m", "twine", "--version"], folder)?;
                Some(python::command_for(folder, self.root))
            }
        };
        let made = self.made(&[".tar.gz", ".whl"])?;
        if made.is_empty() {
            return Err(NotReady::Failed("build".to_owned()));
        }
        let mut seen = Seen::default();
        for path in &made {
            let name = name_of(path);
            if !is_of(&name, &self.package.name, self.version) {
                return Err(NotReady::Other(name));
            }
            let wheel = name.ends_with(".whl");
            archive::read(path, &mut |name, size, inside| {
                let own = name.split_once('/').map_or(name, |(_, name)| name);
                seen.file(if wheel { name } else { own }, Some(size), inside);
            })?;
            seen.ends(name);
        }
        Ok(self.ready(seen, "pypi.org", How::Python(made, other)))
    }

    /// The files made that end with one of these, by name.
    fn made(&self, ends: &[&str]) -> io::Result<Vec<PathBuf>> {
        let mut made: Vec<PathBuf> = std::fs::read_dir(&self.aside)?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                let name = name_of(path);
                ends.iter().any(|end| name.ends_with(end))
            })
            .collect();
        made.sort();
        Ok(made)
    }

    fn ready(&self, seen: Seen, place: &str, how: How) -> Ready {
        Ready {
            package: self.package.clone(),
            version: self.version.to_owned(),
            place: place.to_owned(),
            archives: seen.archives,
            private: seen.private,
            secrets: seen.secrets,
            how,
        }
    }
}

/// Where this program is.
fn program(name: &str) -> Result<PathBuf, NotReady> {
    process::which(name).ok_or_else(|| NotReady::Missing(name.to_owned()))
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// A path as a program takes it: some of those of Windows do not know the mark
/// that the disk gives.
fn text(path: &Path) -> String {
    process::plain(path).to_string_lossy().into_owned()
}

/// A name of the list of Cargo as the archive writes it: on Windows, that
/// list has the separator of the system.
fn as_archived(name: String) -> String {
    match cfg!(windows) {
        true => name.replace('\\', "/"),
        false => name,
    }
}

/// Whether a line of a tool is a name alone, and not something it warns of.
fn is_file_name(line: &str) -> bool {
    !line.contains([' ', ':', '`']) && !line.is_empty()
}

/// A version as Python writes it: `1.6.0-beta.1` is `1.6.0b1`.
fn as_python(version: &str) -> String {
    let Some((number, more)) = version.split_once('-') else {
        return version.to_owned();
    };
    let letters = more.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    let digits: String = more[letters.len()..]
        .chars()
        .filter(|&c| c != '.')
        .collect();
    let letter = match letters.to_ascii_lowercase().as_str() {
        "alpha" | "a" => "a",
        "beta" | "b" => "b",
        "rc" | "c" | "pre" | "preview" => "rc",
        "dev" => ".dev",
        _ => return version.to_owned(),
    };
    let digits = if digits.is_empty() { "0" } else { &digits };
    format!("{number}{letter}{digits}")
}

/// Whether an archive of Python is of this package and of this version, by
/// its name: `boutique-1.6.0.tar.gz`, `boutique-1.6.0-py3-none-any.whl`.
fn is_of(archive: &str, name: &str, version: &str) -> bool {
    let (its, said) = match archive.strip_suffix(".tar.gz") {
        Some(stem) => stem.rsplit_once('-').unwrap_or_default(),
        None => {
            let mut parts = archive.split('-');
            let mut next = || parts.next().unwrap_or_default();
            (next(), next())
        }
    };
    in_a_file(its) == in_a_file(name) && [version, &*as_python(version)].contains(&said)
}

/// What was seen of the files that leave.
#[derive(Default)]
struct Seen {
    files: Vec<Leaving>,
    archives: Vec<Archive>,
    private: Vec<String>,
    secrets: Vec<(String, usize)>,
}

impl Seen {
    fn file(&mut self, name: &str, size: Option<u64>, inside: Option<&mut dyn Read>) {
        let name = shown(name);
        if is_private(&name) {
            self.private(&name);
        }
        let small = size.is_some_and(|size| size <= LARGEST);
        if let Some(inside) = inside.filter(|_| small) {
            let mut bytes = Vec::new();
            let whole = inside.take(LARGEST).read_to_end(&mut bytes);
            let read = whole
                .ok()
                .and_then(|_| crate::radar::read_file(Path::new(&name), &bytes));
            let found = read.map(|(_, secrets)| secrets).unwrap_or_default();
            // Those of the tests are made up.
            let found = found.iter().filter(|secret| !secret.in_test);
            let found = found.map(|secret| (name.clone(), secret.line + 1));
            for one in found {
                if !self.secrets.contains(&one) {
                    self.secrets.push(one);
                }
            }
        }
        self.files.push(Leaving { name, size });
    }

    fn private(&mut self, name: &str) {
        if !self.private.iter().any(|one| one == name) {
            self.private.push(name.to_owned());
        }
    }

    /// These files are in the archive of this name.
    fn ends(&mut self, name: String) {
        let mut files = std::mem::take(&mut self.files);
        files.sort_by(|a, b| a.name.cmp(&b.name));
        self.archives.push(Archive { name, files });
    }
}

/// Makes a package ready, in its own folder of `aside`, and reads what would
/// leave. Nothing is sent. The files are those of now: whoever calls it saw
/// that they are those of the version.
///
/// It starts the tools of the project, and what it asks them to do: whoever
/// calls it asked first whether the project may run something. `may` says
/// whether it still can.
pub fn make_ready(
    package: &Package,
    version: &str,
    root: &Path,
    aside: &Aside,
    may: &dyn Fn() -> bool,
    stop: &AtomicBool,
) -> Result<Ready, NotReady> {
    let id = TaskId::random().map_err(io::Error::other)?;
    let folder = aside.folder().join(id.to_string());
    std::fs::create_dir(&folder)?;
    let making = Making {
        root,
        package,
        version,
        aside: folder,
        may,
        stop,
    };
    match package.registry {
        Registry::Crates => making.cargo(),
        Registry::Npm => making.npm(),
        Registry::PyPi => making.python(),
    }
}

/// Keeps Cargo from writing the lock file of the project, when it has one: a
/// look changes nothing, and what leaves is what Git has.
fn locked(package: &Package) -> Option<&'static str> {
    let lock = package.whole.join("Cargo.lock");
    lock.is_file().then_some("--locked")
}

/// The commands that send these packages, one after the other: those of a
/// workspace of Cargo leave together, in the order it knows.
pub fn commands(all: &[Ready]) -> Vec<String> {
    let mut told: Vec<Vec<String>> = Vec::new();
    let words = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
    for one in all {
        let command: Vec<String> = match &one.how {
            How::Cargo(place) => {
                let manifest = text(&one.package.whole.join("Cargo.toml"));
                let start: Vec<String> = words(&[
                    "cargo",
                    "publish",
                    "--registry",
                    place,
                    "--manifest-path",
                    &manifest,
                ]);
                let start: Vec<String> = (start.into_iter())
                    .chain(locked(&one.package).map(str::to_owned))
                    .collect();
                let package = [
                    "-p".to_owned(),
                    format!("{}@{}", one.package.name, one.version),
                ];
                if let Some(same) = told.iter_mut().find(|told| told.starts_with(&start)) {
                    same.extend(package);
                    continue;
                }
                start.into_iter().chain(package).collect()
            }
            How::Npm(archive, setting) => {
                let mut command: Vec<String> = words(&[NPM, "publish", &text(archive), setting]);
                // It asks for a word when it is a version to try: not the one
                // that everybody takes.
                if one.version.contains('-') && !one.package.tagged {
                    command.extend(words(&["--tag", "next"]));
                }
                command
            }
            How::Python(files, python) => {
                let mut command: Vec<String> = match python {
                    None => words(&["uv", "publish", "--publish-url", PYPI]),
                    Some(python) => {
                        words(&[python, "-m", "twine", "upload", "--repository-url", PYPI])
                    }
                };
                command.extend(files.iter().map(|file| text(file)));
                command
            }
        };
        told.push(command);
    }
    let line = |command: Vec<String>| {
        let mut words = command.into_iter();
        // As it is typed: a program between quotes is a text for some shells.
        let program = words.next().unwrap_or_default();
        let words = words.map(|word| quote(&word));
        std::iter::once(program)
            .chain(words)
            .collect::<Vec<_>>()
            .join(" ")
    };
    told.into_iter().map(line).collect()
}

#[cfg(test)]
mod tests;
