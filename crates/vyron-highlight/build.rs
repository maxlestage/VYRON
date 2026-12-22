//! Reads the languages VYRON colours from `languages.toml` and writes their
//! rules as code: nothing is read when VYRON runs. A mistake in the file stops
//! the build, with the language and the setting named.

#[path = "build/languages.rs"]
mod languages;

use std::path::Path;

fn main() {
    println!("cargo::rerun-if-changed=build/languages.rs");
    println!("cargo::rerun-if-changed=languages.toml");
    let text = std::fs::read_to_string("languages.toml").expect("languages.toml is readable");
    match languages::code(&text) {
        Ok(code) => {
            let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
            std::fs::write(Path::new(&out).join("languages.rs"), code)
                .expect("OUT_DIR is writable");
        }
        Err(errors) => {
            for e in errors {
                println!("cargo::error={e}");
            }
            std::process::exit(1);
        }
    }
}
