//! Reads the language servers from `servers.toml` and writes them
//! as code: nothing is read when VYRON runs. A mistake in the file stops
//! the build, with the server and the key named.

#[path = "build/servers.rs"]
mod servers;

use std::path::Path;

fn main() {
    println!("cargo::rerun-if-changed=build/servers.rs");
    println!("cargo::rerun-if-changed=servers.toml");
    let text = std::fs::read_to_string("servers.toml").expect("servers.toml is readable");
    match servers::code(&text) {
        Ok(code) => {
            let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
            std::fs::write(Path::new(&out).join("servers.rs"), code).expect("OUT_DIR is writable");
        }
        Err(errors) => {
            for e in errors {
                println!("cargo::error={e}");
            }
            std::process::exit(1);
        }
    }
}
