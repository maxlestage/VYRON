//! What an extension says of itself: its `extension.toml`.
//!
//! ```toml
//! id = "vyron.case"
//! name = "Case"
//! version = "1.0.0"
//! description = "snake_case, camelCase, kebab-case…"
//! author = "VYRON"
//! vyron = ">=0.1"
//! api = "1.0"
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
//!
//! With `api = "1.3"`, a command may run by itself: `on = ["save"]`, for the
//! documents of `languages = ["python"]` only, or of any. The permission
//! `on.save` is then asked for with the others.
//!
//! With `api = "1.4"` and the permission `panel`, `panel = "show"` names the
//! command that describes the panel of the extension ([`crate::panel`]), and
//! a command with `palette = false` is only run from it.
//!
//! With `api = "1.7"`, `[needs]` names the extensions this one needs
//! ([`crate::needs`]), and `category` where the catalog puts it.
//!
//! With `api = "1.9"`, `[[themes]]` are the themes it brings, each written as
//! those of a person are. One that brings nothing else has no command, no
//! module and no permission.

use crate::api::{API, Api, FIRST, MOMENTS, NEEDS, PANELS, RYTHME, SERVICE, STORAGE, Side, THEMES};
use crate::service::Service;
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use vyron_settings::{ThemeFile, ThemeSet};

/// The most themes an extension may bring.
pub const MOST_THEMES: usize = 20;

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
    /// Keep texts from one command to the next, apart from what any other
    /// extension keeps ([`crate::storage`]).
    #[serde(rename = "storage")]
    Storage,
    /// Run a command by itself when the person opens a file.
    #[serde(rename = "on.open")]
    OnOpen,
    /// Run a command by itself when the person saves a file.
    #[serde(rename = "on.save")]
    OnSave,
    /// Show a panel beside the code, under its name ([`crate::panel`]).
    #[serde(rename = "panel")]
    Panel,
    /// Talk to one service, at the address its manifest says
    /// ([`crate::service`]).
    #[serde(rename = "service")]
    Service,
}

impl Permission {
    /// Every permission, in the order they are shown.
    pub const ALL: [Permission; 9] = [
        Permission::EditorRead,
        Permission::EditorWrite,
        Permission::ProjectRead,
        Permission::Notify,
        Permission::Storage,
        Permission::OnOpen,
        Permission::OnSave,
        Permission::Panel,
        Permission::Service,
    ];

    /// Its name in `extension.toml`.
    pub fn key(self) -> &'static str {
        match self {
            Permission::EditorRead => "editor.read",
            Permission::EditorWrite => "editor.write",
            Permission::ProjectRead => "project.read",
            Permission::Notify => "notify",
            Permission::Storage => "storage",
            Permission::OnOpen => "on.open",
            Permission::OnSave => "on.save",
            Permission::Panel => "panel",
            Permission::Service => "service",
        }
    }

    /// Its place in [`Permission::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }
}

/// Where the catalog puts an extension.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, serde::Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    /// What it adds is seen: a panel, a form.
    Ui,
    /// It works on the text and the files: it checks, counts, rewrites.
    #[default]
    Engine,
    /// It joins VYRON to something else: a service, a tool.
    Platform,
}

impl Category {
    /// Every category, in the order they are shown.
    pub const ALL: [Category; 3] = [Category::Ui, Category::Engine, Category::Platform];

    /// Its place in [`Category::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }
}

/// When a command runs by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub enum Moment {
    /// The person opened a file.
    #[serde(rename = "open")]
    Open,
    /// The person saved a file.
    #[serde(rename = "save")]
    Save,
}

impl Moment {
    /// The permission it needs.
    pub fn permission(self) -> Permission {
        match self {
            Moment::Open => Permission::OnOpen,
            Moment::Save => Permission::OnSave,
        }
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
    /// When it runs by itself, on the whole document: never, when empty.
    #[serde(default)]
    pub on: Vec<Moment>,
    /// The documents it runs by itself for, by their language in small
    /// letters, as a command is given it: any, when empty.
    #[serde(default)]
    pub languages: Vec<String>,
    /// Whether it is in the palette: with a panel, some are only run from it.
    #[serde(default = "yes")]
    pub palette: bool,
}

fn yes() -> bool {
    true
}

impl Command {
    /// Its title in a language, in English when it has none.
    pub fn title_in(&self, language: &str) -> &str {
        self.titles.get(language).unwrap_or(&self.title)
    }

