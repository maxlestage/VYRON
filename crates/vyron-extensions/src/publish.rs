//! Puts an extension in a catalog: a folder with an index, `index.json`, and
//! the files of each extension beside it, that any website can serve as it is.
//! `vyron --publish-extension` is made of it; the catalog of VYRON is written
//! with the same files, and signed by its owner.

use crate::library::Package;
use crate::online::{Entry, FORMAT, Index, MOST_FILE, SIGNATURE_SUFFIX};
use crate::sandbox::Sandbox;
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
    let mut new = Index::of(std::slice::from_ref(&package)).extensions;
    let id = &package.manifest.id;
    if let Some(at) = index.extensions.iter().position(|one| one.id == *id) {
        let there = index.extensions.remove(at);
        let (before, after) = (&there.version, &package.manifest.version);
        if there.semver().is_some_and(|before| before > *after) {
            return Err(format!("{id} {before} is there: {after} is older"));
        }
        if *before == after.to_string() {
            return match new.first() == Some(&there) {
                true => Ok(package),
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
    for entry in &new {
        write_files(catalog, entry, &package)?;
    }
    index.extensions.append(&mut new);
    index.extensions.sort_by(|a, b| a.id.cmp(&b.id));
    // The index comes last: whoever reads it finds what it says.
    let (to, beside) = (catalog.join(INDEX), catalog.join("index.json.new"));
    std::fs::write(&beside, index.to_json())
        .and_then(|()| std::fs::rename(&beside, &to))
        .map_err(|e| format!("{}: {e}", to.display()))?;
    Ok(package)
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
