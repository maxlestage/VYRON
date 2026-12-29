//! What helps someone write an extension, before it is ever installed: a
//! first one to start from, its commands run on a file outside of VYRON, and
//! its folder looked at as when it is installed.
//!
//! `vyron --new-extension`, `--try-extension` and `--build-extension` are made
//! of it; to sign one is in [`crate::signature`].

use crate::library::{Files, InstallError, Package, Runner};
use crate::manifest::{MANIFEST, valid_id};
use crate::sandbox::{Reply, Request, RunError, Sandbox};
use std::io::Write;
use std::path::{Path, PathBuf};

/// What an extension is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One file, run as it is written.
    Rythme,
    /// A crate, with the SDK.
    Rust,
    /// A module of Go, with the SDK.
    Go,
}

/// The files of a first extension, by their names.
const RYTHME: [(&str, &str); 2] = [
    (MANIFEST, include_str!("author/rythme.toml")),
    ("main.ry", include_str!("author/main.ry")),
];
const RUST: [(&str, &str); 4] = [
    (MANIFEST, include_str!("author/module.toml")),
    ("Cargo.toml", include_str!("author/Cargo.toml.txt")),
    ("src/lib.rs", include_str!("author/lib.rs.txt")),
    (".gitignore", "/target\n"),
];
const GO: [(&str, &str); 4] = [
    (MANIFEST, include_str!("author/module.toml")),
    ("go.mod", "module {crate}\n\ngo 1.27\n"),
    ("main.go", include_str!("author/main.go.txt")),
    (".gitignore", "/build\n"),
];

/// Writes a first extension in this folder, made if it is not there; nothing
/// when something is in it already. It is called after its folder.
pub fn create(folder: &Path, kind: Kind) -> Result<(), String> {
    let said = |path: &Path, e: std::io::Error| format!("{}: {e}", path.display());
    let named = std::path::absolute(folder).map_err(|e| said(folder, e))?;
    let name = named.file_name().unwrap_or_default().to_string_lossy();
    let word = word(&name);
    let id = format!("me.{word}");
    if word.is_empty() || !valid_id(&id) {
        return Err(format!(
            "{name:?} cannot name an extension: letters without accents, digits and dashes, 40 at most"
        ));
    }
    match std::fs::read_dir(folder).map(|mut there| there.next().is_some()) {
        Ok(true) => {
            let folder = folder.display();
            return Err(format!("{folder} is not empty: nothing was written"));
        }
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(said(folder, e)),
        _ => {}
    }
    let (files, api) = match kind {
        Kind::Rythme => (&RYTHME[..], crate::api::RYTHME),
        Kind::Rust => (&RUST[..], crate::api::MODULE),
        Kind::Go => (&GO[..], crate::api::GO),
    };
    for (path, text) in files {
        let text = text
            .replace("{id}", &id)
            .replace("{name}", &title(&word))
            .replace("{crate}", &word)
            .replace("{api}", &api.to_string());
        let path = folder.join(path);
        let parent = path.parent().unwrap_or(folder);
        std::fs::create_dir_all(parent).map_err(|e| said(parent, e))?;
        // Never over a file that came meanwhile.
        let file = std::fs::File::create_new(&path);
        let written = file.and_then(|mut file| file.write_all(text.as_bytes()));
        written.map_err(|e| said(&path, e))?;
    }
    Ok(())
}

/// A name as an id has it: `My Words` gives `my-words`. Empty when it has a
/// letter an id has not.
fn word(name: &str) -> String {
    let known = |c: char| c.is_ascii_alphanumeric() || " -_".contains(c);
    if name.len() > 40 || !name.chars().all(known) {
        return String::new();
    }
    let name = name.to_ascii_lowercase().replace([' ', '_'], "-");
    let parts: Vec<&str> = name.split('-').filter(|part| !part.is_empty()).collect();
    // A crate is not named after a number.
    let word = parts.join("-");
    match word.starts_with(|c: char| c.is_ascii_lowercase()) {
        true => word,
        false => String::new(),
    }
}

/// How a name is shown: `my-words` gives `My words`.
fn title(word: &str) -> String {
    let words = word.replace('-', " ");
    let (first, rest) = words.split_at(1);
    first.to_uppercase() + rest
}

/// What a command answered when it was tried, and what it logged.
pub type Tried = (Result<Reply, RunError>, Vec<String>);

/// Runs a command of an extension that is not installed. What it keeps goes to
/// a folder erased with the answer, and nothing leaves for its service: as in
/// VYRON, but nothing stays.
pub fn try_out(
    sandbox: &Sandbox,
    folder: &Path,
    package: &Package,
    project: &Path,
    request: Request,
) -> Result<Tried, String> {
    let place = Scratch::new().map_err(|e| format!("no place to try it: {e}"))?;
    let runner = Runner::to_try(sandbox, folder, package, &place.0);
    let runner = runner.in_project(Some("tried".into()));
    Ok(runner.run_logged(Some(project), request))
}

/// A folder of its own, erased at the end.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> std::io::Result<Scratch> {
        // Two may be tried at the same time, by one program.
        let name = format!("vyron-try-{}", vyron_platform_core::TaskId::random()?);
        let place = std::env::temp_dir().join(name);
        // New, or nothing: never a folder of someone else.
        std::fs::create_dir(&place)?;
        Ok(Scratch(place))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The module Cargo says it made, on a line of its
/// `--message-format=json-render-diagnostics`: none on the other lines.
pub fn made_by_cargo(line: &[u8]) -> Option<PathBuf> {
    let line: serde_json::Value = serde_json::from_slice(line).ok()?;
    let files = line.get("filenames")?.as_array()?;
    let mut files = files.iter().filter_map(|file| file.as_str());
    let module = files.find(|file| file.ends_with(".wasm"))?;
    Some(PathBuf::from(module))
}

/// Puts the module just made beside its manifest, under the name it says, and
/// gives the extension of this folder.
pub fn take_module(sandbox: &Sandbox, folder: &Path, module: &Path) -> Result<Package, String> {
    let said = |path: &Path, e: std::io::Error| format!("{}: {e}", path.display());
    let bytes = std::fs::read(module).map_err(|e| said(module, e))?;
    let manifest = folder.join(MANIFEST);
    let manifest = std::fs::read_to_string(&manifest).map_err(|e| said(&manifest, e))?;
    let manifest = crate::Manifest::parse(&manifest).map_err(|e| e.to_string())?;
    if manifest.is_rythme() {
        return Err(format!(
            "its manifest says it is written in Rythme: main = {:?}",
            manifest.main
        ));
    }
    let to = folder.join(&manifest.main);
    std::fs::write(&to, &bytes).map_err(|e| said(&to, e))?;
    look(sandbox, folder)
}

/// The extension of a folder, looked at as when it is installed; but for its
/// signature, which is made last.
pub fn look(sandbox: &Sandbox, folder: &Path) -> Result<Package, String> {
    let read = Files::of_folder(folder).and_then(|files| files.unsigned().into_package(sandbox));
    read.map_err(|e| format!("{}: {e}", folder.display()))
}

/// Whether the extension of a folder has a signature that is not, or no
/// longer, that of its files.
pub fn is_badly_signed(sandbox: &Sandbox, folder: &Path) -> bool {
    let read = Package::from_folder(sandbox, folder);
    matches!(read, Err(InstallError::Signature(_)))
}
