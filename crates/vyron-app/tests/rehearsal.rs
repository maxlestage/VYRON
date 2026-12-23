//! The program of a rehearsal of a release, the real one, which replaces
//! itself while it runs with what a false download site on this computer
//! gives it, and with nothing else. Without its feature, there is nothing
//! here: `cargo test -p vyron-app --features rehearsal`.

#![cfg(feature = "rehearsal")]

#[path = "../../vyron-update/examples/rehearsal/site.rs"]
mod site;

use serde_json::Value;
use site::{OnSale, Site};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The version on the site, above every real one.
const NEWER: &str = "9.9.9";
const NOTES: &str = "### Français\n\nDes notes, « en français ».\n";
/// What is put in place of the program: it is not started.
const FRESH: &[u8] = b"the program of the version 9.9.9";

/// Linux may refuse to start a program just copied ("Text file busy") while
/// another test starts one: one test at a time.
static ONE: Mutex<()> = Mutex::new(());

/// A program of the rehearsal in a folder of its own, gone at the end, and
/// a site.
struct Trial {
    folder: PathBuf,
    program: PathBuf,
    site: Site,
    /// The key this program trusts: private, public.
    key: (String, String),
    _one: MutexGuard<'static, ()>,
}

impl Drop for Trial {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// What the program answered: its code and its report.
struct Said {
    code: Option<i32>,
    report: Value,
}

impl Said {
    fn error(&self) -> &str {
        self.report["error"].as_str().unwrap_or_default()
    }
}

impl Trial {
    fn new(name: &str) -> Trial {
        let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let folder =
            std::env::temp_dir().join(format!("vyron rehearsal {name} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("here")).unwrap();
        // The place the program says: the temporary folder may be a link.
        let folder = folder.canonicalize().unwrap();
        let program = folder.join(format!("here/vyron{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(env!("CARGO_BIN_EXE_vyron"), &program).unwrap();
        Trial {
            folder,
            program,
            site: Site::open().unwrap(),
            key: vyron_update::new_key().unwrap(),
            _one: one,
        }
    }

    /// The version 9.9.9, signed with `private`.
    fn newer(&self, private: &str) -> OnSale {
        let folder = self.folder.join("on sale");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(file()), FRESH).unwrap();
        OnSale::signed(&folder, NEWER, NOTES, private).unwrap()
    }

    fn releases(&self) -> String {
        format!("{}/releases", self.site.address())
    }

    fn start(&self, args: &[&str], site: Option<&str>, key: Option<&str>) -> Output {
        let mut command = Command::new(&self.program);
        command.args(args).env("NO_PROXY", "127.0.0.1");
        for name in ["HOME", "USERPROFILE"] {
            command.env(name, &self.folder);
        }
        for name in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "APPIMAGE"] {
            command.env_remove(name).env_remove(name.to_lowercase());
        }
        for (name, value) in [("VYRON_UPDATES", site), ("VYRON_REHEARSAL_KEY", key)] {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        command.output().unwrap()
    }

    fn update(&self, site: Option<&str>, key: Option<&str>) -> Said {
        let report = self.folder.join("report.json");
        let _ = std::fs::remove_file(&report);
        let args = ["--rehearse", "update", report.to_str().unwrap()];
        let out = self.start(&args, site, key);
        let text = std::fs::read(&report).unwrap_or_else(|e| panic!("{e}: {out:?}"));
        Said {
            code: out.status.code(),
            report: serde_json::from_slice(&text).unwrap(),
        }
    }

    fn unchanged(&self) -> bool {
        std::fs::read(&self.program).unwrap() == std::fs::read(env!("CARGO_BIN_EXE_vyron")).unwrap()
    }
}

/// The program of this system in a release.
fn file() -> String {
    let platform = vyron_update::platform().unwrap();
    let end = std::env::consts::EXE_SUFFIX;
    format!("vyron-{NEWER}-{platform}{end}")
}

fn names(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).unwrap();
    let mut names: Vec<String> = entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_running_program_replaces_itself_from_the_false_site() {
    let trial = Trial::new("itself");
    let site = trial.releases();
    let public = trial.key.1.clone();
    // Nothing on the site yet.
    let said = trial.update(Some(&site), Some(&public));
    assert_eq!((said.code, said.error()), (Some(3), "none"));
    assert!(trial.unchanged());

    trial.site.put(vec![trial.newer(&trial.key.0)]);
    let said = trial.update(Some(&site), Some(&public));
    let report = &said.report;
    assert_eq!(said.code, Some(0), "{report}");
    assert_eq!(report["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(report["found"], NEWER);
    assert_eq!(report["notes"], NOTES);
    assert_eq!(report["how"], "exe");
    assert!(report["installer"].is_null());
    for place in ["program", "restart"] {
        let place = Path::new(report[place].as_str().unwrap());
        assert_eq!(place, trial.program);
    }
    assert_eq!(std::fs::read(&trial.program).unwrap(), FRESH);
    if cfg!(unix) {
        assert_eq!(names(&trial.folder.join("here")), ["vyron"]);
    }
    // The file came by the way GitHub gives one: sent elsewhere first.
    let asked = trial.site.asked();
    let last: Vec<&str> = asked.iter().rev().take(2).map(String::as_str).collect();
    let [files, download] =
        ["files", "download"].map(|place| format!("/{place}/v{NEWER}/{}", file()));
    assert_eq!(last, [files, download]);
}

#[test]
fn it_refuses_another_key_a_changed_file_and_any_other_site() {
    let trial = Trial::new("refused");
    let site = trial.releases();
    let public = trial.key.1.clone();
    let refused = |site: Option<&str>, key: Option<&str>, error: &str| {
        let said = trial.update(site, key);
        let got = (said.code, said.error());
        assert_eq!(got, (Some(3), error), "{site:?}: {}", said.report);
        assert!(trial.unchanged(), "{site:?}: {error}");
        assert_eq!(names(&trial.folder.join("here")).len(), 1);
    };

    let (another, _) = vyron_update::new_key().unwrap();
    trial.site.put(vec![trial.newer(&another)]);
    refused(Some(&site), Some(&public), "bad-signature");
    let asked = trial.site.asked();
    assert!(!asked.iter().any(|a| a.ends_with(&file())), "{asked:?}");
    // Nor are the keys of VYRON trusted: what they sign is for people.
    refused(
        Some(&site),
        Some(vyron_update::TRUSTED_KEYS[0]),
        "bad-signature",
    );

    let mut changed = trial.newer(&trial.key.0);
    changed.files.get_mut(&file()).unwrap()[0] ^= 1;
    trial.site.put(vec![changed]);
    refused(Some(&site), Some(&public), "tampered");

    // The good one now: only the site or the key is wrong.
    trial.site.put(vec![trial.newer(&trial.key.0)]);
    for key in [None, Some(""), Some("  ")] {
        refused(Some(&site), key, "no-key");
    }
    // Without a site, it would ask that of VYRON.
    for site in [
        None,
        Some("http://127.0.0.1:80@example.com/"),
        Some("https://example.com/releases"),
        Some("http://localhost:80/releases"),
    ] {
        refused(site, Some(&public), "not-here");
    }
    assert!(trial.site.asked().is_empty());
}

#[test]
fn it_is_not_an_editor() {
    let trial = Trial::new("no editor");
    let folder = trial.folder.to_str().unwrap();
    for args in [
        &[][..],
        &[folder],
        &["--rehearse"],
        &["--rehearse", "update"],
        &["--rehearse", "open", "report"],
        &["--help"],
    ] {
        // It would wait here for its window to be closed.
        let out = trial.start(args, None, None);
        assert_eq!(out.status.code(), Some(3), "{args:?}");
        let said = String::from_utf8(out.stderr).unwrap();
        // The words scripts/for-people.sh looks for.
        assert!(said.contains("built for a rehearsal"), "{args:?}: {said}");
    }
    let out = trial.start(&["--version"], None, None);
    let said = String::from_utf8(out.stdout).unwrap();
    assert!(
        said.trim_end().ends_with(" — rehearsal, not for people"),
        "{said}"
    );
    // A report that cannot be written is not a success.
    let nowhere = trial.folder.join("nowhere/report.json");
    let out = trial.start(
        &["--rehearse", "look", nowhere.to_str().unwrap()],
        None,
        None,
    );
    assert_eq!(out.status.code(), Some(1));
}
