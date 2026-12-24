//! What the person asks of each program they debug: its arguments, and
//! whether it stops at the errors it catches. Kept from one launch of
//! VYRON to the next, for each program of each project.
//!
//! It is kept in the folder of VYRON, never in the project: a project one
//! only downloads must not choose what its programs are given.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use vyron_core::safe_file::{self, Found, Held, How, Parsed};

/// The most programs kept, those debugged lately.
const KEPT: usize = 200;

/// What was asked for a program.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Launch {
    /// The folder of the project; none for a file opened alone.
    pub project: Option<PathBuf>,
    /// The program: its file (see `vyron_dap::adapters::program_of`).
    pub program: PathBuf,
    /// Its arguments, as they were typed.
    pub arguments: String,
    /// It also stops at the errors it catches.
    pub every_error: bool,
    /// What a newer VYRON keeps of it, written again as it is.
    #[serde(flatten)]
    pub rest: serde_json::Map<String, serde_json::Value>,
}

impl Launch {
    fn is_of(&self, project: Option<&Path>, program: &Path) -> bool {
        self.project.as_deref() == project && self.program == program
    }

    /// Nothing was asked: there is nothing to keep.
    fn is_plain(&self) -> bool {
        self.arguments.trim().is_empty() && !self.every_error && self.rest.is_empty()
    }
}

/// What was asked for every program, those debugged lately first.
#[derive(Debug, Default)]
pub struct Launches {
    /// Where it is kept; none keeps it only until VYRON closes.
    file: Option<PathBuf>,
    /// A newer VYRON wrote that file: it is not written over.
    newer: bool,
    list: Vec<Launch>,
}

/// Arguments can hold a password: only the person reads them.
const HOW: How = How {
    private: true,
    previous: false,
};

/// The programs kept in `file`; none when it is missing, or broken: it is
/// then set aside. The error is that of a file not to be written over.
fn look(file: &Path) -> std::io::Result<Vec<Launch>> {
    match safe_file::read(file, HOW, parse) {
        Found::Good(list) | Found::Previous(list) => Ok(list),
        Found::Missing | Found::Damaged(Some(_)) => Ok(Vec::new()),
        Found::Damaged(None) => Err(std::io::ErrorKind::InvalidData.into()),
        Found::Newer => Err(std::io::ErrorKind::Unsupported.into()),
        Found::Unreadable(e) => Err(e),
    }
}

fn parse(bytes: &[u8]) -> Parsed<Vec<Launch>> {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return Parsed::Bad;
    };
    if safe_file::is_newer(&value, 1) {
        return Parsed::Newer;
    }
    serde_json::from_value(value).map_or(Parsed::Bad, Parsed::Good)
}

/// Puts a program first in a list, or takes it away when nothing is asked.
/// What this VYRON does not know is as the list has it, whatever `launch`
/// says: it was read some time ago. With `from`, what was known of that
/// program comes too.
fn put(list: &mut Vec<Launch>, launch: &Launch, from: Option<&Path>) {
    let project = launch.project.as_deref();
    let place = |list: &[Launch], program: &Path| {
        let mut all = list.iter();
        all.position(|l| l.is_of(project, program))
    };
    let mut launch = Launch {
        rest: from
            .and_then(|from| Some(list[place(list, from)?].rest.clone()))
            .unwrap_or_default(),
        ..launch.clone()
    };
    if from.is_some() && launch.is_plain() {
        // Nothing comes: what the other one has stays.
        return;
    }
    if let Some(place) = place(list, &launch.program) {
        launch.rest.extend(list.remove(place).rest);
    }
    if !launch.is_plain() {
        list.insert(0, launch);
        list.truncate(KEPT);
    }
}

impl Launches {
    /// What was kept next to `state`, the file of what VYRON remembers.
    pub fn beside(state: &Path) -> Launches {
        let file = state.with_file_name("debug.json");
        let read = look(&file);
        Launches {
            newer: matches!(&read, Err(e) if e.kind() == std::io::ErrorKind::Unsupported),
            list: read.unwrap_or_default(),
            file: Some(file),
        }
    }

    /// The file, when a newer VYRON wrote it: nothing is kept there.
    pub fn newer(&self) -> Option<&Path> {
        self.file.as_deref().filter(|_| self.newer)
    }

