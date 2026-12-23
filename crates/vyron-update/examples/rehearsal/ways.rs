//! The ways VYRON is installed, each done with the commands of its system,
//! as a person's computer does it but without a window.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use vyron_update::Kind;

/// Set by the workflow alone, on machines thrown away after: some ways
/// change the computer.
const HERE: &str = "VYRON_REHEARSAL_HERE";

/// The most a program started for a check may take.
pub const PROGRAM: Duration = Duration::from_secs(5 * 60);
/// The most a command of the system may take: it may download what the
/// package needs.
const SYSTEM: Duration = Duration::from_secs(15 * 60);
/// Between two tries of a command the system may be too busy for.
const AGAIN: Duration = Duration::from_secs(10);

/// "Another installation is running", for Windows Installer.
const BUSY: i32 = 1618;

/// How a command ended.
#[derive(Debug)]
pub struct Ended {
    /// Its code; none when a signal stopped it.
    pub code: Option<i32>,
    /// What it printed.
    pub said: String,
}

impl Ended {
    /// What it printed, if it went well.
    fn well(self, what: &str) -> Result<String, String> {
        if self.code == Some(0) {
            return Ok(self.said);
        }
        Err(format!("{what}: {}", self.told()))
    }

    /// Its code and the end of what it printed.
    pub fn told(&self) -> String {
        let code = self
            .code
            .map_or("stopped".to_owned(), |c| format!("code {c}"));
        format!("{code}\n{}", last_lines(&self.said))
    }
}

/// The last 60 lines of a text.
fn last_lines(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(60)..].join("\n")
}

/// Runs a command to its end, or stops it after `limit`. What it prints goes
/// through a file of `folder`: a pipe would stay open as long as anything it
/// started.
pub fn run(command: &mut Command, folder: &Path, limit: Duration) -> Result<Ended, String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let fail = |e: std::io::Error| format!("{name}: {e}");
    let log = folder.join("said.txt");
    let out = std::fs::File::create(&log).map_err(fail)?;
    let err = out.try_clone().map_err(fail)?;
    command.stdin(Stdio::null()).stdout(out).stderr(err);
    let mut child = command.spawn().map_err(fail)?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(fail)? {
            break status;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{name}: stopped after {} s", limit.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let said = std::fs::read(&log).map_err(fail)?;
    Ok(Ended {
        code: status.code(),
        said: String::from_utf8_lossy(&said).into_owned(),
    })
}

/// A way of installing VYRON, and where it does it.
pub struct Way {
    /// Which one.
    pub kind: Kind,
    /// The folder of the rehearsal, for what it leaves behind.
    folder: PathBuf,
}

impl Way {
    /// The way of this name, as the manifest says it (`exe`, `deb`…).
    pub fn new(name: &str, folder: &Path) -> Option<Way> {
        let kind = serde_json::from_value(name.into()).ok()?;
        let folder = folder.to_path_buf();
        Some(Way { kind, folder })
    }

    /// Whether VYRON replaces itself; else an installer does it.
    pub fn itself(&self) -> bool {
        matches!(self.kind, Kind::Exe | Kind::Appimage)
    }

    /// Refuses to change a computer where someone works.
    pub fn allowed(&self) -> Result<(), String> {
        if self.itself() {
            return Ok(());
        }
        if std::env::var(HERE).as_deref() != Ok("yes") {
            return Err(format!(
                "this installs VYRON on this computer and removes it: only with {HERE}=yes, \
                 on a machine that is thrown away"
            ));
        }
        let home = self.home();
        if home.exists() {
            return Err(format!("{} is already there", home.display()));
        }
        Ok(())
    }

    /// What is on the computer only when VYRON is installed.
    fn home(&self) -> PathBuf {
        match self.kind {
            Kind::Dmg => "/Applications/VYRON.app".into(),
            Kind::Msi => program_files().join("VYRON"),
            _ => self.program(),
        }
    }

    /// Where the program is once installed.
    pub fn program(&self) -> PathBuf {
        match self.kind {
            // With a space: people have folders like this one.
            Kind::Exe => self
                .alone()
                .join(format!("vyron{}", std::env::consts::EXE_SUFFIX)),
            Kind::Appimage => self.alone().join("VYRON.AppImage"),
            Kind::Deb | Kind::Rpm => "/usr/bin/vyron".into(),
            Kind::Dmg => self.home().join("Contents/MacOS/vyron"),
            Kind::Msi => self.home().join("vyron.exe"),
        }
    }

