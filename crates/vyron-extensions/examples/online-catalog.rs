//! Writes the catalog online from the extensions of `extensions/`: its
//! index and the files of each, in a folder.
//!
//!     cargo run -p vyron-extensions --example online-catalog -- site/public/catalog
//!
//! A test checks that what is in `site/public/catalog` is what this writes.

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
        for (path, bytes) in files {
            let to = out.join(path);
            std::fs::create_dir_all(to.parent().expect("a folder")).expect("its folder");
            std::fs::write(&to, bytes).expect("written");
        }
    }
    std::fs::write(out.join("index.json"), index.to_json()).expect("the index written");
    println!("{}: {} extensions", out.display(), index.extensions.len());
}

/// The packages in the order of the index: by id.
fn sorted(packages: &[Package]) -> Vec<&Package> {
    let mut list: Vec<&Package> = packages.iter().collect();
    list.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    list
}
