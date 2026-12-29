//! Everything a project is made of: the dependencies its manifests name,
//! and those these bring with them, with who brings whom and the licence
//! of each. Read from the lock files, the folders where the packages were
//! put (`node_modules`, `.venv`) and those where Cargo and Go keep what
//! they download. Nothing is asked online, no program is run.

use crate::licence::{self, Licence};
use crate::scan::{folders, normalize, pep508, read};
use crate::{Dependency, Ecosystem, Used, same_name, used};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

/// A package the project is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// Where it comes from.
    pub ecosystem: Ecosystem,
    /// Its name in the registry.
    pub name: String,
    /// The version used, when a lock file or a folder says it.
    pub version: Option<String>,
    /// What the manifest of the project asks, when it names it.
    pub wanted: Option<String>,
    /// Only for development, tests or builds.
    pub dev: bool,
    /// The file of the project it is read in: the manifest that names it,
    /// else the lock file.
    pub file: PathBuf,
    /// Its licence, when it could be read.
    pub licence: Option<Licence>,
    /// The digest of what is downloaded, and its algorithm in the words of
    /// CycloneDX, when the lock file says it.
    pub digest: Option<(&'static str, String)>,
    /// Where it comes from when it is not the registry: a Git address.
    pub origin: Option<String>,
    /// The packages it brings, in [`Whole::parts`].
    pub brings: Vec<usize>,
}

/// What a project is made of.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Whole {
    /// Its packages, by ecosystem then name.
    pub parts: Vec<Part>,
    /// The manifests whose packages are named, but not what these bring:
    /// they have no lock file VYRON reads, and nothing is installed.
    pub short: Vec<PathBuf>,
}

impl Part {
    /// The version used, when it is known.
    pub fn used(&self) -> Option<Used> {
        Some(used(self.ecosystem, &self.name, self.version.as_ref()?))
    }
}

/// The folders where the tools keep what they download.
#[derive(Debug, Clone, Default)]
pub struct Kept {
    /// `~/.cargo`.
    pub cargo: Option<PathBuf>,
    /// `~/go/pkg/mod`.
    pub go: Option<PathBuf>,
}

impl Kept {
    /// Those of this computer.
    pub fn here() -> Kept {
        let of = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let home = || of("HOME").or_else(|| of("USERPROFILE"));
        let first = |list: PathBuf| std::env::split_paths(&list).next();
        Kept {
            cargo: of("CARGO_HOME").or_else(|| Some(home()?.join(".cargo"))),
            go: of("GOMODCACHE").or_else(|| {
                Some(
                    of("GOPATH")
                        .and_then(first)
                        .or_else(|| Some(home()?.join("go")))?
                        .join("pkg/mod"),
                )
            }),
        }
    }
}

/// The most bytes of a file read here: a licence or a manifest is short.
const MOST: u64 = 4 * 1024 * 1024;

/// A file someone else wrote: an ordinary one, and only its beginning.
fn some(path: &Path) -> Option<String> {
    use std::io::Read;
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(MOST).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The licence whose text a folder holds.
fn text_in(dir: &Path) -> Option<Licence> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            let name = name.to_ascii_uppercase();
            ["LICENSE", "LICENCE", "COPYING", "UNLICENSE"]
                .iter()
                .any(|start| name.starts_with(start))
        })
        .collect();
    found.sort();
    let ids: BTreeSet<&str> = found
        .iter()
        .filter_map(|p| licence::of_text(&some(p)?))
        .collect();
    // Two texts side by side do not say whether one chooses.
    match ids.len() {
        0 => None,
        1 => ids.first().map(|id| Licence::spdx(id)),
        _ => Some(Licence {
            text: ids.into_iter().collect::<Vec<_>>().join(", "),
            known: false,
        }),
    }
}

/// The packages met so far, each once.
#[derive(Default)]
struct Met {
    parts: Vec<Part>,
    /// Each package named by a manifest, and whether only for development.
    named: HashMap<usize, bool>,
    at: HashMap<(Ecosystem, String, Option<String>), usize>,
}

impl Met {
    /// The place of a package, new or not.
    fn add(
        &mut self,
        ecosystem: Ecosystem,
        name: &str,
        version: Option<&str>,
        file: &Path,
    ) -> usize {
        let same = same_name(ecosystem, name);
        let key = (ecosystem, same, version.map(str::to_owned));
        *self.at.entry(key).or_insert_with(|| {
            self.parts.push(Part {
                ecosystem,
                name: name.to_owned(),
                version: version.map(str::to_owned),
                wanted: None,
                dev: false,
                file: file.to_path_buf(),
                licence: None,
                digest: None,
                origin: None,
                brings: Vec::new(),
            });
            self.parts.len() - 1
        })
    }

    fn brings(&mut self, from: usize, to: usize) {
        if from != to && !self.parts[from].brings.contains(&to) {
            self.parts[from].brings.push(to);
        }
    }

    /// A package the project itself names: needed by what is shipped as
    /// soon as one manifest says so.
    fn name(&mut self, i: usize, dev: bool) {
        let only = self.named.entry(i).or_insert(dev);
        *only &= dev;
    }
}

