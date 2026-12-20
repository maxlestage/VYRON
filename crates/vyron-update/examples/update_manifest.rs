//! Writes and signs the manifest of a release: what the CI runs.
//!
//! `cargo run -p vyron-update --example update_manifest -- FOLDER VERSION`
//! lists the files of FOLDER that update VYRON (`vyron-update.json`) and
//! signs it (`vyron-update.json.sig`) with the private key in the variable
//! `VYRON_UPDATE_KEY`. The key must be one VYRON trusts: a release signed
//! by another one would be refused by every VYRON.
//!
//! `update_manifest --check` only says whether `VYRON_UPDATE_KEY` is a key
//! VYRON trusts, signing and checking a text with it.

use vyron_update::{MANIFEST, SIGNATURE, TRUSTED_KEYS, manifest_of, public_key, sign, verify};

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
    let public = public_key(&key).unwrap_or_else(|e| fail(&e));
    if !TRUSTED_KEYS.contains(&public.as_str()) {
        fail(&format!(
            "the key of VYRON_UPDATE_KEY ({public}) is not in TRUSTED_KEYS"
        ));
    }
    let signature = sign(b"VYRON", &key).unwrap_or_else(|e| fail(&e));
    if !verify(b"VYRON", &signature, TRUSTED_KEYS) {
        fail("a signature made with VYRON_UPDATE_KEY does not check");
    }
    if args.first().map(String::as_str) == Some("--check") {
        println!("VYRON_UPDATE_KEY is the key {public}, which VYRON trusts");
        return;
    }
    let [folder, version] = args.as_slice() else {
        fail("usage: update_manifest FOLDER VERSION | --check");
    };
    let folder = std::path::Path::new(folder);
    let manifest = manifest_of(folder, version).unwrap_or_else(|e| fail(&e));
    if manifest.files.is_empty() {
        fail(&format!(
            "no file of version {version} in {}",
            folder.display()
        ));
    }
    let mut json = serde_json::to_string_pretty(&manifest).unwrap_or_else(|e| fail(&e.to_string()));
    json.push('\n');
    let signature = sign(json.as_bytes(), &key).unwrap_or_else(|e| fail(&e));
    for (name, text) in [(MANIFEST, json.as_str()), (SIGNATURE, signature.as_str())] {
        if let Err(e) = std::fs::write(folder.join(name), text) {
            fail(&format!("{name}: {e}"));
        }
    }
    let count: usize = manifest.files.values().map(|k| k.len()).sum();
    println!(
        "{MANIFEST}: {count} files for {} systems, signed by {public}",
        manifest.files.len()
    );
}
