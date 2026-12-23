//! The rehearsal of a release: a version A installs, then becomes the
//! version B, on this computer, without publishing anything.
//!
//! ```text
//! rehearsal WAY FOLDER NOTES REPORT.md
//! WAY: exe | appimage | deb | rpm | dmg | msi
//! ```
//!
//! `FOLDER/A` and `FOLDER/B` hold the files of the versions 0.0.1 and 0.0.2,
//! named as those of a release, and `FOLDER/S` the `.msi` of the preview
//! 0.0.2-beta.1 (`scripts/rehearsal.sh` makes them). `NOTES` is the file with
//! the notes of B. The programs were built for this: they trust the key given
//! to them and ask only a site on this computer.
//!
//! The key is made here, in memory, for this run alone: its private half is
//! never written, sent or kept. The download site is a false one, here too
//! (`site.rs`). Each check says one line; the first that fails stops
//! everything with the code 1, and the report is written all the same.

mod site;
mod ways;

use serde_json::Value;
use site::{OnSale, Site};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};
use vyron_update::{classify, new_key, platform, sha256};
use ways::{PROGRAM, Way, names, run};

/// The versions, below every one given to people: no VYRON would ever be
/// offered them.
const A: &str = "0.0.1";
const B: &str = "0.0.2";
/// A preview of B: the same number for a `.msi`, which takes numbers alone.
const PREVIEW: &str = "0.0.2-beta.1";

/// The code of a rehearsal program that did not update itself.
const REFUSED: i32 = 3;