/// Everything the project in `root` is made of; `deps` are the ones its
/// manifests name ([`crate::scan()`]).
pub fn whole(root: &Path, deps: &[Dependency], kept: &Kept) -> Whole {
    let mut met = Met::default();
    let mut read_whole: HashSet<PathBuf> = HashSet::new();
    for dir in folders(root) {
        cargo(&dir, root, deps, kept, &mut met);
        npm(&dir, &mut met, &mut read_whole);
        python(&dir, &mut met, &mut read_whole);
        go(&dir, kept, &mut met);
    }
    let mut short: Vec<PathBuf> = Vec::new();
    for d in deps {
        let i = place(d, &mut met);
        met.name(i, d.dev);
        let part = &mut met.parts[i];
        // The manifest that needs it for what is shipped says it best.
        if part.wanted.is_none() || !d.dev && part.dev {
            part.wanted = Some(d.wanted.clone());
            part.file = d.manifest.clone();
            part.dev = d.dev;
        }
        let whole = match d.ecosystem {
            Ecosystem::Cargo => d.resolved.is_some(),
            // `go.mod` names them all.
            Ecosystem::Go => true,
            Ecosystem::Npm | Ecosystem::PyPI => d
                .manifest
                .parent()
                .is_some_and(|dir| read_whole.contains(dir)),
            Ecosystem::Rythme => true,
        };
        if !whole && !short.contains(&d.manifest) {
            short.push(d.manifest.clone());
        }
    }
    told(met, short)
}

/// Where a dependency named by a manifest is among the packages met.
fn place(d: &Dependency, met: &mut Met) -> usize {
    if d.resolved.is_none() {
        // The manifest says no version, but what is installed does: the one
        // its folder reaches, else the one there is.
        let name = same_name(d.ecosystem, &d.name);
        let mut same = (0..met.parts.len()).filter(|i| {
            let part = &met.parts[*i];
            part.ecosystem == d.ecosystem && same_name(d.ecosystem, &part.name) == name
        });
        let found = same
            .clone()
            .find(|i| met.named.contains_key(i))
            .or_else(|| same.next());
        if let Some(i) = found {
            return i;
        }
    }
    met.add(d.ecosystem, &d.name, d.resolved.as_deref(), &d.manifest)
}

/// Says which packages only serve development, and sorts them all.
fn told(met: Met, short: Vec<PathBuf>) -> Whole {
    let Met {
        mut parts, named, ..
    } = met;
    let reached = |dev: bool| {
        let mut queue: VecDeque<usize> = named
            .iter()
            .filter(|(_, only)| **only == dev)
            .map(|(i, _)| *i)
            .collect();
        let mut seen: HashSet<usize> = queue.iter().copied().collect();
        while let Some(i) = queue.pop_front() {
            for &j in &parts[i].brings {
                if seen.insert(j) {
                    queue.push_back(j);
                }
            }
        }
        seen
    };
    let (shipped, built) = (reached(false), reached(true));
    for (i, part) in parts.iter_mut().enumerate() {
        part.dev = built.contains(&i) && !shipped.contains(&i);
    }
    let mut order: Vec<usize> = (0..parts.len()).collect();
    let key = |i: &usize| {
        let p = &parts[*i];
        (p.ecosystem, p.name.to_lowercase(), p.version.clone())
    };
    order.sort_by_key(key);
    let mut new = vec![0; parts.len()];
    for (at, i) in order.iter().enumerate() {
        new[*i] = at;
    }
    let mut old: Vec<Option<Part>> = parts.into_iter().map(Some).collect();
    let parts = order
        .into_iter()
        .filter_map(|i| {
            let mut part = old[i].take()?;
            part.brings = part.brings.iter().map(|j| new[*j]).collect();
            part.brings.sort_unstable();
            Some(part)
        })
        .collect();
    Whole { parts, short }
}

impl Whole {
    /// The packages `deps` do not already say the version of: those they
    /// bring. The ones taken from an address are not told, nor those of an
    /// ecosystem nobody lists the flaws of.
    pub fn others(&self, deps: &[Dependency]) -> impl Iterator<Item = usize> {
        let named: HashSet<Used> = deps.iter().filter_map(Dependency::used).collect();
        self.parts
            .iter()
            .enumerate()
            .filter(move |(_, p)| {
                p.ecosystem.is_checked()
                    && p.origin.is_none()
                    && p.used().is_some_and(|k| !named.contains(&k))
            })
            .map(|(i, _)| i)
    }

    /// The names of those that bring a package, from the one the project
    /// names. None when the project names it.
    pub fn brought_by(&self, part: usize) -> Vec<&str> {
        let way = self.way_to(part);
        let before = way.split_last().map_or(&[][..], |(_, before)| before);
        before
            .iter()
            .map(|i| self.parts[*i].name.as_str())
            .collect()
    }

    /// Who brings a package: from the one the project names to the one
    /// asked, by the shortest way. Itself alone when the project names it.
    pub fn way_to(&self, part: usize) -> Vec<usize> {
        let mut before: HashMap<usize, usize> = HashMap::new();
        let named = |i: usize| self.parts[i].wanted.is_some();
        let mut queue: VecDeque<usize> = (0..self.parts.len()).filter(|i| named(*i)).collect();
        while let Some(i) = queue.pop_front() {
            if i == part {
                break;
            }
            for &j in &self.parts[i].brings {
                if !named(j) && !before.contains_key(&j) {
                    before.insert(j, i);
                    queue.push_back(j);
                }
            }
        }
        let mut way = vec![part];
        while let Some(&i) = way.last().and_then(|i| before.get(i)) {
            way.push(i);
        }
        way.reverse();
        way
    }
}

// ── Cargo ───────────────────────────────────────────────────────────────

