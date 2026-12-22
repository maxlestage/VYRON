//! `servers.toml` is checked when VYRON is built: a mistake is an error that
//! names the server and the key.

#[path = "../build/servers.rs"]
mod servers;

use servers::code;
use vyron_core::Language;

const REAL: &str = include_str!("../servers.toml");

/// The real file with one passage changed.
fn with(from: &str, to: &str) -> String {
    assert!(REAL.contains(from), "{from}");
    REAL.replacen(from, to, 1)
}

#[test]
fn every_language_is_there() {
    let code = code(REAL).unwrap();
    for language in Language::ALL {
        let name = format!("Language::{language:?}");
        let times = code
            .split(|c: char| !c.is_alphanumeric() && c != ':')
            .filter(|word| *word == name)
            .count();
        assert_eq!(times, 1, "{name}");
    }
}

#[test]
fn the_servers_of_a_language_keep_the_order_of_the_file() {
    let names: Vec<&str> = vyron_lsp::servers::for_language(Language::Python)
        .iter()
        .map(|s| s.name)
        .collect();
    assert_eq!(names, ["Pyright", "basedpyright", "pylsp"]);
}

#[test]
fn a_mistake_names_the_server_and_the_key() {
    for (from, to, error) in [
        (
            "program = \"gopls\"\n",
            "",
            "servers.toml, gopls: `program` must be a text",
        ),
        (
            "program = \"gopls\"",
            "program = \"gopls\"\nargz = []",
            "servers.toml, gopls: `argz` is unknown",
        ),
        (
            "mac = \"brew install llvm\"",
            "macos = \"brew install llvm\"",
            "servers.toml, clangd: `macos` is not a system",
        ),
        (
            "markers = [\"Cargo.toml\"]",
            "markers = \"Cargo.toml\"",
            "servers.toml, rust-analyzer: `markers` must be a list of texts",
        ),
        (
            "none = [\n",
            "none = [\n    \"Rust\",\n",
            "servers.toml: Rust is in `none`, and there twice or with a server",
        ),
        (
            "languages = [\"Rust\"]",
            "languages = [\"Rust\", \"Rust\"]",
            "servers.toml, rust-analyzer: Rust is there twice",
        ),
        (
            "name = \"basedpyright\"",
            "name = \"Pyright\"",
            "servers.toml, Pyright: Python is there twice",
        ),
        (
            "install = \"npm install -g pyright\"",
            "install = \"\"",
            "servers.toml, Pyright: `install` must be a command, or one by system",
        ),
    ] {
        assert_eq!(code(&with(from, to)).unwrap_err(), [error]);
    }
}

#[test]
fn the_servers_are_tables() {
    let text = REAL.split("\n[[server]]\n").next().unwrap();
    assert_eq!(
        code(text).unwrap_err(),
        ["servers.toml: `server` must be tables, `[[server]]`"]
    );
}
