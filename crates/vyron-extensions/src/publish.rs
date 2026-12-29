//! Puts an extension in a catalog: a folder with an index, `index.json`, and
//! the files of each extension beside it, that any website can serve as it is.
//! `vyron --publish-extension` is made of it; the catalog of VYRON is written
//! with the same files, and signed by its owner.

use crate::library::Package;
use crate::online::{Entry, FORMAT, Index, MOST_FILE, SIGNATURE_SUFFIX, Withdrawn};
use crate::sandbox::Sandbox;
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read};
use std::path::Path;

/// The name of the index of a catalog, at its root.
pub const INDEX: &str = "index.json";

/// Writes the files of an extension in a catalog, where its entry says.
pub fn write_files(catalog: &Path, entry: &Entry, package: &Package) -> Result<(), String> {
    let mut files = vec![
        (&entry.manifest, package.manifest_text.as_bytes()),
        (&entry.module, package.wasm.as_slice()),
    ];
    if let (Some(file), Some(readme)) = (&entry.readme, &package.readme) {
        files.push((file, readme.as_bytes()));
    }
    if let (Some(file), Some(signature)) = (&entry.signature, &package.signature) {
        files.push((file, signature.as_bytes()));
    }
    for (file, bytes) in files {
        let to = catalog.join(&file.path);
        let said = |e: std::io::Error| format!("{}: {e}", to.display());
        std::fs::create_dir_all(to.parent().unwrap_or(catalog)).map_err(said)?;
        std::fs::write(&to, bytes).map_err(said)?;
    }
    Ok(())
}

/// Puts the extension of a folder in a catalog, made if it is not there: the
/// one put there, and nothing else changed. A version once there never
/// changes, and no other author takes its place: it is signed, and whoever has
/// it would be refused what another key signs.
pub fn publish(sandbox: &Sandbox, extension: &Path, catalog: &Path) -> Result<Package, String> {
    let package = Package::from_folder(sandbox, extension)
        .map_err(|e| format!("{}: {e}", extension.display()))?;
    if package.signature.is_none() {
        return Err(format!(
            "{} is not signed, and anyone could take its place: sign it first, with vyron --sign-extension",
            extension.display()
        ));
    }
    let mut index = read(catalog)?;
    if place(sandbox, &index, &package, catalog)? == Place::There {
        return Ok(package);
    }
    let mut new = Index::of(std::slice::from_ref(&package)).extensions;
    index.extensions.retain(|one| one.id != package.manifest.id);
    for entry in &new {
        write_files(catalog, entry, &package)?;
    }
    index.extensions.append(&mut new);
    index.extensions.sort_by(|a, b| a.id.cmp(&b.id));
    // The index comes last: whoever reads it finds what it says.
    write(catalog, &index)?;
    Ok(package)
}

/// Where an extension would go in a catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// It is not there yet.
    New,
    /// After the version that is there.
    After,
    /// It is there, the same.
    There,
}

/// Where an extension goes in a catalog, or why it does not: a version once
/// there never changes, and no other author takes its place.
pub fn place(
    sandbox: &Sandbox,
    index: &Index,
    package: &Package,
    catalog: &Path,
) -> Result<Place, String> {
    let (id, after) = (&package.manifest.id, &package.manifest.version);
    let there = index.extensions.iter().find(|one| one.id == *id);
    if let Some(there) = there {
        let before = &there.version;
        if there.semver().is_some_and(|before| before > *after) {
            return Err(format!("{id} {before} is there: {after} is older"));
        }
        if *before == after.to_string() {
            let same = Index::of(std::slice::from_ref(package)).extensions;
            return match same.first() == Some(there) {
                true => Ok(Place::There),
                false => Err(format!(
                    "{id} {before} is there with other files: change its version"
                )),
            };
        }
        let get = |path: &str, most: usize| read_file(&catalog.join(path), most);
        let old = there
            .download(sandbox, "./index.json", &get)
            .map_err(|e| format!("{id} {before}, which is there, cannot be read: {e}"))?;
        if !package.signer.may_replace(false, &old.signer) {
            return Err(format!(
                "{id} {before} is there, signed with another key: those who have it would be refused this one"
            ));
        }
    }
    if let Some(back) = index.withdrawn(id, after) {
        return Err(format!(
            "{id} {after} was withdrawn ({}): change its version",
            back.why
        ));
    }
    Ok(match there {
        Some(_) => Place::After,
        None => Place::New,
    })
}