fn cargo(dir: &Path, root: &Path, deps: &[Dependency], kept: &Kept, met: &mut Met) {
    let lock = dir.join("Cargo.lock");
    let Some(table) = read(&lock).and_then(|t| t.parse::<toml::Table>().ok()) else {
        return;
    };
    let text = |p: &toml::Value, key: &str| Some(p.get(key)?.as_str()?.to_owned());
    let packages: Vec<&toml::Value> = table
        .get("package")
        .and_then(|p| p.as_array())
        .into_iter()
        .flatten()
        .collect();
    // Without a source, a crate of the project itself: not a part of it,
    // but the ones it uses are named by the project.
    let mut at: HashMap<(String, String), Option<usize>> = HashMap::new();
    let mut names: HashMap<String, Vec<String>> = HashMap::new();
    for p in &packages {
        let (Some(name), Some(version)) = (text(p, "name"), text(p, "version")) else {
            continue;
        };
        let place = text(p, "source").map(|source| {
            let i = met.add(Ecosystem::Cargo, &name, Some(&version), &lock);
            let part = &mut met.parts[i];
            part.digest = text(p, "checksum").map(|sum| ("SHA-256", sum));
            part.origin = source.strip_prefix("git+").map(str::to_owned);
            if part.licence.is_none() {
                part.licence = match &part.origin {
                    Some(origin) => git_licence(&name, origin, kept),
                    None => crate_licence(&name, &version, root, kept),
                };
            }
            i
        });
        names.entry(name.clone()).or_default().push(version.clone());
        at.insert((name, version), place);
    }
    for p in &packages {
        let (Some(name), Some(version)) = (text(p, "name"), text(p, "version")) else {
            continue;
        };
        let from = at.get(&(name, version)).copied().flatten();
        let list = p.get("dependencies").and_then(|d| d.as_array());
        for d in list.into_iter().flatten().filter_map(|d| d.as_str()) {
            // `name`, `name version` or `name version (source)`: as much as
            // it takes to tell it from the others.
            let mut words = d.split(' ');
            let Some(name) = words.next() else { continue };
            let version = words
                .next()
                .map(str::to_owned)
                .or_else(|| names.get(name)?.first().cloned());
            let Some(to) = version.and_then(|v| at.get(&(name.to_owned(), v)).copied().flatten())
            else {
                continue;
            };
            match from {
                Some(from) => met.brings(from, to),
                None => {
                    // Asked by a manifest in a way `scan` does not list:
                    // from Git, or for one system.
                    let of = deps
                        .iter()
                        .filter(|d| d.ecosystem == Ecosystem::Cargo && d.name == name);
                    let dev = of.clone().count() > 0 && of.clone().all(|d| d.dev);
                    met.name(to, dev);
                    if met.parts[to].wanted.is_none() {
                        met.parts[to].wanted = Some(
                            of.map(|d| d.wanted.clone())
                                .next()
                                .unwrap_or_else(|| "*".into()),
                        );
                    }
                }
            }
        }
    }
}

/// The licence of a crate, in the folder where Cargo unpacked it, or among
/// those the project carries (`cargo vendor`).
fn crate_licence(name: &str, version: &str, root: &Path, kept: &Kept) -> Option<Licence> {
    let folder = format!("{name}-{version}");
    let unpacked = kept
        .cargo
        .iter()
        .flat_map(|dir| {
            std::fs::read_dir(dir.join("registry/src"))
                .into_iter()
                .flatten()
        })
        .flatten()
        .map(|e| e.path().join(&folder));
    let vendor = root.join("vendor");
    for dir in unpacked.chain([vendor.join(&folder), vendor.join(name)]) {
        let Some(table) = some(&dir.join("Cargo.toml")).and_then(|t| t.parse::<toml::Table>().ok())
        else {
            continue;
        };
        let package = table.get("package");
        let said = |key: &str| package?.get(key)?.as_str();
        if said("version") != Some(version) {
            continue;
        }
        return said("license")
            .and_then(Licence::written)
            .or_else(|| text_in(&dir));
    }
    None
}

/// The licence of a crate taken from Git, in the copy Cargo keeps of the
/// commit: at its root, or one or two folders down.
fn git_licence(name: &str, origin: &str, kept: &Kept) -> Option<Licence> {
    let commit = origin.rsplit_once('#')?.1.get(..7)?;
    let under = |dir: PathBuf| {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
    };
    let checkouts = kept.cargo.as_ref()?.join("git/checkouts");
    let manifest =
        |dir: &Path| some(&dir.join("Cargo.toml")).and_then(|t| t.parse::<toml::Table>().ok());
    for top in under(checkouts).map(|repo| repo.join(commit)) {
        let Some(above) = manifest(&top) else {
            continue;
        };
        let near: Vec<PathBuf> = under(top.clone()).collect();
        let far = near.iter().flat_map(|dir| under(dir.clone()));
        let folders = std::iter::once(top.clone())
            .chain(near.iter().cloned())
            .chain(far);
        for dir in folders {
            let Some(table) = manifest(&dir) else {
                continue;
            };
            let package = table.get("package");
            if package.and_then(|p| p.get("name")?.as_str()) != Some(name) {
                continue;
            }
            // `license.workspace = true` is said once, at the top.
            let own = package.and_then(|p| p.get("license"));
            let shared = above
                .get("workspace")
                .and_then(|w| w.get("package")?.get("license"));
            let said = own.and_then(|l| l.as_str().or_else(|| shared?.as_str()));
            return said
                .and_then(Licence::written)
                .or_else(|| text_in(&dir))
                .or_else(|| text_in(&top));
        }
    }
    None
}

