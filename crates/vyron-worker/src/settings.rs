//! What a worker keeps in its folder: its place on the server and its key,
//! and `worker.toml`, where its owner names the projects it works for.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use vyron_collaboration::client::{Account, Client};
use vyron_collaboration::proof::DeviceKey;
use vyron_collaboration::remote::same_remote;
use vyron_core::safe_file::{self, How};

/// The settings of its owner.
pub const FILE: &str = "worker.toml";
/// Its place on the server, and its key.
pub const PLACE: &str = "place.json";

/// What is written in the folder of a new worker.
pub const FIRST: &str = "\
# The projects this worker works for. It takes the project from its Git
# address with the rights of the account that starts it, and runs what the
# project says: give it a computer, or an account, that holds nothing else.
#
# [[project]]
# address = \"https://git.example.com/nora/shop.git\"
#
# The keys its steps ask for, by their name. No other project gets them.
# [project.keys]
# SHOP_TOKEN = \"...\"
";

/// The settings.
#[derive(Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Settings {
    /// The projects it works for.
    pub project: Vec<Project>,
}

/// A project it works for.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    /// The address of its repository.
    pub address: String,
    /// The keys of its steps.
    #[serde(default)]
    pub keys: BTreeMap<String, String>,
}

impl std::fmt::Debug for Project {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let keys: Vec<&String> = self.keys.keys().collect();
        write!(f, "Project({}, {keys:?})", self.address)
    }
}

impl Settings {
    /// Reads those of a folder.
    pub fn read(folder: &Path) -> Result<Settings, String> {
        let path = folder.join(FILE);
        let said = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let text = std::fs::read_to_string(&path).map_err(|e| said(&e))?;
        // What is wrong is said without its line: there may be a key in it.
        toml::from_str(&text).map_err(|e| said(&e.message()))
    }

    /// The project at this address, when it works for it.
    pub fn of(&self, address: &str) -> Option<&Project> {
        let mut all = self.project.iter();
        all.find(|one| same_remote(&one.address, address))
    }
}

/// Its place on the server.
#[derive(Serialize, Deserialize)]
struct Place {
    version: u32,
    web: String,
    server: String,
    called: String,
    person: String,
    device: String,
    key: String,
}

/// Keeps its place, for the one who runs it alone.
pub fn keep(folder: &Path, account: &Account, key: &DeviceKey) -> Result<(), String> {
    let place = Place {
        version: 1,
        web: account.web.clone(),
        server: account.server.to_string(),
        called: account.called.clone(),
        person: account.person.to_string(),
        device: account.device.to_string(),
        key: key.secret().to_owned(),
    };
    let text = serde_json::to_string_pretty(&place).map_err(|e| e.to_string())?;
    alone(&folder.join(PLACE), &text)
}

/// Writes the settings of a new worker. Its owner puts keys in them: nobody
/// else reads them.
pub fn first(folder: &Path) -> Result<(), String> {
    let path = folder.join(FILE);
    match path.exists() {
        true => Ok(()),
        false => alone(&path, FIRST),
    }
}

fn alone(path: &Path, text: &str) -> Result<(), String> {
    let how = How {
        private: true,
        previous: false,
    };
    let kept = safe_file::write(path, text.as_bytes(), how, |_| true);
    kept.map_err(|e| format!("{}: {e}", path.display()))
}

/// Who asks the server.
pub fn client(folder: &Path) -> Result<Client, String> {
    let path = folder.join(PLACE);
    let wrong = || format!("{} is damaged: join the server again", path.display());
    let text = std::fs::read_to_string(&path).map_err(|_| {
        format!(
            "{} is not there: vyron-worker join makes it",
            path.display()
        )
    })?;
    let place: Place = serde_json::from_str(&text).map_err(|_| wrong())?;
    let account = Account {
        server: place.server.parse().map_err(|_| wrong())?,
        person: place.person.parse().map_err(|_| wrong())?,
        device: place.device.parse().map_err(|_| wrong())?,
        web: place.web,
        called: place.called,
    };
    let key = DeviceKey::read(&place.key).map_err(|_| wrong())?;
    Client::new(account, key).map_err(|_| wrong())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_works_for_the_projects_its_owner_names_and_no_other() {
        let first: Settings = toml::from_str(FIRST).unwrap();
        assert!(first.project.is_empty(), "a new worker works for nobody");
        let text = "[[project]]\naddress = \"https://git.example.com/nora/shop.git\"\n\
                    [project.keys]\nSHOP_TOKEN = \"made-up\"\n\
                    [[project]]\naddress = \"git@example.com:nora/site\"\n";
        let settings: Settings = toml::from_str(text).unwrap();
        let shop = settings.of("https://GIT.example.com/nora/shop").unwrap();
        assert_eq!(shop.keys["SHOP_TOKEN"], "made-up");
        assert!(!format!("{settings:?}", settings = settings.project).contains("made-up"));
        assert!(settings.of("ssh://git@example.com/nora/site.git").is_some());
        for other in [
            "https://git.example.com/nora/shop-2.git",
            "https://git.example.com/mallory/shop.git",
            "https://evil.example/nora/shop.git",
            "",
        ] {
            assert!(settings.of(other).is_none(), "{other}");
        }
        assert!(toml::from_str::<Settings>("projects = []").is_err());
    }
}
