//! What this computer keeps of the server of a team: which one, who the person
//! is there, and which of their projects they share. The key is in the
//! keychain, never here.
//!
//! What was last put together with the others is kept beside, one file for
//! each workspace: with it, what is written without a connection goes with
//! what the others wrote, and is not taken for something they erased.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;
use vyron_core::safe_file::{self, Found, Held, How, Parsed};

/// The version of the file, and the last this one reads.
const VERSION: u32 = 1;
/// How long another window has to finish writing it.
const LOCKED: Duration = Duration::from_millis(500);
/// It names a server and people: only for the person.
const HOW: How = How {
    private: true,
    previous: true,
};

/// The name of the file, beside the state of VYRON.
pub const TEAM: &str = "team.json";

/// What a newer VYRON keeps, written again as it is.
type Unknown = serde_json::Map<String, serde_json::Value>;

/// The place of the person on the server of a team.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TeamPlace {
    version: u32,
    /// The address of the server.
    pub web: String,
    /// Its identity.
    pub server: String,
    /// Its name.
    pub called: String,
    /// Who the person is there.
    pub person: String,
    /// Which computer this is there.
    pub device: String,
    /// Whether the others see which file the person looks at.
    pub shows_file: bool,
    /// Whether their console shows what goes on here, and may answer it.
    pub shows_work: bool,
    /// The projects they share, by their folder.
    pub projects: BTreeMap<String, SharedProject>,
    /// What this VYRON does not know.
    #[serde(flatten)]
    rest: Unknown,
}

/// A project that is shared.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharedProject {
    /// The workspace it is, on the server.
    pub workspace: String,
    /// The number of the last thing heard of it.
    pub heard: u64,
    /// What this VYRON does not know.
    #[serde(flatten)]
    rest: Unknown,
}

fn parse(bytes: &[u8]) -> Parsed<TeamPlace> {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return Parsed::Bad;
    };
    if safe_file::is_newer(&value, VERSION) {
        return Parsed::Newer;
    }
    serde_json::from_value(value).map_or(Parsed::Bad, Parsed::Good)
}

impl TeamPlace {
    /// The place on this server.
    pub fn new(web: &str, server: &str, called: &str, person: &str, device: &str) -> TeamPlace {
        TeamPlace {
            version: VERSION,
            web: web.to_owned(),
            server: server.to_owned(),
            called: called.to_owned(),
            person: person.to_owned(),
            device: device.to_owned(),
            ..TeamPlace::default()
        }
    }

    /// Reads it; none when the person joined no server, or when the file
    /// cannot be read here.
    pub fn load(path: &Path) -> Option<TeamPlace> {
        match safe_file::read(path, HOW, parse) {
            Found::Good(place) | Found::Previous(place) => Some(place),
            _ => None,
        }
    }