    /// The folder where a program that replaces itself is alone.
    pub fn alone(&self) -> PathBuf {
        self.folder.join("VYRON here")
    }

    /// Installs a package, over the VYRON that is there if there is one.
    pub fn install(&self, package: &Path) -> Result<(), String> {
        match self.kind {
            Kind::Exe | Kind::Appimage => {
                std::fs::create_dir_all(self.alone())
                    .and_then(|()| std::fs::copy(package, self.program()))
                    .and_then(|_| executable(&self.program()))
                    .map_err(|e| format!("{}: {e}", package.display()))?;
            }
            Kind::Deb => {
                let args = [
                    OsStr::new("DEBIAN_FRONTEND=noninteractive"),
                    "apt-get".as_ref(),
                    "install".as_ref(),
                    "-y".as_ref(),
                    package.as_os_str(),
                ];
                self.several(3, || self.as_root("env", &args))?;
            }
            Kind::Rpm => {
                let args = ["install".as_ref(), "-y".as_ref(), package.as_os_str()];
                self.several(3, || self.as_root("dnf", &args))?;
            }
            Kind::Dmg => self.copy_app(package)?,
            Kind::Msi => {
                let ended = self.msiexec("/i", package)?;
                // 3010, "restart to finish", is not a VYRON that is updated.
                if ended.code != Some(0) {
                    return Err(format!("msiexec: {}", ended.told()));
                }
            }
        }
        Ok(())
    }

    /// What the system knows of the VYRON installed, which must be `version`
    /// and nothing else.
    pub fn known(&self, version: &str) -> Result<String, String> {
        let app = self.home();
        let said = match self.kind {
            Kind::Exe | Kind::Appimage => return Ok(String::new()),
            Kind::Deb => self.system("dpkg-query", &["-W", "-f", "${Version}\n", "vyron"])?,
            // One line for each VYRON installed: an old one may stay beside
            // the new one.
            Kind::Rpm => self.system("rpm", &["-q", "--qf", "%{VERSION}\n", "vyron"])?,
            Kind::Dmg => {
                let app = app.to_string_lossy();
                self.system("codesign", &["--verify", "--deep", "--strict", &app])?;
                let list = format!("{app}/Contents/Info.plist");
                let ask = "Print :CFBundleShortVersionString";
                self.system("/usr/libexec/PlistBuddy", &["-c", ask, &list])?
            }
            Kind::Msi => return self.known_to_windows(),
        };
        if said.trim() != version {
            return Err(format!("the system says {said:?}, not {version}"));
        }
        Ok(format!("the system says {version}"))
    }