fn main() -> ExitCode {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [way, folder, notes, report] = args.as_slice() else {
        eprintln!("usage: rehearsal exe|appimage|deb|rpm|dmg|msi FOLDER NOTES REPORT.md");
        return ExitCode::from(2);
    };
    let name = way.to_string_lossy();
    let mut checks = Checks::default();
    let done = prepare(&name, folder, notes).and_then(|trial| trial.play(&mut checks));
    if let Err(why) = &done {
        eprintln!("the rehearsal stops: {why}");
    }
    let system = platform().unwrap_or("an unknown system");
    let stopped = done.as_ref().err().map(String::as_str);
    let written = std::fs::write(report, checks.report(&name, system, stopped));
    if let Err(e) = &written {
        eprintln!("{}: {e}", report.display());
    }
    if done.is_ok() && written.is_ok() {
        println!("{name}: {A} became {B}");
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// A folder of its own, gone at the end.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What was checked, in order.
#[derive(Default)]
struct Checks {
    rows: Vec<Row>,
}

struct Row {
    what: String,
    result: String,
    took: Duration,
}

impl Checks {
    /// Does a check and says it; what it found, or why it stops everything.
    fn check(
        &mut self,
        what: &str,
        does: impl FnOnce() -> Result<String, String>,
    ) -> Result<(), String> {
        let start = Instant::now();
        let done = does();
        let result = match &done {
            Ok(found) if found.is_empty() => "yes".to_owned(),
            Ok(found) => format!("yes: {found}"),
            Err(why) => format!("NO: {why}"),
        };
        self.say(what, result, start.elapsed());
        done.map(|_| ()).map_err(|_| what.to_owned())
    }

    /// Does something whose result is told, and stops nothing.
    fn tell(&mut self, what: &str, does: impl FnOnce() -> Result<String, String>) {
        let start = Instant::now();
        let result = does().unwrap_or_else(|why| why);
        self.say(what, format!("told: {result}"), start.elapsed());
    }

    fn say(&mut self, what: &str, result: String, took: Duration) {
        println!("{what}: {result} ({:.1} s)", took.as_secs_f32());
        let what = what.to_owned();
        self.rows.push(Row { what, result, took });
    }

    /// The report, in Markdown; `stopped` is where, if it did not end.
    fn report(&self, way: &str, system: &str, stopped: Option<&str>) -> String {
        let end = stopped.map_or(String::new(), |why| format!("\n\n**It stopped**: {why}"));
        let mut text = format!(
            "### {way} on {system}: {A} to {B}{end}\n\n| Check | Result | Seconds |\n|---|---|---|\n"
        );
        for row in &self.rows {
            // One line for each: the whole text is in the log of the run.
            let first = row.result.lines().next().unwrap_or_default();
            let first = first.replace('|', "\\|");
            let took = row.took.as_secs_f32();
            text.push_str(&format!("| {} | {first} | {took:.1} |\n", row.what));
        }
        text.push('\n');
        text
    }
}

/// Everything a rehearsal needs.
struct Trial {
    way: Way,
    /// The packages of A and B, and the one of the preview for a `.msi`.
    a: PathBuf,
    b: PathBuf,
    preview: Option<PathBuf>,
    notes: String,
    site: Site,
    /// The key the programs trust: private, public. Never written.
    key: (String, String),
    /// Last: what is above may use it.
    folder: Temporary,
}

fn prepare(name: &str, from: &Path, notes: &Path) -> Result<Trial, String> {
    let fail = |e: std::io::Error| format!("the rehearsal cannot start: {e}");
    let folder = std::env::temp_dir().join(format!("vyron-rehearsal-{}", std::process::id()));
    std::fs::create_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let folder = Temporary(folder);
    let way = Way::new(name, &folder.0).ok_or_else(|| format!("{name}: not a way to install"))?;
    way.allowed()?;
    let package = |letter: &str, version: &str| package(&way, &from.join(letter), version);
    let (a, b) = (package("A", A)?, package("B", B)?);
    let preview = match way.kind {
        vyron_update::Kind::Msi => Some(package("S", PREVIEW)?),
        _ => None,
    };
    let notes = std::fs::read_to_string(notes).map_err(|e| format!("{}: {e}", notes.display()))?;
    for (letter, version) in [("A", A), ("B", B)] {
        shelve(&from.join(letter), &folder.0.join(letter), version).map_err(fail)?;
    }
    Ok(Trial {
        way,
        a,
        b,
        preview,
        notes,
        site: Site::open().map_err(fail)?,
        key: new_key()?,
        folder,
    })
}

/// The file of `version` that installs VYRON this way on this system.
fn package(way: &Way, folder: &Path, version: &str) -> Result<PathBuf, String> {
    let wanted = platform().map(|system| (system, way.kind));
    names(folder)?
        .into_iter()
        .find(|name| wanted.is_some() && classify(name, version) == wanted)
        // From anywhere: the system is asked from another folder.
        .and_then(|name| folder.join(name).canonicalize().ok())
        .map(plain)
        .ok_or_else(|| format!("{}: no package of {version} for this way", folder.display()))
}

/// A path as Windows Installer takes it: without the `\\?\` that
/// `canonicalize` puts there.
fn plain(path: PathBuf) -> PathBuf {
    path.to_str()
        .and_then(|text| text.strip_prefix(r"\\?\"))
        .map_or(path.clone(), PathBuf::from)
}

/// Copies the files of a version where they are signed: those given are left
/// as they are.
fn shelve(from: &Path, to: &Path, version: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        if classify(&entry.file_name().to_string_lossy(), version).is_some() {
            std::fs::copy(entry.path(), to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// What a program of the rehearsal answered: its code and its report.
struct Said {
    code: Option<i32>,
    report: Value,
}

impl Said {
    fn text(&self, name: &str) -> &str {
        self.report[name].as_str().unwrap_or_default()
    }
}

impl Trial {
    /// The checks, in order: the first that fails ends them.
    fn play(&self, checks: &mut Checks) -> Result<(), String> {
        let way = &self.way;
        if let Some(preview) = &self.preview {
            checks.check("The stable version replaces its preview", || {
                way.install(preview)?;
                way.install(&self.b)?;
                let found = self.is(B)?;
                way.remove(&self.b)?;
                Ok(found)
            })?;
        }

        let mut files = Vec::new();
        checks.check("A installs and says what it is", || {
            way.install(&self.a)?;
            way.known(A)?;
            files = way.files()?;
            self.is(A)
        })?;
        if cfg!(windows) {
            // A program without a console: nothing may come out.
            checks.tell("What `--version` prints", || self.version());
        } else {
            checks.check("`--version` says it too", || self.version())?;
        }

        checks.check("Nothing newer on the site: nothing is done", || {
            self.site.put(vec![self.on_sale(A, &self.key.0)?]);
            self.refuses("none")
        })?;
        checks.check("B signed with another key is refused", || {
            let (another, _) = new_key()?;
            self.site.put(vec![self.on_sale(B, &another)?]);
            self.refuses("bad-signature")?;
            if self.asked_for_b() {
                return Err("its file was downloaded all the same".to_owned());
            }
            Ok("its file is not even downloaded".to_owned())
        })?;
        checks.check("B changed after it was signed is refused", || {
            let mut changed = self.on_sale(B, &self.key.0)?;
            let bytes = changed.files.get_mut(&file_name(&self.b));
            let bytes = bytes.ok_or("the package of B is not on the site")?;
            let middle = bytes.len() / 2;
            bytes[middle] ^= 1;
            self.site.put(vec![changed]);
            self.refuses("tampered")?;
            if !self.asked_for_b() {
                return Err("its file was not downloaded".to_owned());
            }
            Ok("one byte of its file is enough".to_owned())
        })?;

        let mut updated = None;
        checks.check("A finds B, checks it and takes it", || {
            self.site.put(vec![self.on_sale(B, &self.key.0)?]);
            let said = self.start("update")?;
            if said.code != Some(0) || said.text("found") != B {
                return Err(said.report.to_string());
            }
            if said.text("notes") != self.notes {
                return Err(format!("not the notes of B: {:?}", said.text("notes")));
            }
            updated = Some(said);
            Ok("with its notes".to_owned())
        })?;
        let updated = updated.ok_or("no update")?;
        if way.itself() {
            checks.check("It took the place of A while A was running", || {
                same_place(updated.text("restart"), &way.program())?;
                self.is_the_file_of_b(&way.program())
            })?;
        } else {
            checks.check("The installer of B is in Downloads, and installs", || {
                let installer = PathBuf::from(updated.text("installer"));
                same_place(
                    updated.text("installer"),
                    &self.downloads().join(file_name(&self.b)),
                )?;
                self.is_the_file_of_b(&installer)?;
                way.install(&installer)?;
                way.known(B)
            })?;
        }
        checks.check("Opened from the same place, it is B", || {
            let found = self.is(B)?;
            let now = way.files()?;
            if now != files {
                return Err(format!("the files were {files:?}, they are {now:?}"));
            }
            Ok(found)
        })?;
        if way.itself() {
            checks.check("Nothing else is left beside it", || self.alone())?;
        }
        checks.check("B finds nothing newer", || self.refuses("none"))?;
        checks.check("VYRON is removed", || {
            way.remove(&self.b)?;
            Ok(String::new())
        })?;
        if self.preview.is_some() {
            checks.tell("B installed while A is open", || self.while_open());
        }
        Ok(())
    }

    /// The version as the site gives it, its manifest signed with `private`.
    fn on_sale(&self, version: &str, private: &str) -> Result<OnSale, String> {
        let letter = if version == A { "A" } else { "B" };
        let notes = if version == A { "" } else { &self.notes };
        OnSale::signed(&self.folder.0.join(letter), version, notes, private)
    }

    /// Whether the site was asked for the package of B.
    fn asked_for_b(&self) -> bool {
        let file = format!("/files/v{B}/{}", file_name(&self.b));
        self.site.asked().contains(&file)
    }

    fn home(&self) -> PathBuf {
        self.folder.0.join("home")
    }

    fn downloads(&self) -> PathBuf {
        self.home().join("Downloads")
    }

    /// The installed program, with a home of its own, the false site and the
    /// key of the trial.
    fn vyron(&self) -> Result<Command, String> {
        let temporary = self.folder.0.join("tmp");
        for folder in [self.home(), temporary.clone()] {
            std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        let mut command = Command::new(self.way.program());
        command
            .env("HOME", self.home())
            .env("USERPROFILE", self.home())
            .env("TMPDIR", temporary)
            .env("VYRON_UPDATES", format!("{}/releases", self.site.address()))
            .env("VYRON_REHEARSAL_KEY", &self.key.1)
            .env("NO_PROXY", "127.0.0.1")
            // An AppImage then needs no FUSE, which a server may not have.
            .env("APPIMAGE_EXTRACT_AND_RUN", "1")
            .env_remove("APPIMAGE");
        for name in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
            command.env_remove(name).env_remove(name.to_lowercase());
        }
        Ok(command)
    }

    /// Starts the program for `look` or `update`, and reads its report.
    fn start(&self, what: &str) -> Result<Said, String> {
        let report = self.folder.0.join("report.json");
        // One of before would be taken for its answer.
        let _ = std::fs::remove_file(&report);
        let mut command = self.vyron()?;
        command.arg("--rehearse").arg(what).arg(&report);
        let ended = run(&mut command, &self.folder.0, PROGRAM)?;
        let report = read(&report).ok_or_else(|| format!("no report: {}", ended.told()))?;
        let code = ended.code;
        Ok(Said { code, report })
    }

    /// Whether the program at its place is `version`, installed this way.
    fn is(&self, version: &str) -> Result<String, String> {
        let said = self.start("look")?;
        let how = serde_json::to_value(self.way.kind).map_err(|e| e.to_string())?;
        if said.code != Some(0) || said.text("version") != version || said.report["how"] != how {
            return Err(format!(
                "not {version}, installed as {how}: {}",
                said.report
            ));
        }
        same_place(said.text("program"), &self.way.program())?;
        Ok(format!("{version}, commit {}", said.text("commit")))
    }

    fn version(&self) -> Result<String, String> {
        let ended = run(self.vyron()?.arg("--version"), &self.folder.0, PROGRAM)?;
        let said = ended.said.trim();
        if ended.code != Some(0) || !said.starts_with(&format!("VYRON {A} (")) {
            return Err(format!("not {A}: {}", ended.told()));
        }
        Ok(said.to_owned())
    }

    /// Whether an update asked now is refused for this reason, and nothing
    /// was touched.
    fn refuses(&self, error: &str) -> Result<String, String> {
        let program = self.way.program();
        let before = hash(&program)?;
        let said = self.start("update")?;
        if said.code != Some(REFUSED) || said.text("error") != error {
            return Err(format!("not \"{error}\": {}", said.report));
        }
        if hash(&program)? != before {
            return Err("the program has changed".to_owned());
        }
        // What is there after B is the installer of B, and nothing more.
        let known = file_name(&self.b);
        let left = names(&self.downloads()).unwrap_or_default();
        if left
            .iter()
            .any(|name| said.text("version") != B || *name != known)
        {
            return Err(format!("left in Downloads: {left:?}"));
        }
        Ok(format!("\"{error}\", nothing has changed"))
    }

    fn is_the_file_of_b(&self, file: &Path) -> Result<String, String> {
        if hash(file)? != hash(&self.b)? {
            return Err(format!("{} is not the file of B", file.display()));
        }
        Ok("the same SHA-256".to_owned())
    }

    /// Whether the program is alone in its folder. On Windows, the one it
    /// replaced goes when VYRON starts; a program that reads it at that
    /// moment (an antivirus) puts that off to the next start.
    fn alone(&self) -> Result<String, String> {
        let folder = self.way.alone();
        let program = vec![file_name(&self.way.program())];
        let mut left = names(&folder)?;
        for _ in 0..5 {
            if left == program || !cfg!(windows) {
                break;
            }
            self.start("look")?;
            left = names(&folder)?;
        }
        if left != program {
            return Err(format!("there is {left:?}"));
        }
        Ok(String::new())
    }

    /// What someone who does not close VYRON meets on Windows: B installed
    /// over A while A runs. Told, never a failure: VYRON asks to be closed.
    fn while_open(&self) -> Result<String, String> {
        self.way.install(&self.a)?;
        let report = self.folder.0.join("open.json");
        let mut command = self.vyron()?;
        command.arg("--rehearse").arg("stay").arg(&report);
        command.stdin(Stdio::piped());
        command.stdout(Stdio::null()).stderr(Stdio::null());
        let mut open = command.spawn().map_err(|e| e.to_string())?;
        let start = Instant::now();
        while read(&report).is_none() && start.elapsed() < PROGRAM {
            std::thread::sleep(Duration::from_millis(50));
        }
        let ended = self.way.msiexec("/i", &self.b);
        let running = matches!(open.try_wait(), Ok(None));
        // Its standard input closed, it ends by itself.
        drop(open.stdin.take());
        let _ = open.wait();
        let code = match ended {
            Ok(ended) => format!("{:?}", ended.code),
            Err(why) => why,
        };
        let now = self.start("look");
        let now = now.map_or_else(|why| why, |said| said.text("version").to_owned());
        let removed = self.way.remove(&self.b).err().unwrap_or_default();
        Ok(format!(
            "msiexec ends with {code}, A still open: {running}, then VYRON is {now} {removed}"
        ))
    }
}

/// A report, once it is whole.
fn read(report: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(report).ok()?).ok()
}

fn hash(file: &Path) -> Result<String, String> {
    let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(sha256(&bytes))
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Whether two paths are the same place: the temporary folder is a link on
/// macOS, and may have a short name on Windows.
fn same_place(said: &str, place: &Path) -> Result<(), String> {
    let real = |path: &Path| {
        path.canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))
    };
    if real(Path::new(said))? != real(place)? {
        return Err(format!("{said} is not {}", place.display()));
    }
    Ok(())
}
