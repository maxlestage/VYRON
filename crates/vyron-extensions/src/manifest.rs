//! What an extension says of itself: its `extension.toml`.
//!
//! ```toml
//! id = "vyron.case"
//! name = "Case"
//! version = "1.0.0"
//! description = "snake_case, camelCase, kebab-case…"
//! author = "VYRON"
//! vyron = ">=0.1"
//! permissions = ["editor.read", "editor.write"]
//!
//! [descriptions]
//! fr = "snake_case, camelCase, kebab-case…"
//!
//! [[commands]]
//! id = "snake"
//! title = "To snake_case"
//! titles = { fr = "En snake_case" }
//! ```

use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;

/// The version of VYRON, which extensions say they work with.
pub const VYRON_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The file an extension is described in.
pub const MANIFEST: &str = "extension.toml";

/// What an extension may do beyond answering a command with nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum Permission {
    /// Read the text of the editor: the selection, the whole document, its
    /// path in the project.
    #[serde(rename = "editor.read")]
    EditorRead,
    /// Replace the selection, or write at the caret.
    #[serde(rename = "editor.write")]
    EditorWrite,
    /// Read the files of the open project, and nothing outside it.
    #[serde(rename = "project.read")]
    ProjectRead,
    /// Show a message.
    #[serde(rename = "notify")]
    Notify,
}

impl Permission {
    /// Every permission, in the order they are shown.
    pub const ALL: [Permission; 4] = [
        Permission::EditorRead,
        Permission::EditorWrite,
        Permission::ProjectRead,
        Permission::Notify,
    ];

    /// Its name in `extension.toml`.
    pub fn key(self) -> &'static str {
        match self {
            Permission::EditorRead => "editor.read",
            Permission::EditorWrite => "editor.write",
            Permission::ProjectRead => "project.read",
            Permission::Notify => "notify",
        }
    }

    /// Its place in [`Permission::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }
}

/// A command an extension adds to the palette.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    /// What it is called by: given to the extension when it runs.
    pub id: String,
    /// Its title, in English.
    pub title: String,
    /// Its title in other languages, by code: `fr`, `es`.
    #[serde(default)]
    pub titles: BTreeMap<String, String>,
}

impl Command {
    /// Its title in a language, in English when it has none.
    pub fn title_in(&self, language: &str) -> &str {
        self.titles.get(language).unwrap_or(&self.title)
    }
}

/// An extension, as its `extension.toml` describes it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Who it is, unique: lowercase letters, digits, `-` and `.`; also
    /// the name of its folder.
    pub id: String,
    /// Its name, in English.
    pub name: String,
    /// Its name in other languages, by code.
    #[serde(default)]
    pub names: BTreeMap<String, String>,
    /// Its version.
    pub version: semver::Version,
    /// What it does, in English.
    #[serde(default)]
    pub description: String,
    /// What it does in other languages, by code.
    #[serde(default)]
    pub descriptions: BTreeMap<String, String>,
    /// Who made it.
    #[serde(default)]
    pub author: String,
    /// The versions of VYRON it works with: any when absent.
    #[serde(default)]
    pub vyron: Option<semver::VersionReq>,
    /// Its WebAssembly module, beside the manifest.
    #[serde(default = "default_main")]
    pub main: String,
    /// What it may do.
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// The commands it adds.
    #[serde(default)]
    pub commands: Vec<Command>,
}

fn default_main() -> String {
    "extension.wasm".into()
}

/// Why a manifest is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    /// It is not a manifest: the message of the parser.
    Unreadable(String),
    /// Its id is empty, too long or has other characters.
    BadId(String),
    /// It needs another version of VYRON: what it asks for.
    Incompatible(String),
    /// Its module is not a plain file name beside the manifest.
    BadMain(String),
    /// It has no command, or two with the same id, or one without a title.
    BadCommands,
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ManifestError::Unreadable(e) => write!(f, "{MANIFEST}: {e}"),
            ManifestError::BadId(id) => write!(f, "invalid id: {id:?}"),
            ManifestError::Incompatible(req) => {
                write!(f, "needs VYRON {req}, this is {VYRON_VERSION}")
            }
            ManifestError::BadMain(main) => write!(f, "invalid module: {main:?}"),
            ManifestError::BadCommands => f.write_str("no command, or invalid commands"),
        }
    }
}

