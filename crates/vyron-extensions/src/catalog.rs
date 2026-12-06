//! The extensions that come with VYRON, built from `extensions/` with its
//! SDK, ready to be installed without a network.

use crate::library::{InstallError, Package};
use crate::sandbox::Sandbox;

macro_rules! entry {
    ($name:literal) => {
        (
            include_str!(concat!("../../../extensions/", $name, "/extension.toml")),
            include_bytes!(concat!("../../../extensions/", $name, "/extension.wasm")).as_slice(),
        )
    };
}

/// Their manifests and modules.
const ENTRIES: [(&str, &[u8]); 3] = [entry!("case"), entry!("encode"), entry!("stats")];

/// The extensions of the catalog, checked.
pub fn catalog(sandbox: &Sandbox) -> Vec<Result<Package, InstallError>> {
    ENTRIES
        .iter()
        .map(|(manifest, wasm)| Package::new(sandbox, manifest, wasm.to_vec(), None))
        .collect()
}