    /// What is asked for a program; nothing when it is new.
    pub fn of(&self, project: Option<&Path>, program: &Path) -> Launch {
        let kept = self.list.iter().find(|l| l.is_of(project, program));
        kept.cloned().unwrap_or_else(|| Launch {
            project: project.map(Path::to_path_buf),
            program: program.to_path_buf(),
            ..Launch::default()
        })
    }

    /// Has the program `to` be given what was asked for `from`, if anything
    /// was: the same one, that has another name now. `from` keeps it too when
    /// it is still the name of something: `stays`.
    pub fn pass(
        &mut self,
        project: Option<&Path>,
        from: &Path,
        to: &Path,
        stays: bool,
    ) -> std::io::Result<()> {
        let asked = self.of(project, from);
        if asked.is_plain() {
            return Ok(());
        }
        let program = to.to_path_buf();
        let asked = Launch { program, ..asked };
        self.change(|list| {
            put(list, &asked, Some(from));
            if !stays {
                list.retain(|l| !l.is_of(project, from));
            }
        })
    }

    /// Keeps what is asked for a program, here and in the file, which
    /// another window of VYRON may have changed since.
    pub fn keep(&mut self, launch: &Launch) -> std::io::Result<()> {
        self.change(|list| put(list, launch, None))
    }