// ── npm ─────────────────────────────────────────────────────────────────

fn npm(dir: &Path, met: &mut Met, read_whole: &mut HashSet<PathBuf>) {
    if !dir.join("package.json").is_file() {
        return;
    }
    let lock = dir.join("package-lock.json");
    let json: Option<serde_json::Value> = read(&lock).and_then(|t| serde_json::from_str(&t).ok());
    match json.as_ref().and_then(|l| l.get("packages")?.as_object()) {
        Some(packages) => npm_lock(dir, &lock, packages, met),
        // Another lock file, or an old one: what is installed says it all.
        None if dir.join("node_modules").is_dir() => npm_installed(dir, met),
        None => return,
    }
    read_whole.insert(dir.to_path_buf());
}

/// The names under the keys of a `package.json` that a package brings.
fn npm_names(package: &serde_json::Value, dev: bool) -> impl Iterator<Item = (&str, bool)> {
    [
        ("dependencies", false),
        ("optionalDependencies", false),
        ("peerDependencies", false),
        ("devDependencies", true),
    ]
    .into_iter()
    .filter(move |(_, only)| dev || !only)
    .flat_map(|(key, only)| {
        package
            .get(key)
            .and_then(|d| d.as_object())
            .into_iter()
            .flat_map(move |d| d.keys().map(move |k| (k.as_str(), only)))
    })
}

/// The licence in a `package.json`, in its three ways.
fn npm_licence(package: &serde_json::Value) -> Option<Licence> {
    let one = |v: &serde_json::Value| {
        v.as_str()
            .or_else(|| v.get("type")?.as_str())
            .and_then(Licence::written)
    };
    package.get("license").and_then(one).or_else(|| {
        let list: Vec<Licence> = package
            .get("licenses")?
            .as_array()?
            .iter()
            .filter_map(one)
            .collect();
        let words: Vec<&str> = list.iter().map(|l| l.text.as_str()).collect();
        Licence::written(&words.join(" OR "))
    })
}

fn npm_lock(
    dir: &Path,
    lock: &Path,
    packages: &serde_json::Map<String, serde_json::Value>,
    met: &mut Met,
) {
    let text = |p: &serde_json::Value, key: &str| Some(p.get(key)?.as_str()?.to_owned());
    let mut at: HashMap<&str, usize> = HashMap::new();
    for (key, p) in packages {
        // Without `node_modules`, a folder of the project itself.
        let Some((_, name)) = key.rsplit_once("node_modules/") else {
            continue;
        };
        if p.get("link").and_then(|l| l.as_bool()) == Some(true) {
            continue;
        }
        let name = text(p, "name").unwrap_or_else(|| name.to_owned());
        let i = met.add(Ecosystem::Npm, &name, text(p, "version").as_deref(), lock);
        at.insert(key, i);
        let part = &mut met.parts[i];
        part.digest = text(p, "integrity").as_deref().and_then(integrity);
        part.origin = text(p, "resolved").filter(|r| r.starts_with("git"));
        if part.licence.is_none() {
            part.licence = npm_licence(p).or_else(|| installed_licence(&inside(dir, key)?));
        }
    }
    for (key, p) in packages {
        let from = at.get(key.as_str()).copied();
        let own = !key.contains("node_modules/");
        for (name, only) in npm_names(p, own) {
            // As Node looks for it: beside, then above.
            let mut folder = key.as_str();
            let to = loop {
                let path = if folder.is_empty() {
                    format!("node_modules/{name}")
                } else {
                    format!("{folder}/node_modules/{name}")
                };
                if let Some(to) = at.get(path.as_str()) {
                    break Some(*to);
                }
                if folder.is_empty() {
                    break None;
                }
                folder = folder.rsplit_once('/').map_or("", |(above, _)| above);
            };
            let Some(to) = to else { continue };
            match from {
                Some(from) => met.brings(from, to),
                None if own => met.name(to, only),
                None => {}
            }
        }
    }
}

/// A place under `dir`, when what the lock file writes stays in it.
fn inside(dir: &Path, key: &str) -> Option<PathBuf> {
    let path = Path::new(key);
    path.components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
        .then(|| dir.join(path))
}

/// The licence of a package put in `node_modules`.
fn installed_licence(dir: &Path) -> Option<Licence> {
    let package: serde_json::Value =
        serde_json::from_str(&some(&dir.join("package.json"))?).ok()?;
    npm_licence(&package).or_else(|| text_in(dir))
}

/// `sha512-…` in base 64 → SHA-512, in base 16.
fn integrity(text: &str) -> Option<(&'static str, String)> {
    let one = text.split_whitespace().last()?;
    let (kind, sum) = one.split_once('-')?;
    let (name, length) = match kind {
        "sha512" => ("SHA-512", 64),
        "sha384" => ("SHA-384", 48),
        "sha256" => ("SHA-256", 32),
        "sha1" => ("SHA-1", 20),
        _ => return None,
    };
    let (mut bits, mut held) = (0u32, 0);
    let mut hex = String::new();
    for c in sum.trim_end_matches('=').bytes() {
        let six = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(six);
        held += 6;
        if held >= 8 {
            held -= 8;
            hex.push_str(&format!("{:02x}", bits >> held & 0xff));
        }
    }
    (hex.len() == length * 2).then_some((name, hex))
}