    /// The Start menu leads to VYRON, and the list of programs has one.
    fn known_to_windows(&self) -> Result<String, String> {
        let data = std::env::var_os("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into());
        let link = Path::new(&data).join(r"Microsoft\Windows\Start Menu\Programs\VYRON.lnk");
        if !link.exists() {
            return Err(format!("{} is missing", link.display()));
        }
        let list = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
        let said = self.system("reg", &["query", list, "/s", "/f", "VYRON", "/d", "/e"])?;
        match said.lines().filter(|l| l.contains("DisplayName")).count() {
            1 => Ok("in the Start menu, once in the list of programs".to_owned()),
            n => Err(format!("{n} VYRON in the list of programs:\n{said}")),
        }
    }

    /// The names of the files installed by a `.msi`: the next one must put
    /// them all again, those that did not change too.
    pub fn files(&self) -> Result<Vec<String>, String> {
        if self.kind != Kind::Msi {
            return Ok(Vec::new());
        }
        names(&self.home())
    }

    /// Removes the VYRON installed from `package`; its program must be gone.
    pub fn remove(&self, package: &Path) -> Result<(), String> {
        let home = self.home();
        match self.kind {
            Kind::Exe | Kind::Appimage => {
                std::fs::remove_file(&home).map_err(|e| format!("{}: {e}", home.display()))?;
            }
            Kind::Deb => {
                let args = ["remove", "-y", "vyron"].map(OsStr::new);
                self.several(3, || self.as_root("apt-get", &args))?;
            }
            Kind::Rpm => {
                let args = ["remove", "-y", "vyron"].map(OsStr::new);
                self.several(3, || self.as_root("dnf", &args))?;
            }
            Kind::Dmg => self.or_as_root("rm", &["-rf".as_ref(), home.as_os_str()])?,
            Kind::Msi => {
                self.msiexec("/x", package)?.well("msiexec /x")?;
            }
        }
        let program = self.program();
        if program.exists() {
            return Err(format!("{} is still there", program.display()));
        }
        Ok(())
    }

    /// Windows Installer, without a window. When another installation is
    /// running, it is tried again.
    pub fn msiexec(&self, what: &str, package: &Path) -> Result<Ended, String> {
        let log = self.folder.join("msiexec.log");
        for last in [false, false, false, false, true] {
            let mut command = Command::new("msiexec");
            command.arg(what).arg(package);
            command.args(["/qn", "/norestart", "/l*v"]).arg(&log);
            let mut ended = run(&mut command, &self.folder, SYSTEM)?;
            if ended.code != Some(BUSY) || last {
                // It prints nothing: its log says why.
                ended.said = std::fs::read(&log).map_or(String::new(), |b| utf16(&b));
                return Ok(ended);
            }
            std::thread::sleep(AGAIN);
        }
        Err("msiexec: another installation never ends".to_owned())
    }

    /// Copies `VYRON.app` out of a `.dmg`, as a person drags it.
    fn copy_app(&self, package: &Path) -> Result<(), String> {
        let disk = self.folder.join("disk");
        std::fs::create_dir_all(&disk).map_err(|e| e.to_string())?;
        let mut attach: Vec<&OsStr> = ["attach", "-nobrowse", "-readonly", "-mountpoint"]
            .map(OsStr::new)
            .to_vec();
        attach.extend([disk.as_os_str(), package.as_os_str()]);
        self.several(5, || {
            run(Command::new("hdiutil").args(&attach), &self.folder, SYSTEM)?.well("hdiutil attach")
        })?;
        let home = self.home();
        // The Finder replaces the one that is there, it does not mix them.
        let copied = (|| {
            if home.exists() {
                self.or_as_root("rm", &["-rf".as_ref(), home.as_os_str()])?;
            }
            let app = disk.join("VYRON.app");
            self.or_as_root("ditto", &[app.as_os_str(), home.as_os_str()])
        })();
        let detach = ["detach".as_ref(), disk.as_os_str()];
        self.several(5, || {
            run(Command::new("hdiutil").args(detach), &self.folder, SYSTEM)?.well("hdiutil detach")
        })?;
        copied
    }

    /// What a command of the system prints.
    fn system(&self, name: &str, args: &[&str]) -> Result<String, String> {
        run(Command::new(name).args(args), &self.folder, SYSTEM)?.well(name)
    }

    /// A command only the administrator may run: with `sudo`, which must not
    /// ask, unless this program already is.
    fn as_root(&self, name: &str, args: &[&OsStr]) -> Result<String, String> {
        let root = self.system("id", &["-u"])?.trim() == "0";
        let mut command = Command::new(if root { name } else { "sudo" });
        if !root {
            command.arg("-n").arg(name);
        }
        run(command.args(args), &self.folder, SYSTEM)?.well(name)
    }

    /// A command that needs the administrator on some computers only.
    fn or_as_root(&self, name: &str, args: &[&OsStr]) -> Result<(), String> {
        let ended = run(Command::new(name).args(args), &self.folder, SYSTEM)?;
        if ended.code != Some(0) {
            self.as_root(name, args)?;
        }
        Ok(())
    }

    /// Tries a command again when the network or the system fails it.
    fn several(
        &self,
        tries: usize,
        command: impl Fn() -> Result<String, String>,
    ) -> Result<(), String> {
        for _ in 1..tries {
            match command() {
                Ok(_) => return Ok(()),
                Err(e) => eprintln!("{e}\n(tried again)"),
            }
            std::thread::sleep(AGAIN);
        }
        command().map(|_| ())
    }
}

/// The names of what is in a folder, in order.
pub fn names(folder: &Path) -> Result<Vec<String>, String> {
    let fail = |e: std::io::Error| format!("{}: {e}", folder.display());
    let mut names = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(fail)? {
        names.push(
            entry
                .map_err(fail)?
                .file_name()
                .to_string_lossy()
                .into_owned(),
        );
    }
    names.sort();
    Ok(names)
}

fn program_files() -> PathBuf {
    std::env::var_os("ProgramFiles").map_or_else(|| r"C:\Program Files".into(), PathBuf::from)
}

/// The text of a log of Windows Installer: two bytes for each character.
fn utf16(bytes: &[u8]) -> String {
    let Some(text) = bytes.strip_prefix(&[0xff, 0xfe]) else {
        return String::from_utf8_lossy(bytes).into_owned();
    };
    let units: Vec<u16> = text
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(unix)]
fn executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn executable(_: &Path) -> std::io::Result<()> {
    Ok(())
}