    /// Whether it runs by itself at this moment, for a document in this
    /// language.
    fn runs_at(&self, moment: Moment, language: &str) -> bool {
        self.on.contains(&moment)
            && (self.languages.is_empty() || self.languages.iter().any(|l| l == language))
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
    /// The version of the interface it was made for: the first, 1.0,
    /// when absent. Its module must say the same.
    #[serde(default = "first_api")]
    pub api: Api,
    /// What it runs, beside the manifest: its WebAssembly module, or its
    /// program in Rythme, by its ending `.ry`.
    #[serde(default = "default_main")]
    pub main: String,
    /// What it may do.
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// The command that describes its panel, by its id: none without one.
    #[serde(default)]
    pub panel: Option<String>,
    /// The one service it talks to: none without one.
    #[serde(default)]
    pub service: Option<Service>,
    /// Where the catalog puts it: by what it may do, when it does not say.
    #[serde(default)]
    pub category: Option<Category>,
    /// The other extensions it needs, by their ids, and the versions that do.
    #[serde(default)]
    pub needs: BTreeMap<String, semver::VersionReq>,
    /// The commands it adds.
    #[serde(default)]
    pub commands: Vec<Command>,
    /// The themes it brings.
    #[serde(default)]
    pub themes: Vec<ThemeFile>,
}

fn first_api() -> Api {
    FIRST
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
    /// It was made for a version of the interface this VYRON does not
    /// offer: which.
    Api(Api),
    /// Its module is not a plain file name beside the manifest.
    BadMain(String),
    /// Its program is in Rythme, for a version of the interface that had
    /// none: which. An older VYRON would take it for a broken module.
    NoRythme(Api),
    /// It asks for the permission `storage`, for a version of the interface
    /// that had none: which. An older VYRON could not read its manifest.
    NoStorage(Api),
    /// One of its commands runs by itself, or it asks for that permission,
    /// for a version of the interface that had none: which.
    NoMoments(Api),
    /// It shows a panel, or asks for that permission, for a version of the
    /// interface that had none: which.
    NoPanels(Api),
    /// It has a panel without the permission for it, or the permission and no
    /// panel, or the command that describes it is not one of its own.
    BadPanel,
    /// It says a service, or asks for that permission, for a version of the
    /// interface that had none: which.
    NoService(Api),
    /// It says a service without the permission for it, or the permission and
    /// no service.
    BadService,
    /// It says what it needs, or its category, for a version of the interface
    /// that had none: which.
    NoNeeds(Api),
    /// It needs itself, or what cannot be the id of an extension: which.
    BadNeed(String),
    /// One of its commands runs by itself without the permission for it.
    Unasked(Permission),
    /// It brings themes, for a version of the interface that had none: which.
    NoThemes(Api),
    /// One of its themes is not one: its name, and why.
    BadTheme(String, String),
    /// It has no command, or two with the same id, or one without a title; or
    /// it only brings themes, and asks for more than that.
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
            ManifestError::Api(wants) => api_mismatch(f, *wants),
            ManifestError::BadMain(main) => write!(f, "invalid module: {main:?}"),
            ManifestError::NoRythme(api) => write!(
                f,
                "extension API {api} has no extension in Rythme: write api = \"{RYTHME}\""
            ),
            ManifestError::NoStorage(api) => write!(
                f,
                "extension API {api} has no permission storage: write api = \"{STORAGE}\""
            ),
            ManifestError::NoMoments(api) => write!(
                f,
                "extension API {api} has no command that runs by itself: write api = \"{MOMENTS}\""
            ),
            ManifestError::NoPanels(api) => write!(
                f,
                "extension API {api} has no panel: write api = \"{PANELS}\""
            ),
            ManifestError::BadPanel => f.write_str(
                "a panel needs the permission \"panel\", and panel = \"…\", the command that describes it",
            ),
            ManifestError::NoService(api) => write!(
                f,
                "extension API {api} has no service: write api = \"{SERVICE}\""
            ),
            ManifestError::BadService => f.write_str(
                "a service needs the permission \"service\", and [service] with its address",
            ),
            ManifestError::NoNeeds(api) => write!(
                f,
                "extension API {api} has no needs nor category: write api = \"{NEEDS}\""
            ),
            ManifestError::BadNeed(id) => write!(f, "invalid need: {id:?}"),
            ManifestError::Unasked(p) => write!(
                f,
                "a command runs by itself: write the permission \"{}\"",
                p.key()
            ),
            ManifestError::NoThemes(api) => write!(
                f,
                "extension API {api} has no themes: write api = \"{THEMES}\""
            ),
            ManifestError::BadTheme(name, why) => write!(f, "theme {name:?}: {why}"),
            ManifestError::BadCommands => f.write_str("no command, or invalid commands"),
        }
    }
}

