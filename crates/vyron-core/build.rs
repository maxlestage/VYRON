//! Reads the texts of each language from `locales/<tag>.toml` and writes them
//! as `Strings` statics, checked against the fields of `Strings` in
//! `src/i18n.rs`: a key missing, unknown or of another shape stops the build
//! with its file and key named.

#[path = "build/locales.rs"]
mod locales;

use std::path::Path;

/// The languages: their tag, the name of their static, and its doc.
const LOCALES: [(&str, &str, &str); 3] = [
    ("fr", "FR", "Les textes en français."),
    ("en", "EN", "The texts in English."),
    ("es", "ES", "Los textos en español."),
];

fn main() {
    println!("cargo::rerun-if-changed=src/i18n.rs");
    println!("cargo::rerun-if-changed=build/locales.rs");
    println!("cargo::rerun-if-changed=locales");
    let source = std::fs::read_to_string("src/i18n.rs").expect("src/i18n.rs is readable");
    let fields = locales::fields(&source);
    let mut code = String::new();
    let mut errors = Vec::new();
    for (tag, name, doc) in LOCALES {
        let path = format!("locales/{tag}.toml");
        println!("cargo::rerun-if-changed={path}");
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => {
                errors.push(format!("{path}: {e}"));
                continue;
            }
        };
        match locales::locale(tag, name, doc, &text, &fields) {
            Ok(s) => code.push_str(&s),
            Err(e) => errors.extend(e),
        }
    }
    if !errors.is_empty() {
        for e in &errors {
            println!("cargo::error={e}");
        }
        std::process::exit(1);
    }
    let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    std::fs::write(Path::new(&out).join("locales.rs"), code).expect("OUT_DIR is writable");
}