    /// Writes it, in place of any other.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let _held = Held::lock(path, LOCKED)?;
        self.put(path)
    }

    fn put(&self, path: &Path) -> io::Result<()> {
        if matches!(safe_file::peek(path, parse), Ok(Some(Parsed::Newer))) {
            return Err(io::Error::from(io::ErrorKind::Unsupported));
        }
        let mut text = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        text.push('\n');
        let good = |there: &[u8]| matches!(parse(there), Parsed::Good(_));
        safe_file::write(path, text.as_bytes(), HOW, good)
    }

    /// Changes it as it is now: another window may have written meanwhile.
    /// What it is then; none when the person left the server in another one.
    pub fn change(
        path: &Path,
        change: impl FnOnce(&mut TeamPlace),
    ) -> io::Result<Option<TeamPlace>> {
        let _held = Held::lock(path, LOCKED)?;
        let Some(mut place) = TeamPlace::load(path) else {
            return Ok(None);
        };
        let before = place.clone();
        change(&mut place);
        if place != before {
            place.put(path)?;
        }
        Ok(Some(place))
    }

    /// The person leaves the server: nothing of it stays here.
    pub fn forget(path: &Path) -> io::Result<()> {
        let _held = Held::lock(path, LOCKED)?;
        let mut files = vec![path.to_path_buf(), safe_file::previous_of(path)];
        let bases = std::fs::read_dir(folder(path)).into_iter().flatten();
        files.extend(bases.flatten().map(|file| file.path()));
        for file in files {
            match std::fs::remove_file(&file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }

    /// The workspace of a project, when it is shared.
    pub fn of(&self, project: &Path) -> Option<&SharedProject> {
        self.projects.get(&*project.to_string_lossy())
    }

    /// Shares a project, or stops.
    pub fn share(&mut self, project: &Path, workspace: Option<&str>) {
        let project = project.to_string_lossy().into_owned();
        match workspace {
            Some(workspace) => {
                let shared = SharedProject {
                    workspace: workspace.to_owned(),
                    ..SharedProject::default()
                };
                self.projects.insert(project, shared);
            }
            None => {
                self.projects.remove(&project);
            }
        }
    }

    /// Keeps the number of the last thing heard.
    pub fn heard(&mut self, project: &Path, number: u64) {
        if let Some(shared) = self.projects.get_mut(&*project.to_string_lossy()) {
            shared.heard = shared.heard.max(number);
        }
    }
}

/// The folder of what was put together.
fn folder(path: &Path) -> PathBuf {
    path.with_file_name("team")
}

/// The file of one of them. The name of a workspace is made of letters that
/// go anywhere; anything else has no file.
fn base(path: &Path, workspace: &str, document: &str) -> Option<PathBuf> {
    let good = |text: &str| {
        let letters = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        !text.is_empty() && text.bytes().all(letters)
    };
    (good(workspace) && good(document))
        .then(|| folder(path).join(format!("{workspace}.{document}.json")))
}

/// What a document held when it was last put together with the others.
pub fn put_together(path: &Path, workspace: &str, document: &str) -> Option<String> {
    std::fs::read_to_string(base(path, workspace, document)?).ok()
}

/// Keeps that.
pub fn keep_put_together(
    path: &Path,
    workspace: &str,
    document: &str,
    text: &str,
) -> io::Result<()> {
    let to = base(path, workspace, document)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let how = How {
        private: true,
        previous: false,
    };
    safe_file::write(&to, text.as_bytes(), how, |_| true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let name = format!("vyron-team-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn two_windows_share_their_projects_and_leaving_leaves_nothing() {
        let folder = folder("share");
        let path = folder.join(TEAM);
        assert_eq!(TeamPlace::load(&path), None);
        assert_eq!(TeamPlace::change(&path, |_| {}).unwrap(), None);
        TeamPlace::new("https://team.example.com", "s-1", "The shop", "p-1", "d-1")
            .save(&path)
            .unwrap();
        // One window for each project: neither erases what the other did.
        let (shop, site) = (Path::new("/p/shop"), Path::new("/p/site"));
        TeamPlace::change(&path, |place| place.share(shop, Some("w-1"))).unwrap();
        TeamPlace::change(&path, |place| place.share(site, Some("w-2"))).unwrap();
        TeamPlace::change(&path, |place| place.heard(shop, 7)).unwrap();
        TeamPlace::change(&path, |place| place.heard(shop, 5)).unwrap();
        let place = TeamPlace::load(&path).unwrap();
        assert_eq!(place.of(shop).unwrap().heard, 7);
        assert_eq!(place.of(site).unwrap().workspace, "w-2");
        assert_eq!(place.of(Path::new("/p")), None);

        keep_put_together(&path, "w-1", "notes", "{}").unwrap();
        assert_eq!(put_together(&path, "w-1", "notes").as_deref(), Some("{}"));
        assert_eq!(put_together(&path, "w-2", "notes"), None);
        for bad in ["../x", "", "W", "a/b"] {
            assert!(
                keep_put_together(&path, bad, "notes", "{}").is_err(),
                "{bad}"
            );
        }
        TeamPlace::forget(&path).unwrap();
        assert_eq!(TeamPlace::load(&path), None);
        assert_eq!(put_together(&path, "w-1", "notes"), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn what_a_newer_vyron_wrote_is_kept_or_left() {
        let folder = folder("newer");
        let path = folder.join(TEAM);
        let text = r#"{"version":1,"web":"https://a.example.com","color":"blue",
            "projects":{"/p/shop":{"workspace":"w-1","heard":3,"mood":"good"}}}"#;
        std::fs::write(&path, text).unwrap();
        TeamPlace::change(&path, |place| place.shows_file = true).unwrap();
        let there = std::fs::read_to_string(&path).unwrap();
        for kept in [
            "\"color\": \"blue\"",
            "\"mood\": \"good\"",
            "\"shows_file\": true",
        ] {
            assert!(there.contains(kept), "{kept}: {there}");
        }
        std::fs::write(&path, r#"{"version":2,"web":"x"}"#).unwrap();
        let _ = std::fs::remove_file(safe_file::previous_of(&path));
        assert_eq!(TeamPlace::load(&path), None);
        assert!(TeamPlace::new("y", "", "", "", "").save(&path).is_err());
        let there = std::fs::read_to_string(&path).unwrap();
        assert_eq!(there, r#"{"version":2,"web":"x"}"#);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
