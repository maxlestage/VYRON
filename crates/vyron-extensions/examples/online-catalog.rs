//! Writes the catalog online from the extensions of `extensions/`: its
//! index and the files of each, in a folder.
//!
//!     cargo run -p vyron-extensions --example online-catalog -- site/public/catalog
//!
//! A test checks that what is in `site/public/catalog` is what this writes.
//!
//! The index is signed (`index.json.sig`) with the key of the updates, in
//! the variable `VYRON_UPDATE_KEY`. Without it, the signature already
//! there is kept if the index did not change; else nothing is written.

use vyron_extensions::online::{SIGNATURE_SUFFIX, signed};
use vyron_update::{TRUSTED_KEYS, sign, verify};

use std::path::{Path, PathBuf};
use vyron_extensions::{Index, Package, Sandbox};

fn main() {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "site/public/catalog".into()),
    );
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions");
    let sandbox = Sandbox::new();
    let mut folders: Vec<PathBuf> = std::fs::read_dir(&root)
        .expect("the folder extensions/")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("extension.toml").is_file())
        .collect();
    folders.sort();
    let packages: Vec<Package> = folders
        .iter()
        .map(|f| {
            Package::from_folder(&sandbox, f).unwrap_or_else(|e| panic!("{}: {e}", f.display()))
        })
        .collect();
    let index = Index::of(&packages);
    let json = index.to_json();
    let signature_name = format!("index.json{SIGNATURE_SUFFIX}");
    let key = std::env::var("VYRON_UPDATE_KEY").unwrap_or_default();
    let signature = if key.trim().is_empty() {
        let kept = std::fs::read_to_string(out.join(&signature_name)).unwrap_or_default();
        if !verify(&signed(json.as_bytes()), &kept, TRUSTED_KEYS) {
            eprintln!("the index changed: run this again with VYRON_UPDATE_KEY to sign it");
            std::process::exit(1);
        }
        kept
    } else {
        let signature = sign(&signed(json.as_bytes()), &key).expect("a key");
        if !verify(&signed(json.as_bytes()), &signature, TRUSTED_KEYS) {
            eprintln!("VYRON_UPDATE_KEY is not a key VYRON trusts");
            std::process::exit(1);
        }
        signature
    };
    if out.exists() {
        std::fs::remove_dir_all(&out).expect("the old catalog removed");
    }
    for (entry, package) in index.extensions.iter().zip(sorted(&packages)) {
        let mut files = vec![
            (&entry.manifest.path, package.manifest_text.as_bytes()),
            (&entry.module.path, package.wasm.as_slice()),
        ];
        if let (Some(file), Some(readme)) = (&entry.readme, &package.readme) {
            files.push((&file.path, readme.as_bytes()));
        }
        if let (Some(file), Some(signature)) = (&entry.signature, &package.signature) {
            files.push((&file.path, signature.as_bytes()));
        }
        for (path, bytes) in files {
            let to = out.join(path);
            std::fs::create_dir_all(to.parent().expect("a folder")).expect("its folder");
            std::fs::write(&to, bytes).expect("written");
        }
    }
    std::fs::write(out.join("index.json"), &json).expect("the index written");
    std::fs::write(out.join(&signature_name), signature.trim()).expect("its signature written");
    println!("{}: {} extensions", out.display(), index.extensions.len());
}

/// The packages in the order of the index: by id.
fn sorted(packages: &[Package]) -> Vec<&Package> {
    let mut list: Vec<&Package> = packages.iter().collect();
    list.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    list
}
