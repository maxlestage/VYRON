//! The packages a project gives to others: what its manifests say of them,
//! and the registry each goes to. Those marked as not to be published are not
//! told. Nothing is run and nothing is asked here.

use crate::scan::{folders, normalize, read};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use toml::Table;

/// Where the packages of a language are given to others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Registry {
    /// Rust, with Cargo: crates.io, or one that the manifest names.
    Crates,
    /// JavaScript: npm, or the one that the settings of npm name.
    Npm,
    /// Python: PyPI.
    PyPi,
}

/// A package that its project gives to others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// Where it goes.
    pub registry: Registry,
    /// Its name there.
    pub name: String,
    /// Its version; none when it is made from the tag.
    pub version: Option<String>,
    /// Its folder.
    pub folder: PathBuf,
    /// The folder of what it is a part of (a workspace), itself when it is
    /// alone.
    pub whole: PathBuf,
    /// The registry that its manifest names, when it is not the usual one: a
    /// name for Cargo, an address for npm.
    pub place: Option<String>,
    /// The names of what it uses.
    pub uses: BTreeSet<String>,
    /// Whether something of the project makes it ready before it is packed:
    /// the script `prepublishOnly` of npm.
    pub prepares: bool,
    /// Whether its manifest says under which word it is given: npm asks for
    /// one when it is a version to try.
    pub tagged: bool,
}

/// The packages of the project at `root` that can be published, by registry
/// and by name; a package after those it uses.
pub fn packages(root: &Path) -> Vec<Package> {
    let all = folders(root);
    let found = |of: fn(&Path, &Path) -> Option<Package>| {
        let found = all.iter().filter_map(move |folder| of(folder, root));
        in_order(found.collect())
    };
    let mut told = found(cargo);
    told.extend(found(npm));
    told.extend(found(python));
    told
}

/// A package after those of the list it uses, else by name.
fn in_order(mut left: Vec<Package>) -> Vec<Package> {
    left.sort_by(|a, b| a.name.cmp(&b.name));
    let mut told: Vec<Package> = Vec::new();
    while !left.is_empty() {
        let free = |one: &Package| !left.iter().any(|other| one.uses.contains(&other.name));
        // Two that use each other: the first by name.
        let next = left.iter().position(free).unwrap_or(0);
        told.push(left.remove(next));
    }
    told
}

fn table(path: &Path) -> Option<Table> {
    read(path)?.parse().ok()
}

fn text(value: Option<&toml::Value>) -> Option<String> {
    Some(value?.as_str()?.to_owned())
}

/// The folder of the workspace that a crate is in, and what it says.
fn workspace(folder: &Path, root: &Path) -> Option<(PathBuf, Table)> {
    let up = folder.ancestors().take_while(|up| up.starts_with(root));
    up.filter_map(|up| Some((up.to_path_buf(), table(&up.join("Cargo.toml"))?)))
        .find(|(_, said)| said.contains_key("workspace"))
}

fn cargo(folder: &Path, root: &Path) -> Option<Package> {
    let said = table(&folder.join("Cargo.toml"))?;
    let package = said.get("package")?.as_table()?;
    let whole = workspace(folder, root);
    // What it leaves to its workspace is said there.
    let field = |name: &str| {
        let here = package.get(name)?;
        match here.get("workspace") {
            Some(_) => whole
                .as_ref()?
                .1
                .get("workspace")?
                .get("package")?
                .get(name),
            None => Some(here),
        }
    };
    let place = match field("publish") {
        None | Some(toml::Value::Boolean(true)) => None,
        Some(toml::Value::Array(places)) => {
            let mut places = places.iter().filter_map(toml::Value::as_str);
            let first = places.clone().next()?;
            let usual = places.any(|place| place == "crates-io");
            (!usual).then(|| first.to_owned())
        }
        Some(_) => return None,
    };
    let uses = |table: &Table| -> Vec<String> {
        let kinds = ["dependencies", "build-dependencies", "dev-dependencies"];
        let all = kinds.iter().filter_map(|kind| table.get(*kind)?.as_table());
        all.flatten()
            .map(|(name, said)| text(said.get("package")).unwrap_or_else(|| name.clone()))
            .collect()
    };
    Some(Package {
        registry: Registry::Crates,
        name: text(package.get("name"))?,
        version: Some(text(field("version"))?),
        folder: folder.to_path_buf(),
        uses: uses(&said).into_iter().collect(),
        whole: whole.map_or_else(|| folder.to_path_buf(), |(whole, _)| whole),
        place,
        prepares: false,
        tagged: false,
    })
}

fn npm(folder: &Path, _: &Path) -> Option<Package> {
    let said: Value = serde_json::from_str(&read(&folder.join("package.json"))?).ok()?;
    if said.get("private").is_some_and(|private| private != false) {
        return None;
    }
    let field = |name: &str| Some(said.get(name)?.as_str()?.to_owned());
    let name = field("name")?;
    let config = said.get("publishConfig");
    let asked = |key: &str| Some(config?.get(key)?.as_str()?.to_owned());
    let scope = name.split_once('/').map(|(scope, _)| scope);
    let scoped = scope.and_then(|scope| asked(&format!("{scope}:registry")));
    let kinds = ["dependencies", "peerDependencies", "optionalDependencies"];
    let uses = kinds.iter().filter_map(|kind| said.get(*kind)?.as_object());
    Some(Package {
        registry: Registry::Npm,
        version: Some(field("version")?),
        folder: folder.to_path_buf(),
        whole: folder.to_path_buf(),
        place: scoped.or_else(|| asked("registry")),
        uses: uses.flatten().map(|(name, _)| name.clone()).collect(),
        prepares: said
            .get("scripts")
            .is_some_and(|all| all.get("prepublishOnly").is_some()),
        tagged: asked("tag").is_some(),
        name,
    })
}

fn python(folder: &Path, _: &Path) -> Option<Package> {
    let said = table(&folder.join("pyproject.toml"))?;
    let tool = |name: &str| said.get("tool")?.get(name);
    let off = |value: Option<&toml::Value>| value.and_then(toml::Value::as_bool) == Some(false);
    let apart = off(tool("poetry").and_then(|poetry| poetry.get("package-mode")))
        || off(tool("uv").and_then(|uv| uv.get("package")));
    // Without it nothing says how it is made: it is a program, not a package.
    if apart || !said.contains_key("build-system") {
        return None;
    }
    let project = said.get("project").or_else(|| tool("poetry"))?;
    let list = |name: &str| {
        let list = project.get(name).and_then(toml::Value::as_array);
        let list = list.into_iter().flatten();
        list.filter_map(toml::Value::as_str).map(str::to_owned)
    };
    if list("classifiers").any(|line| line.starts_with("Private ::")) {
        return None;
    }
    let version = text(project.get("version"));
    if version.is_none() && !list("dynamic").any(|name| name == "version") {
        return None;
    }
    Some(Package {
        registry: Registry::PyPi,
        name: text(project.get("name"))?,
        version,
        folder: folder.to_path_buf(),
        whole: folder.to_path_buf(),
        place: None,
        uses: BTreeSet::new(),
        prepares: false,
        tagged: false,
    })
}

/// The name of a package of Python in that of the files it is made into.
pub fn in_a_file(name: &str) -> String {
    normalize(name).replace('-', "_")
}

#[cfg(test)]
mod tests;