/// What is really in `node_modules`, for the projects of Yarn, pnpm or Bun.
fn npm_installed(dir: &Path, met: &mut Met) {
    const PACKAGES: usize = 20_000;
    let manifest = dir.join("package.json");
    let json = |dir: &Path| -> Option<serde_json::Value> {
        serde_json::from_str(&some(&dir.join("package.json"))?).ok()
    };
    let Ok(top) = std::fs::canonicalize(dir) else {
        return;
    };
    let Some(own) = json(dir) else { return };
    // The folder of a package, as Node looks for it: beside, then above.
    let find = |from: &Path, name: &str| {
        from.ancestors()
            .take_while(|a| a.starts_with(&top))
            .map(|a| a.join("node_modules").join(name))
            .find(|p| p.join("package.json").is_file())
            .and_then(|p| std::fs::canonicalize(p).ok())
            // A link out of the project: a package of the person.
            .filter(|p| p.starts_with(&top) && p.iter().any(|c| c == "node_modules"))
    };
    let mut at: HashMap<PathBuf, usize> = HashMap::new();
    let mut queue: VecDeque<(PathBuf, usize, serde_json::Value)> = VecDeque::new();
    let mut reach = |from: &Path, name: &str, met: &mut Met, queue: &mut VecDeque<_>| {
        let folder = find(from, name)?;
        if let Some(i) = at.get(&folder) {
            return Some(*i);
        }
        if at.len() >= PACKAGES {
            return None;
        }
        let package = json(&folder)?;
        let said = |key: &str| package.get(key)?.as_str();
        let name = said("name").unwrap_or(name);
        let i = met.add(Ecosystem::Npm, name, said("version"), &manifest);
        if met.parts[i].licence.is_none() {
            met.parts[i].licence = npm_licence(&package).or_else(|| text_in(&folder));
        }
        at.insert(folder.clone(), i);
        queue.push_back((folder, i, package));
        Some(i)
    };
    for (name, only) in npm_names(&own, true) {
        if let Some(i) = reach(&top, name, met, &mut queue) {
            met.name(i, only);
        }
    }
    while let Some((folder, from, package)) = queue.pop_front() {
        for (name, _) in npm_names(&package, false) {
            if let Some(to) = reach(&folder, name, met, &mut queue) {
                met.brings(from, to);
            }
        }
    }
}

// ── Python ──────────────────────────────────────────────────────────────

/// A package put in the environment of the project.
struct Installed {
    name: String,
    version: String,
    licence: Option<Licence>,
    brings: Vec<String>,
}

/// What the environment of a project holds (`.venv`, `venv`, `env`).
fn installed(dir: &Path) -> HashMap<String, Installed> {
    let mut out = HashMap::new();
    let mut places = Vec::new();
    for env in [".venv", "venv", "env"] {
        let env = dir.join(env);
        places.push(env.join("Lib/site-packages"));
        for e in std::fs::read_dir(env.join("lib"))
            .into_iter()
            .flatten()
            .flatten()
        {
            places.push(e.path().join("site-packages"));
        }
    }
    for place in places {
        for e in std::fs::read_dir(place).into_iter().flatten().flatten() {
            let path = e.path();
            if path.extension().is_none_or(|x| x != "dist-info") {
                continue;
            }
            let Some(text) = some(&path.join("METADATA")) else {
                continue;
            };
            if let Some(found) = metadata(&text, &path) {
                out.entry(normalize(&found.name)).or_insert(found);
            }
        }
    }
    out
}

/// The `METADATA` of a package: its head, up to the first empty line.
fn metadata(text: &str, dir: &Path) -> Option<Installed> {
    let mut fields: Vec<(String, String)> = Vec::new();
    for line in text.lines().take_while(|l| !l.is_empty()) {
        if line.starts_with([' ', '\t']) {
            // The value goes on.
            if let Some((_, value)) = fields.last_mut() {
                value.push('\n');
                value.push_str(line.trim_start().trim_start_matches('|'));
            }
        } else if let Some((key, value)) = line.split_once(':') {
            fields.push((key.to_owned(), value.trim().to_owned()));
        }
    }
    let all = |key: &'static str| {
        fields
            .iter()
            .filter(move |(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    };
    let classed: Vec<Licence> = all("Classifier")
        .filter_map(licence::of_classifier)
        .collect();
    let licence = all("License-Expression")
        .find_map(Licence::written)
        .or_else(|| {
            all("License")
                .find_map(Licence::written)
                .filter(|l| l.known)
        })
        .or_else(|| match classed.as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        })
        .or_else(|| text_in(&dir.join("licenses")))
        .or_else(|| text_in(dir))
        .or_else(|| all("License").find_map(Licence::written))
        .or_else(|| classed.first().cloned());
    Some(Installed {
        name: all("Name").next()?.to_owned(),
        version: all("Version").next()?.to_owned(),
        licence,
        // `extra == "socks"`: only when it is asked.
        brings: all("Requires-Dist")
            .filter(|r| !r.split(';').skip(1).any(|m| m.contains("extra")))
            .filter_map(|r| Some(pep508(r)?.0))
            .collect(),
    })
}

