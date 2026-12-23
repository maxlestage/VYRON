//! Gives the program the commit it is built from (`build/origin.rs`). Here,
//! in the last crate, so that a commit builds this one again and no other.

#[path = "build/origin.rs"]
mod origin;

use std::path::Path;

fn main() {
    // A program of a rehearsal of a release trusts a trial key: none is ever
    // built where a version is made. Without the feature, the tag changes
    // nothing here.
    if std::env::var_os("CARGO_FEATURE_REHEARSAL").is_some() {
        println!("cargo::rerun-if-env-changed=GITHUB_REF");
        if std::env::var("GITHUB_REF").is_ok_and(|r| r.starts_with("refs/tags/")) {
            println!("cargo::error=a rehearsal program is never built for a tag");
            return;
        }
    }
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
