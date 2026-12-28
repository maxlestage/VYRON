//! The extensions that come with VYRON, built from `extensions/` with its
//! SDK or written in Rythme, ready to be installed without a network.

use crate::library::{InstallError, Library, Package};
use crate::manifest::Manifest;
use crate::sandbox::Sandbox;

macro_rules! entry {
    ($name:literal, $main:literal) => {
        (
            include_str!(concat!("../../../extensions/", $name, "/extension.toml")),
            include_bytes!(concat!("../../../extensions/", $name, "/", $main)).as_slice(),
        )
    };
}

/// Their manifests, and their modules or programs.
const ENTRIES: [(&str, &[u8]); 4] = [
    entry!("case", "extension.wasm"),
    entry!("encode", "extension.wasm"),
    entry!("lists", "main.ry"),
    entry!("stats", "extension.wasm"),
];

/// Whether these files are those of an extension that comes with VYRON: one
/// installed before VYRON kept who answers for it is known so.
pub(crate) fn has(manifest: &str, main: &[u8]) -> bool {
    ENTRIES.contains(&(manifest, main))
}

/// Whether an extension that is installed has a newer version here: only their
/// manifests are read, for it is asked when VYRON starts.
pub fn is_newer(library: &Library) -> bool {
    ENTRIES.iter().any(|(manifest, _)| {
        Manifest::parse(manifest).is_ok_and(|there| {
            let installed = library.get(&there.id).filter(|e| !e.modified);
            installed.is_some_and(|e| e.manifest.version < there.version)
        })
    })
}

/// The extensions of the catalog, checked; but for the programs in Rythme,
/// that a test checks: what runs them is not made ready to show a list.
pub fn catalog(sandbox: &Sandbox) -> Vec<Result<Package, InstallError>> {
    ENTRIES
        .iter()
        .map(|(manifest, main)| {
            let package = Package::unchecked(manifest, main.to_vec(), None)?;
            if !package.manifest.is_rythme() {
                sandbox
                    .check(&package.wasm, &package.manifest)
                    .map_err(InstallError::Module)?;
            }
            Ok(package.vouched())
        })
        .collect()
}