fn python(dir: &Path, met: &mut Met, read_whole: &mut HashSet<PathBuf>) {
    let asks = [
        "pyproject.toml",
        "requirements.txt",
        "requirements-dev.txt",
        "dev-requirements.txt",
    ];
    if !asks.iter().any(|f| dir.join(f).is_file()) {
        return;
    }
    let installed = installed(dir);
    let mut locked = false;
    for file in ["uv.lock", "poetry.lock"] {
        let lock = dir.join(file);
        if let Some(table) = read(&lock).and_then(|t| t.parse::<toml::Table>().ok()) {
            python_lock(&lock, &table, &installed, met);
            locked = true;
        }
    }
    if !locked && !installed.is_empty() {
        let manifest = asks.iter().map(|f| dir.join(f)).find(|f| f.is_file());
        let manifest = manifest.unwrap_or_else(|| dir.to_path_buf());
        let mut at: HashMap<&str, usize> = HashMap::new();
        // The tools of the environment itself are no part of the project.
        let tools = ["pip", "setuptools", "wheel"];
        for (key, p) in &installed {
            if tools.contains(&key.as_str()) {
                continue;
            }
            let i = met.add(Ecosystem::PyPI, &p.name, Some(&p.version), &manifest);
            if met.parts[i].licence.is_none() {
                met.parts[i].licence = p.licence.clone();
            }
            at.insert(key, i);
        }
        for (key, p) in &installed {
            let Some(from) = at.get(key.as_str()).copied() else {
                continue;
            };
            for name in &p.brings {
                if let Some(to) = at.get(normalize(name).as_str()) {
                    met.brings(from, *to);
                }
            }
        }
        locked = true;
    }
    if locked {
        read_whole.insert(dir.to_path_buf());
    }
}

/// What `uv.lock` and `poetry.lock` say.
fn python_lock(
    lock: &Path,
    table: &toml::Table,
    installed: &HashMap<String, Installed>,
    met: &mut Met,
) {
    let packages: Vec<&toml::Value> = table
        .get("package")
        .and_then(|p| p.as_array())
        .into_iter()
        .flatten()
        .collect();
    let text = |p: &toml::Value, key: &str| Some(p.get(key)?.as_str()?.to_owned());
    // The project itself, or one of its folders.
    let own = |p: &toml::Value| {
        p.get("source").is_some_and(|s| {
            ["virtual", "editable", "directory"]
                .iter()
                .any(|k| s.get(*k).is_some())
        })
    };
    let mut at: HashMap<String, Option<usize>> = HashMap::new();
    for p in &packages {
        let (Some(name), Some(version)) = (text(p, "name"), text(p, "version")) else {
            continue;
        };
        let key = normalize(&name);
        if own(p) {
            at.insert(key, None);
            continue;
        }
        let i = met.add(Ecosystem::PyPI, &name, Some(&version), lock);
        let git = p
            .get("source")
            .and_then(|s| text(s, "git").or_else(|| text(s, "url")));
        met.parts[i].origin = git;
        if met.parts[i].licence.is_none() {
            met.parts[i].licence = installed
                .get(&key)
                .filter(|found| found.version == version)
                .and_then(|found| found.licence.clone());
        }
        at.insert(key, Some(i));
    }
    for p in &packages {
        let Some(name) = text(p, "name") else {
            continue;
        };
        let Some(Some(from)) = at.get(&normalize(&name)).copied() else {
            continue;
        };
        // A list of tables in uv's, a table of names in Poetry's.
        let names: Vec<String> = match p.get("dependencies") {
            Some(toml::Value::Array(list)) => list.iter().filter_map(|d| text(d, "name")).collect(),
            Some(toml::Value::Table(names)) => names.keys().cloned().collect(),
            _ => Vec::new(),
        };
        for name in names {
            if let Some(Some(to)) = at.get(&normalize(&name)).copied() {
                met.brings(from, to);
            }
        }
    }
}

// ── Go ──────────────────────────────────────────────────────────────────