impl Manifest {
    /// Reads a manifest and checks that this VYRON can run it.
    pub fn parse(text: &str) -> Result<Manifest, ManifestError> {
        let manifest: Manifest =
            toml::from_str(text).map_err(|e| ManifestError::Unreadable(e.message().to_owned()))?;
        if !valid_id(&manifest.id) {
            return Err(ManifestError::BadId(manifest.id));
        }
        if manifest.main.is_empty()
            || manifest.main.starts_with('.')
            || manifest.main.contains(['/', '\\', ':'])
        {
            return Err(ManifestError::BadMain(manifest.main));
        }
        let mut ids: Vec<&str> = manifest.commands.iter().map(|c| c.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        if manifest.commands.is_empty()
            || ids.len() != manifest.commands.len()
            || manifest
                .commands
                .iter()
                .any(|c| c.id.trim().is_empty() || c.title.trim().is_empty())
        {
            return Err(ManifestError::BadCommands);
        }
        if let Some(req) = &manifest.vyron {
            // The version of this crate, which a test reads.
            let this = semver::Version::parse(VYRON_VERSION);
            if !this.is_ok_and(|this| req.matches(&this)) {
                return Err(ManifestError::Incompatible(req.to_string()));
            }
        }
        Ok(manifest)
    }

    /// Its name in a language, in English when it has no translation.
    pub fn name_in(&self, language: &str) -> &str {
        self.names.get(language).unwrap_or(&self.name)
    }

    /// What it does in a language, in English when it has no translation.
    pub fn description_in(&self, language: &str) -> &str {
        self.descriptions.get(language).unwrap_or(&self.description)
    }

    /// Whether it may do something.
    pub fn may(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }

    /// Its permissions, once each, in the order of [`Permission::ALL`].
    pub fn permissions_sorted(&self) -> Vec<Permission> {
        let mut list = self.permissions.clone();
        list.sort_unstable();
        list.dedup();
        list
    }
}

/// Whether an id may name an extension, and its folder.
pub fn valid_id(id: &str) -> bool {
    (3..=64).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && !id.contains("..")
        && !id.ends_with('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"
id = "vyron.case"
name = "Case"
version = "1.2.0"
description = "Change the case"
vyron = ">=0.1"
permissions = ["editor.read", "editor.write", "editor.read"]

[names]
fr = "Casse"

[descriptions]
fr = "Changer la casse"

[[commands]]
id = "snake"
title = "To snake_case"
titles = { fr = "En snake_case" }
"#;

    #[test]
    fn the_version_of_vyron_is_one_semver_reads() {
        // Read at each check of an extension's needs: an unreadable one
        // would refuse them all.
        assert!(semver::Version::parse(VYRON_VERSION).is_ok());
    }

    #[test]
    fn reads_a_manifest() {
        let m = Manifest::parse(GOOD).unwrap();
        assert_eq!(m.id, "vyron.case");
        assert_eq!(m.version, semver::Version::new(1, 2, 0));
        assert_eq!(m.main, "extension.wasm");
        assert_eq!(m.description_in("fr"), "Changer la casse");
        assert_eq!((m.name_in("fr"), m.name_in("es")), ("Casse", "Case"));
        assert_eq!(m.description_in("es"), "Change the case");
        assert_eq!(m.commands[0].title_in("fr"), "En snake_case");
        assert_eq!(m.commands[0].title_in("es"), "To snake_case");
        assert_eq!(
            m.permissions_sorted(),
            [Permission::EditorRead, Permission::EditorWrite]
        );
        assert!(m.may(Permission::EditorWrite) && !m.may(Permission::Notify));
    }

    #[test]
    fn refuses_what_it_cannot_trust() {
        let with = |from: &str, to: &str| Manifest::parse(&GOOD.replace(from, to));
        assert!(matches!(
            with("vyron.case", "../etc"),
            Err(ManifestError::BadId(_))
        ));
        assert!(matches!(
            with("vyron.case", "Vyron"),
            Err(ManifestError::BadId(_))
        ));
        assert!(matches!(
            with(">=0.1", ">=99"),
            Err(ManifestError::Incompatible(_))
        ));
        assert!(matches!(
            with("description =", "main = \"../x.wasm\"\ndescription ="),
            Err(ManifestError::BadMain(_))
        ));
        assert!(matches!(
            with("\"editor.write\"", "\"network\""),
            Err(ManifestError::Unreadable(_))
        ));
        assert!(matches!(
            with("title = \"To snake_case\"", "title = \"\""),
            Err(ManifestError::BadCommands)
        ));
        assert!(matches!(
            Manifest::parse("id = \"a.b\"\nname = \"x\"\nversion = \"1.0.0\""),
            Err(ManifestError::BadCommands)
        ));
    }
}