    /// Changes the list, here and in the file as it is now.
    fn change(&mut self, change: impl Fn(&mut Vec<Launch>)) -> std::io::Result<()> {
        change(&mut self.list);
        let Some(file) = &self.file else {
            return Ok(());
        };
        let _held = Held::lock(file, Duration::from_millis(200));
        let read = look(file);
        self.newer = matches!(&read, Err(e) if e.kind() == std::io::ErrorKind::Unsupported);
        let before = read?;
        let mut wanted = before.clone();
        change(&mut wanted);
        // One whose path cannot be written does not lose the others.
        let written = |p: &Path| p.to_str().is_some();
        wanted.retain(|l| written(&l.program) && l.project.as_deref().is_none_or(written));
        if wanted == before {
            return Ok(());
        }
        let text = serde_json::to_string_pretty(&wanted)?;
        safe_file::write(file, text.as_bytes(), HOW, |_| false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The programs kept in `file`; none when it cannot be read.
    fn read(file: &Path) -> Vec<Launch> {
        look(file).unwrap_or_default()
    }

    #[test]
    fn the_arguments_are_kept_for_each_program_of_each_project() {
        let dir = std::env::temp_dir().join(format!("vyron-launches-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = dir.join("state.toml");
        let (shop, other) = (Path::new("shop"), Path::new("other"));
        let mut launches = Launches::beside(&state);
        let mut asked = launches.of(Some(shop), Path::new("a.py"));
        assert_eq!(asked.arguments, "");
        asked.arguments = "--name \"Nora Petit\"".into();
        launches.keep(&asked).unwrap();
        // Another window, open since before, keeps its own beside.
        let mut window = Launches {
            file: launches.file.clone(),
            ..Launches::default()
        };
        let mut second = window.of(None, Path::new("a.py"));
        second.every_error = true;
        window.keep(&second).unwrap();

        let mut again = Launches::beside(&state);
        assert_eq!(again.of(Some(shop), Path::new("a.py")), asked);
        assert_eq!(again.of(None, Path::new("a.py")), second);
        assert_eq!(again.of(Some(other), Path::new("a.py")).arguments, "");
        assert_eq!(again.of(Some(shop), Path::new("b.py")).arguments, "");
        // Cleared: nothing is left of it.
        asked.arguments = " ".into();
        again.keep(&asked).unwrap();
        assert_eq!(read(&dir.join("debug.json")), [second]);
        // A broken file is as none.
        std::fs::write(dir.join("debug.json"), "{ not").unwrap();
        assert_eq!(Launches::beside(&state).list, []);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_a_newer_vyron_keeps_of_a_program_stays() {
        let dir = std::env::temp_dir().join(format!("vyron-launches-rest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("debug.json");
        let newer = r#"[
            {"project": "shop", "program": "a.py", "arguments": "--port 80",
             "every_error": false, "folder": "src"},
            {"project": null, "program": "b.py", "arguments": "-v",
             "every_error": false, "speed": {"steps": 2}}
        ]"#;
        std::fs::write(&file, newer).unwrap();
        let mut launches = Launches::beside(&dir.join("state.toml"));
        let mut asked = launches.of(Some(Path::new("shop")), Path::new("a.py"));
        asked.arguments = "--port 81".into();
        launches.keep(&asked).unwrap();
        let now: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(now[0]["arguments"], "--port 81");
        assert_eq!(now[0]["folder"], "src");
        assert_eq!(now[1]["speed"]["steps"], 2);
        // Under another name it goes with the program, and once; cleared, it
        // is there still.
        let (shop, main) = (Some(Path::new("shop")), Path::new("main.py"));
        launches.pass(shop, Path::new("a.py"), main, false).unwrap();
        let mut asked = launches.of(shop, main);
        asked.arguments.clear();
        launches.keep(&asked).unwrap();
        let now = read(&file);
        assert_eq!(now.len(), 2);
        assert_eq!(
            (&now[0].program, now[0].arguments.as_str()),
            (&asked.program, "")
        );
        assert_eq!(now[0].rest["folder"], "src");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_a_newer_window_took_away_does_not_come_back() {
        let dir = std::env::temp_dir().join(format!("vyron-launches-away-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("debug.json");
        let (a, b) = (Path::new("a.py"), Path::new("b.py"));
        let text = |rest: &str| {
            format!(r#"[{{"project": null, "program": "a.py", "arguments": "-v"{rest}}}]"#)
        };
        std::fs::write(&file, text(r#", "folder": "src""#)).unwrap();
        let mut launches = Launches::beside(&dir.join("state.toml"));
        let mut asked = launches.of(None, a);
        // The field.
        std::fs::write(&file, text("")).unwrap();
        asked.arguments = "-q".into();
        launches.keep(&asked).unwrap();
        let now = read(&file);
        assert_eq!((now[0].arguments.as_str(), now[0].rest.len()), ("-q", 0));
        // The program, whose arguments are cleared here.
        std::fs::write(&file, "[]").unwrap();
        asked.arguments.clear();
        launches.keep(&asked).unwrap();
        assert_eq!(read(&file), []);
        // Nor under another name, where what the other one has stays.
        let other = r#"[{"program": "b.py", "arguments": "one"}]"#;
        std::fs::write(&file, other).unwrap();
        launches.pass(None, a, b, false).unwrap();
        let now = read(&file);
        assert_eq!(now.len(), 1);
        assert_eq!((now[0].arguments.as_str(), now[0].rest.len()), ("one", 0));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_file_of_a_newer_vyron_is_left_as_it_is() {
        let dir = std::env::temp_dir().join(format!("vyron-launches-new-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("debug.json");
        let newer = r#"{"version": 2, "programs": []}"#;
        std::fs::write(&file, newer).unwrap();
        let mut launches = Launches::beside(&dir.join("state.toml"));
        assert_eq!(launches.newer(), Some(file.as_path()));
        let mut asked = launches.of(None, Path::new("a.py"));
        asked.arguments = "-v".into();
        let e = launches.keep(&asked).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::Unsupported);
        // It serves until VYRON closes.
        assert_eq!(launches.of(None, Path::new("a.py")), asked);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
        assert_eq!(
            std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .filter(|e| e.path() != dir.join("debug.lock"))
                .count(),
            1
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_was_asked_follows_a_program_that_has_another_name() {
        let mut launches = Launches::default();
        let (file, folder) = (Path::new("shop/main.go"), Path::new("shop"));
        let mut asked = launches.of(None, file);
        asked.arguments = "--port 8080".into();
        launches.keep(&asked).unwrap();
        let of = |launches: &Launches, program: &Path| launches.of(None, program).arguments;
        launches.pass(None, file, folder, false).unwrap();
        assert_eq!(of(&launches, folder), "--port 8080");
        assert_eq!(of(&launches, file), "");
        // Nothing was asked: what the other one has stays.
        launches.pass(None, file, folder, false).unwrap();
        assert_eq!(of(&launches, folder), "--port 8080");
        launches.pass(None, folder, file, true).unwrap();
        assert_eq!(of(&launches, folder), of(&launches, file));
    }

    #[test]
    fn the_programs_debugged_lately_are_kept() {
        let mut launches = Launches::default();
        for i in 0..=KEPT {
            let mut launch = launches.of(None, &PathBuf::from(format!("{i}.py")));
            launch.arguments = i.to_string();
            launches.keep(&launch).unwrap();
        }
        assert_eq!(launches.list.len(), KEPT);
        assert_eq!(launches.of(None, Path::new("0.py")).arguments, "");
        assert_eq!(launches.of(None, Path::new("1.py")).arguments, "1");
    }
}
