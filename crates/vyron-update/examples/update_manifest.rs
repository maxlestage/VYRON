//! Writes and signs the manifest of a release: what the CI runs.
//!
//! `cargo run -p vyron-update --example update_manifest -- FOLDER VERSION`
//! lists the files of FOLDER that update VYRON (`vyron-update.json`) and
//! signs it (`vyron-update.json.sig`) with the private key in the variable
//! `VYRON_UPDATE_KEY`. The key must be one VYRON trusts: a release signed
//! by another one would be refused by every VYRON. Every file VYRON updates
//! itself with must be there: people would be offered a version without one
//! for their system.
//!
//! `update_manifest --check` only says whether `VYRON_UPDATE_KEY` is a key
//! VYRON trusts, signing and checking a text with it.

use vyron_update::{MANIFEST, TRUSTED_KEYS, complete, trusted_key, write_manifest};

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let key = std::env::var("VYRON_UPDATE_KEY").unwrap_or_default();
    if key.trim().is_empty() {
        fail("VYRON_UPDATE_KEY is empty: the secret of the repository is not set");
    }
    let public =
        trusted_key(&key, TRUSTED_KEYS).unwrap_or_else(|e| fail(&format!("VYRON_UPDATE_KEY: {e}")));
    if args.first().map(String::as_str) == Some("--check") {
        println!("VYRON_UPDATE_KEY is the key {public}, which VYRON trusts");
        return;
    }
    let [folder, version] = args.as_slice() else {
        fail("usage: update_manifest FOLDER VERSION | --check");
    };
    let folder = std::path::Path::new(folder);
    let manifest = complete(folder, version)
        .and_then(|()| write_manifest(folder, version, &key))
        .unwrap_or_else(|e| fail(&e));
    let count: usize = manifest.files.values().map(|k| k.len()).sum();
    println!(
        "{MANIFEST}: {count} files for {} systems, signed by {public}",
        manifest.files.len()
    );
}