/// `go.mod` names every module, those brought by others marked
/// `// indirect`; not by which.
fn go(dir: &Path, kept: &Kept, met: &mut Met) {
    let manifest = dir.join("go.mod");
    let Some(text) = read(&manifest) else {
        return;
    };
    for (module, version, _, _) in crate::scan::go_modules(&text) {
        let i = met.add(Ecosystem::Go, module, Some(version), &manifest);
        if met.parts[i].licence.is_none() {
            let folder = format!("{}@{version}", crate::go_escape(module));
            met.parts[i].licence = [
                Some(dir.join("vendor").join(module)),
                kept.go.as_ref().map(|d| d.join(folder)),
            ]
            .into_iter()
            .flatten()
            .find_map(|d| text_in(&d));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::licence::Asks;

    /// A project and the folder of the tools, emptied at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn with(name: &str, files: &[(&str, &str)]) -> Folder {
            let dir =
                std::env::temp_dir().join(format!("vyron-whole-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            for (path, text) in files {
                let path = dir.join(path);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text).unwrap();
            }
            Folder(dir)
        }

        fn whole(&self) -> Whole {
            let root = self.0.join("shop");
            let kept = Kept {
                cargo: Some(self.0.join("cargo")),
                go: Some(self.0.join("go")),
            };
            whole(&root, &crate::scan(&root), &kept)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Each package in a line: version, licence, `dev`, and its way.
    fn told(w: &Whole) -> Vec<String> {
        let line = |(i, p): (usize, &Part)| {
            let way: Vec<&str> = w
                .way_to(i)
                .iter()
                .map(|j| w.parts[*j].name.as_str())
                .collect();
            format!(
                "{} {} | {}{}",
                way.join(" > "),
                p.version.as_deref().unwrap_or("?"),
                p.licence.as_ref().map_or("?", |l| l.text.as_str()),
                if p.dev { " | dev" } else { "" }
            )
        };
        w.parts.iter().enumerate().map(line).collect()
    }

    const MIT: &str =
        "Permission is hereby granted, free of charge, to any person obtaining a copy";

    #[test]
    fn a_cargo_project_is_told_with_what_its_crates_bring() {
        const FROM: &str = "source = \"registry+https://github.com/rust-lang/crates.io-index\"\n";
        let lock = format!(
            "[[package]]\nname = \"shop\"\nversion = \"0.1.0\"\n\
             dependencies = [\"drawn\", \"mine\", \"rand 0.8.5\", \"tried\"]\n\n\
             [[package]]\nname = \"mine\"\nversion = \"0.1.0\"\n\n\
             [[package]]\nname = \"rand\"\nversion = \"0.8.5\"\n{FROM}checksum = \"ab12\"\n\n\
             [[package]]\nname = \"rand\"\nversion = \"0.9.1\"\n{FROM}\n\
             [[package]]\nname = \"tried\"\nversion = \"1.0.0\"\n{FROM}dependencies = [\"rand 0.9.1\"]\n\n\
             [[package]]\nname = \"drawn\"\nversion = \"2.0.0\"\n\
             source = \"git+https://example.com/drawn?rev=0123456#0123456789abcdef\"\n"
        );
        let folder = Folder::with(
            "cargo",
            &[
                (
                    "shop/Cargo.toml",
                    "[package]\nname = \"shop\"\n[dependencies]\nrand = \"0.8\"\n\
                     mine = { path = \"mine\" }\ndrawn = { git = \"https://example.com/drawn\" }\n\
                     [dev-dependencies]\ntried = \"1\"\n",
                ),
                ("shop/Cargo.lock", &lock),
                (
                    "cargo/registry/src/index/rand-0.8.5/Cargo.toml",
                    "[package]\nname = \"rand\"\nversion = \"0.8.5\"\nlicense = \"MIT/Apache-2.0\"\n",
                ),
                (
                    "cargo/registry/src/index/tried-1.0.0/Cargo.toml",
                    "[package]\nname = \"tried\"\nversion = \"1.0.0\"\nlicense-file = \"LICENSE\"\n",
                ),
                ("cargo/registry/src/index/tried-1.0.0/LICENSE", MIT),
                (
                    "cargo/git/checkouts/drawn-1/0123456/Cargo.toml",
                    "[workspace.package]\nlicense = \"GPL-3.0-only\"\n",
                ),
                (
                    "cargo/git/checkouts/drawn-1/0123456/crates/drawn/Cargo.toml",
                    "[package]\nname = \"drawn\"\nlicense.workspace = true\n",
                ),
            ],
        );
        let w = folder.whole();
        assert_eq!(
            told(&w),
            [
                "drawn 2.0.0 | GPL-3.0-only",
                "rand 0.8.5 | MIT OR Apache-2.0",
                "tried > rand 0.9.1 | ? | dev",
                "tried 1.0.0 | MIT | dev",
            ]
        );
        assert_eq!(w.parts[1].wanted.as_deref(), Some("0.8"));
        assert_eq!(w.parts[1].digest, Some(("SHA-256", "ab12".into())));
        assert!(w.parts[0].origin.as_ref().unwrap().contains("example.com"));
        assert_eq!(w.parts[0].licence.as_ref().unwrap().asks(), Asks::TheWhole);
        assert!(w.short.is_empty());
    }

    #[test]
    fn an_npm_project_is_told_from_its_lock_file_or_from_what_is_installed() {
        let manifest =
            "{\"dependencies\": {\"web\": \"^1\"}, \"devDependencies\": {\"check\": \"^2\"}}";
        let lock = "{\"packages\": {\"\": {\"dependencies\": {\"web\": \"^1\"}, \
            \"devDependencies\": {\"check\": \"^2\"}}, \
            \"node_modules/web\": {\"version\": \"1.2.0\", \"license\": \"MIT\", \
            \"integrity\": \"sha1-2jmj7l5rSw0yVb/vlWAYkK/YBwk=\", \"dependencies\": {\"leaf\": \"1\"}}, \
            \"node_modules/check\": {\"version\": \"2.0.0\", \"dependencies\": {\"leaf\": \"2\", \"odd\": \"*\"}}, \
            \"node_modules/check/node_modules/leaf\": {\"version\": \"2.0.0\", \"license\": \"ISC\"}, \
            \"node_modules/leaf\": {\"version\": \"1.0.0\", \"license\": \"SEE LICENSE IN FILE\"}, \
            \"node_modules/../../secret/node_modules/odd\": {\"version\": \"3.0.0\"}, \
            \"node_modules/ours\": {\"link\": true}}}";
        let folder = Folder::with(
            "npm",
            &[
                ("shop/package.json", manifest),
                ("shop/package-lock.json", lock),
                (
                    "shop/node_modules/check/package.json",
                    "{\"name\": \"check\", \"licenses\": [{\"type\": \"MIT\"}, {\"type\": \"Apache-2.0\"}]}",
                ),
                (
                    "secret/node_modules/odd/package.json",
                    "{\"license\": \"MIT\"}",
                ),
            ],
        );
        let w = folder.whole();
        assert_eq!(
            told(&w),
            [
                "check 2.0.0 | MIT OR Apache-2.0 | dev",
                "web > leaf 1.0.0 | SEE LICENSE IN FILE",
                "check > leaf 2.0.0 | ISC | dev",
                // Nothing is read out of the project for a lock file.
                "odd 3.0.0 | ?",
                "web 1.2.0 | MIT",
            ]
        );
        let digest = w.parts[4].digest.clone().unwrap();
        assert_eq!(
            digest,
            ("SHA-1", "da39a3ee5e6b4b0d3255bfef95601890afd80709".into())
        );

        // With the lock file of another tool, what is installed is read.
        let put = |name: &str, more: &str| {
            let dir = folder.0.join("shop/node_modules").join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let own = name.rsplit('/').next().unwrap();
            let version = 1 + name.matches("node_modules").count();
            let text = format!("{{\"name\": \"{own}\", \"version\": \"{version}.0.0\"{more}}}");
            std::fs::write(dir.join("package.json"), text).unwrap();
        };
        std::fs::remove_file(folder.0.join("shop/package-lock.json")).unwrap();
        put(
            "web",
            ", \"license\": \"MIT\", \"dependencies\": {\"leaf\": \"1\"}",
        );
        put(
            "check",
            ", \"dependencies\": {\"leaf\": \"2\", \"web\": \"1\", \"gone\": \"1\"}",
        );
        put(
            "check/node_modules/leaf",
            ", \"license\": {\"type\": \"AGPL-3.0\"}",
        );
        put("leaf", "");
        std::fs::write(folder.0.join("shop/node_modules/leaf/LICENSE.md"), MIT).unwrap();
        let w = folder.whole();
        assert_eq!(
            told(&w),
            [
                "check 1.0.0 | ? | dev",
                "web > leaf 1.0.0 | MIT",
                "check > leaf 2.0.0 | AGPL-3.0 | dev",
                "web 1.0.0 | MIT",
            ]
        );
        assert!(w.short.is_empty());

        std::fs::remove_dir_all(folder.0.join("shop/node_modules")).unwrap();
        let w = folder.whole();
        assert_eq!(told(&w), ["check ? | ? | dev", "web ? | ?"]);
        assert_eq!(w.short, [folder.0.join("shop/package.json")]);
    }

    #[test]
    fn a_python_project_is_told_from_its_lock_file_or_its_environment() {
        let lock = "[[package]]\nname = \"shop\"\nversion = \"0.1.0\"\nsource = { virtual = \".\" }\n\
            dependencies = [{ name = \"web-kit\" }]\n\n\
            [[package]]\nname = \"web-kit\"\nversion = \"1.0\"\nsource = { registry = \"https://pypi.org/simple\" }\n\
            dependencies = [{ name = \"leaf\" }]\n\n\
            [[package]]\nname = \"leaf\"\nversion = \"3.0\"\nsource = { registry = \"https://pypi.org/simple\" }\n";
        let env = "shop/.venv/lib/python3.14/site-packages";
        let folder = Folder::with(
            "python",
            &[
                (
                    "shop/pyproject.toml",
                    "[project]\nname = \"shop\"\ndependencies = [\"Web_Kit>=1\"]\n",
                ),
                ("shop/uv.lock", lock),
                (
                    &format!("{env}/web_kit-1.0.dist-info/METADATA"),
                    "Metadata-Version: 2.4\nName: Web_Kit\nVersion: 1.0\nLicense-Expression: BSD-3-Clause\n\
                     Requires-Dist: leaf (>=2)\nRequires-Dist: socks; extra == \"socks\"\n\nLicense: GPL-3.0\n",
                ),
                (
                    &format!("{env}/leaf-3.0.dist-info/METADATA"),
                    "Name: leaf\nVersion: 3.0\nLicense: See the file\n\
                     Classifier: License :: OSI Approved :: MIT License\n",
                ),
                (
                    &format!("{env}/pip-26.0.dist-info/METADATA"),
                    "Name: pip\nVersion: 26.0\n",
                ),
            ],
        );
        let expected = ["Web_Kit > leaf 3.0 | MIT", "Web_Kit 1.0 | BSD-3-Clause"];
        let lines = |w: &Whole| -> Vec<String> {
            let mut lines = told(w);
            lines
                .iter_mut()
                .for_each(|l| *l = l.replace("web-kit", "Web_Kit"));
            lines
        };
        assert_eq!(lines(&folder.whole()), expected);
        std::fs::remove_file(folder.0.join("shop/uv.lock")).unwrap();
        // The environment alone does not say what the manifest pins: the
        // version found is the one used.
        let w = folder.whole();
        assert_eq!(lines(&w), expected);
        assert!(w.short.is_empty());
    }

    #[test]
    fn a_go_project_is_told_with_its_indirect_modules() {
        let folder = Folder::with(
            "go",
            &[
                (
                    "shop/go.mod",
                    "module example.com/shop\n\nrequire (\n\tgithub.com/Nora/web v1.2.0\n\
                     \tgithub.com/nora/leaf v0.3.0 // indirect\n\texample.com/mine v0.0.0\n)\n\
                     replace example.com/mine => ../mine\n",
                ),
                ("go/github.com/!nora/web@v1.2.0/LICENSE", MIT),
                (
                    "go/github.com/nora/leaf@v0.3.0/COPYING",
                    "GNU AFFERO GENERAL PUBLIC LICENSE\nVersion 3, 19 November 2007",
                ),
            ],
        );
        let w = folder.whole();
        assert_eq!(
            told(&w),
            [
                "github.com/nora/leaf v0.3.0 | AGPL-3.0",
                "github.com/Nora/web v1.2.0 | MIT",
            ]
        );
        assert_eq!(w.parts[0].wanted, None);
        assert_eq!(w.parts[1].wanted.as_deref(), Some("v1.2.0"));
    }
}