/// Why an extension made for `wants` does not run here, and what to
/// update.
pub(crate) fn api_mismatch(f: &mut fmt::Formatter<'_>, wants: Api) -> fmt::Result {
    match wants.to_update(API) {
        Some(Side::Extension) => write!(
            f,
            "made for extension API {wants}, which this VYRON (API {API}) no longer runs: update the extension"
        ),
        _ => write!(
            f,
            "made for extension API {wants}, this VYRON offers API {API}: update VYRON"
        ),
    }
}

impl Manifest {
    /// Reads a manifest and checks that this VYRON can run it.
    pub fn parse(text: &str) -> Result<Manifest, ManifestError> {
        // The version of the interface first: a later one may have fields
        // this VYRON does not know, and then what to update is what
        // matters.
        let loose: toml::Table =
            toml::from_str(text).map_err(|e| ManifestError::Unreadable(e.message().to_owned()))?;
        if let Some(api) = loose
            .get("api")
            .and_then(|v| v.as_str())
            .and_then(Api::parse)
            && !api.runs_on(API)
        {
            return Err(ManifestError::Api(api));
        }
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
        if manifest.is_rythme() && manifest.api < RYTHME {
            return Err(ManifestError::NoRythme(manifest.api));
        }
        if manifest.may(Permission::Storage) && manifest.api < STORAGE {
            return Err(ManifestError::NoStorage(manifest.api));
        }
        let alone = |c: &Command| !c.on.is_empty() || !c.languages.is_empty();
        let asks = [Permission::OnOpen, Permission::OnSave]
            .iter()
            .any(|p| manifest.may(*p));
        if manifest.api < MOMENTS && (asks || manifest.commands.iter().any(alone)) {
            return Err(ManifestError::NoMoments(manifest.api));
        }
        let panel = manifest.panel.as_deref();
        let shows = manifest.may(Permission::Panel);
        let hidden = manifest.commands.iter().any(|c| !c.palette);
        // One nothing would run.
        let lost = |c: &Command| !c.palette && !shows && c.on.is_empty();
        if manifest.api < PANELS && (panel.is_some() || shows || hidden) {
            return Err(ManifestError::NoPanels(manifest.api));
        }
        let known = |id: &str| manifest.commands.iter().any(|c| c.id == id);
        if panel.is_some() != shows
            || !panel.is_none_or(known)
            || manifest.commands.iter().any(lost)
        {
            return Err(ManifestError::BadPanel);
        }
        let service = manifest.service.is_some();
        let talks = manifest.may(Permission::Service);
        if manifest.api < SERVICE && (service || talks) {
            return Err(ManifestError::NoService(manifest.api));
        }
        if service != talks {
            return Err(ManifestError::BadService);
        }
        if manifest.api < NEEDS && (manifest.category.is_some() || !manifest.needs.is_empty()) {
            return Err(ManifestError::NoNeeds(manifest.api));
        }
        let bad = |id: &&String| !valid_id(id) || **id == manifest.id;
        if let Some(id) = manifest.needs.keys().find(bad) {
            return Err(ManifestError::BadNeed(id.clone()));
        }
        let mut moments = manifest.commands.iter().flat_map(|c| &c.on);
        if let Some(moment) = moments.find(|m| !manifest.may(m.permission())) {
            return Err(ManifestError::Unasked(moment.permission()));
        }
        manifest.check_themes()?;
        let mut ids: Vec<&str> = manifest.commands.iter().map(|c| c.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        // One that runs nothing brings themes, and asks for nothing.
        let nothing = manifest.themes.is_empty()
            || !manifest.permissions.is_empty()
            || manifest.main != default_main();
        if (!manifest.runs() && nothing)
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

    /// Whether each theme it brings is one, with a name of its own.
    fn check_themes(&self) -> Result<(), ManifestError> {
        if self.themes.is_empty() {
            return Ok(());
        }
        if self.api < THEMES {
            return Err(ManifestError::NoThemes(self.api));
        }
        let bad = |name: &str, why: &str| {
            let name = name.chars().take(60).collect();
            Err(ManifestError::BadTheme(name, why.to_owned()))
        };
        let mut names = HashSet::new();
        for (i, theme) in self.themes.iter().enumerate() {
            let name = &theme.name;
            if i == MOST_THEMES {
                return bad(name, &format!("an extension brings {MOST_THEMES} at most"));
            }
            let long = name.chars().count() > 60 || name.contains(char::is_control);
            if name.trim().is_empty() || long {
                return bad(name, "a name has 1 to 60 characters, on one line");
            }
            if !names.insert(name) {
                return bad(name, "it brings two of this name");
            }
        }
        let (mut all, own) = (ThemeSet::built_in(), &self.name);
        match all.bring(&self.themes, own) {
            Ok(()) => Ok(()),
            Err((name, why)) => bad(&name, &why),
        }
    }

    /// Whether it runs something: one that only brings themes has no module.
    pub fn runs(&self) -> bool {
        !self.commands.is_empty()
    }

    /// Its name in a language, in English when it has no translation.
    pub fn name_in(&self, language: &str) -> &str {
        self.names.get(language).unwrap_or(&self.name)
    }

    /// What it does in a language, in English when it has no translation.
    pub fn description_in(&self, language: &str) -> &str {
        self.descriptions.get(language).unwrap_or(&self.description)
    }

    /// Where the catalog puts it. One that does not say is of the platform when
    /// it talks to a service, of the interface when it shows a panel or only
    /// brings themes.
    pub fn category(&self) -> Category {
        self.category.unwrap_or(match () {
            _ if self.may(Permission::Service) => Category::Platform,
            _ if self.may(Permission::Panel) || !self.runs() => Category::Ui,
            _ => Category::Engine,
        })
    }

    /// Whether it is written in Rythme, and not a module of its own.
    pub fn is_rythme(&self) -> bool {
        self.main.ends_with(".ry")
    }

    /// Whether it may do something.
    pub fn may(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }

    /// Its commands that run by themselves at this moment, for a document in
    /// this language.
    pub fn alone(&self, moment: Moment, language: &str) -> impl Iterator<Item = &Command> {
        self.commands
            .iter()
            .filter(move |c| c.runs_at(moment, language))
    }

    /// Its permissions, once each, in the order of [`Permission::ALL`].
    pub fn permissions_sorted(&self) -> Vec<Permission> {
        let mut list = self.permissions.clone();
        list.sort_unstable();
        list.dedup();
        list
    }
}

/// Whether an id may name an extension, and its folder, on every system:
/// Windows keeps some names for itself, with an ending too (`nul.clock`).
pub fn valid_id(id: &str) -> bool {
    (3..=64).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && !id.contains("..")
        && !id.ends_with('.')
        && !is_reserved(id)
}

/// Whether Windows takes this id, in small letters, for a device: what is
/// before its first point says it.
fn is_reserved(id: &str) -> bool {
    let first = id.split('.').next().unwrap_or_default();
    let numbered = first.strip_prefix("com").or(first.strip_prefix("lpt"));
    ["con", "prn", "aux", "nul"].contains(&first)
        || numbered.is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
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
    fn says_which_interface_it_was_made_for() {
        assert_eq!(Manifest::parse(GOOD).unwrap().api, FIRST);
        let with = |api: &str| {
            Manifest::parse(&GOOD.replace("vyron = ", &format!("api = {api:?}\nvyron = ")))
        };
        assert_eq!(with("1.0").unwrap().api, Api { major: 1, minor: 0 });
        assert_eq!(with(&API.to_string()).unwrap().api, API);
        let later_minor = Api {
            minor: API.minor + 1,
            ..API
        };
        let next_major = Api {
            major: API.major + 1,
            minor: 0,
        };
        let older_major = Api { major: 0, minor: 9 };
        for (api, update) in [
            (later_minor, "update VYRON"),
            (next_major, "update VYRON"),
            (older_major, "update the extension"),
        ] {
            let refused = with(&api.to_string()).unwrap_err();
            assert_eq!(refused, ManifestError::Api(api));
            let message = refused.to_string();
            assert!(
                message.contains(&format!("made for extension API {api}")),
                "{message}"
            );
            assert!(message.ends_with(update), "{message}");
        }
        assert!(matches!(with("one"), Err(ManifestError::Unreadable(_))));
    }

    #[test]
    fn a_later_interface_is_told_before_what_this_vyron_cannot_read() {
        // A later version may add fields, or change them: what to update
        // is said, not that the manifest is unreadable.
        let later = Api {
            minor: API.minor + 1,
            ..API
        };
        let next = Api {
            major: API.major + 1,
            minor: 0,
        };
        for api in [later, next] {
            let text = GOOD.replace(
                "vyron = ",
                &format!("api = \"{api}\"\nfuture = true\nvyron = "),
            );
            assert_eq!(Manifest::parse(&text), Err(ManifestError::Api(api)));
            let text =
                format!("api = \"{api}\"\nid = \"a.b\"\nname = \"x\"\nversion = \"1.0.0\"\n");
            assert_eq!(Manifest::parse(&text), Err(ManifestError::Api(api)));
        }
        // What this VYRON runs is still read strictly.
        let text = GOOD.replace(
            "vyron = ",
            &format!("api = \"{API}\"\nfuture = true\nvyron = "),
        );
        assert!(matches!(
            Manifest::parse(&text),
            Err(ManifestError::Unreadable(_))
        ));
    }

    #[test]
    fn what_keeps_something_says_an_interface_that_can() {
        let with = |api: &str| {
            let text = GOOD.replace("vyron = ", &format!("api = {api:?}\nvyron = "));
            Manifest::parse(&text.replace("\"editor.write\"", "\"storage\""))
        };
        assert!(with("1.2").unwrap().may(Permission::Storage));
        let refused = with("1.1").unwrap_err();
        assert_eq!(refused, ManifestError::NoStorage(RYTHME));
        assert!(refused.to_string().ends_with("write api = \"1.2\""));
    }

    #[test]
    fn a_command_runs_by_itself_only_when_it_says_so_and_asks_for_it() {
        let with = |api: &str, permission: &str, more: &str| {
            let text = GOOD.replace("vyron = ", &format!("api = {api:?}\nvyron = "));
            let text = text.replace("\"editor.write\"", permission);
            Manifest::parse(&format!("{text}\n{more}"))
        };
        let on = "on = [\"save\"]\nlanguages = [\"python\"]";
        let good = with("1.3", "\"on.save\"", on).unwrap();
        let runs = |moment, language: &str| good.alone(moment, language).count();
        assert_eq!(runs(Moment::Save, "python"), 1);
        assert_eq!(runs(Moment::Save, "rust"), 0);
        assert_eq!(runs(Moment::Open, "python"), 0);
        let any = with("1.3", "\"on.save\"", "on = [\"save\"]").unwrap();
        assert_eq!(any.alone(Moment::Save, "").count(), 1);

        let refused = with("1.3", "\"on.open\"", on).unwrap_err();
        assert_eq!(refused, ManifestError::Unasked(Permission::OnSave));
        assert!(refused.to_string().ends_with("the permission \"on.save\""));
        for (permission, more) in [("\"on.save\"", ""), ("\"notify\"", on)] {
            let refused = with("1.2", permission, more).unwrap_err();
            assert_eq!(refused, ManifestError::NoMoments(STORAGE));
            assert!(refused.to_string().ends_with("write api = \"1.3\""));
        }
    }

    #[test]
    fn a_panel_is_described_by_a_command_and_asked_for() {
        let with = |api: &str, permission: &str, panel: &str, more: &str| {
            let text = GOOD.replace("vyron = ", &format!("api = {api:?}\n{panel}\nvyron = "));
            let text = text.replace("\"editor.write\"", permission);
            Manifest::parse(&format!("{text}\n{more}"))
        };
        let (asks, panel) = ("\"panel\"", "panel = \"snake\"");
        let hidden = "palette = false";
        let good = with("1.4", asks, panel, hidden).unwrap();
        assert_eq!(good.panel.as_deref(), Some("snake"));
        assert!(!good.commands[0].palette);
        assert!(with("1.4", asks, panel, "").unwrap().commands[0].palette);

        for (permission, panel, more) in [
            (asks, "", ""),
            ("\"notify\"", panel, ""),
            (asks, "panel = \"kebab\"", ""),
            // A command nothing could run.
            ("\"notify\"", "", hidden),
        ] {
            let refused = with("1.4", permission, panel, more).unwrap_err();
            assert_eq!(refused, ManifestError::BadPanel, "{permission} {panel}");
            let older = with("1.3", permission, panel, more).unwrap_err();
            assert_eq!(older, ManifestError::NoPanels(MOMENTS));
            assert!(older.to_string().ends_with("write api = \"1.4\""));
        }
    }

    /// The folder of an extension has its id for a name, on every system.
    #[test]
    fn an_id_is_never_a_name_that_windows_keeps() {
        for id in ["nul.clock", "con", "aux.a.b", "prn.x", "com1.case", "lpt9"] {
            assert!(!valid_id(id), "{id}");
            let named = Manifest::parse(&GOOD.replace("vyron.case", id));
            assert!(matches!(named, Err(ManifestError::BadId(_))), "{id}");
        }
        for id in ["null.clock", "console", "com10.case", "com.nora", "a.nul"] {
            assert!(valid_id(id), "{id}");
        }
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
