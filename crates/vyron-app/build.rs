//! Gives the program the commit it is built from (`build/origin.rs`). Here,
//! in the last crate, so that a commit builds this one again and no other.

#[path = "build/origin.rs"]
mod origin;

use std::path::Path;

fn main() {
    println!("cargo::rerun-if-changed=build/origin.rs");
    println!("cargo::rerun-if-env-changed={}", origin::COMMIT);
    println!("cargo::rerun-if-env-changed={}", origin::DATE);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for file in origin::watched(&root) {
        println!("cargo::rerun-if-changed={}", file.display());
    }
    match origin::of(&root, |name| std::env::var(name).ok()) {
        Ok(found) => {
            // Empty, the program says that it does not know.
            let (commit, date, given) = found
                .map(|o| (o.commit, o.date, o.given))
                .unwrap_or_default();
            println!("cargo::rustc-env=VYRON_BUILT_COMMIT={commit}");
            println!("cargo::rustc-env=VYRON_BUILT_DATE={date}");
            println!("cargo::rustc-env=VYRON_BUILT_GIVEN={given}");
        }
        Err(e) => println!("cargo::error={e}"),
    }
}