/// Takes an extension back from a catalog: it is not offered any more, and
/// whoever has this version, or one before, is told why. A later version can
/// be published. Its name and its version.
pub fn withdraw(id: &str, catalog: &Path, why: &str) -> Result<(String, String), String> {
    let why = why.trim();
    if why.is_empty() {
        return Err("say why: it is shown to whoever has it".into());
    }
    let mut index = read(catalog)?;
    let Some(at) = index.extensions.iter().position(|one| one.id == id) else {
        return Err(match index.withdrawn.iter().find(|one| one.id == id) {
            Some(back) => format!("{id} is withdrawn already: {}", back.why),
            None => format!("{id} is not in {}", catalog.display()),
        });
    };
    let there = index.extensions.remove(at);
    index.withdrawn.retain(|one| one.id != id);
    index.withdrawn.push(Withdrawn {
        id: id.to_owned(),
        versions: format!("<={}", there.version),
        why: why.to_owned(),
        whys: BTreeMap::new(),
    });
    index.withdrawn.sort_by(|a, b| a.id.cmp(&b.id));
    write(catalog, &index)?;
    Ok((there.name, there.version))
}

/// What the catalog of VYRON takes back: its `extensions/withdrawn.toml`, a
/// table `[[withdrawn]]` for each.
pub fn withdrawn(text: &str) -> Result<Vec<Withdrawn>, String> {
    #[derive(serde::Deserialize)]
    struct All {
        #[serde(default)]
        withdrawn: Vec<Withdrawn>,
    }
    let all: All = toml::from_str(text).map_err(|e| e.to_string())?;
    for one in &all.withdrawn {
        let readable = semver::VersionReq::parse(&one.versions).is_ok();
        if !(one.versions.is_empty() || readable) || one.why.trim().is_empty() {
            return Err(format!("{}: its versions, or why, cannot be read", one.id));
        }
    }
    Ok(all.withdrawn)
}

/// Writes the index of a catalog, whole or not at all.
fn write(catalog: &Path, index: &Index) -> Result<(), String> {
    let (to, beside) = (catalog.join(INDEX), catalog.join("index.json.new"));
    std::fs::write(&beside, index.to_json())
        .and_then(|()| std::fs::rename(&beside, &to))
        .map_err(|e| format!("{}: {e}", to.display()))
}

/// The index of a catalog; an empty one for a folder that is not there, or is
/// empty.
fn read(catalog: &Path) -> Result<Index, String> {
    let shown = catalog.display();
    if catalog.join(format!("{INDEX}{SIGNATURE_SUFFIX}")).exists() {
        return Err(format!(
            "{shown} is signed: only who has its key can change it"
        ));
    }
    let index = catalog.join(INDEX);
    match std::fs::read_dir(catalog).map(|mut there| there.next().is_some()) {
        Ok(true) if index.exists() => {
            let bytes = read_file(&index, MOST_FILE)?;
            Index::parse(&bytes).map_err(|e| format!("{}: {e}", index.display()))
        }
        Ok(true) => Err(format!("{shown} is not empty, and is not a catalog")),
        Err(e) if e.kind() != ErrorKind::NotFound => Err(format!("{shown}: {e}")),
        _ => Ok(Index {
            format: FORMAT,
            extensions: Vec::new(),
            withdrawn: Vec::new(),
        }),
    }
}

/// A file of a catalog, of at most `most` bytes and one more: what is larger
/// is then seen.
fn read_file(path: &Path, most: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(most as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(bytes)
}
