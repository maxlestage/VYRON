//! The public list of the agents that speak the protocol, and how one of them
//! is installed: in a folder of VYRON, after the person said yes. Nothing is
//! asked before the person does, and nothing starts here but what unpacks.
//!
//! Who writes the list is not VYRON, nor who makes these agents: an entry that
//! says something odd is not shown, what is downloaded is what the list says
//! by its print, and nothing of it is written elsewhere.

use crate::external::{safe_line, secret_variables};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use vyron_core::process::{self, Ended, Order, Outputs, Step};
use vyron_net::{Client, Wait};
use vyron_platform_core::TaskId;

/// Where the list is.
pub const LIST: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";
/// The largest list that is read.
const MOST_LIST: u64 = 8 << 20;
/// The largest agent that is downloaded.
const MOST: u64 = 800 << 20;
/// How long it may take to unpack, or npm to install.
const WITHIN: Duration = Duration::from_secs(20 * 60);

/// An agent of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// Its name in the list, which names its folder here.
    pub id: String,
    /// Its name, for the person.
    pub name: String,
    /// Its version.
    pub version: String,
    /// What it says of itself.
    pub about: String,
    /// The licence it says it has.
    pub license: String,
    /// Its page.
    pub page: Option<String>,
    /// How it is installed; none when VYRON cannot.
    pub how: Option<How>,
    /// The arguments that make it speak the protocol.
    pub args: Vec<String>,
}

/// How an agent is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum How {
    /// A file to download, and to unpack unless it is the program itself.
    File {
        /// Its address.
        url: String,
        /// The SHA-256 print it has to have, when the list says it.
        print: Option<String>,
        /// The program, in the folder.
        program: PathBuf,
    },
    /// A package of npm.
    Npm(String),
}

impl How {
    /// Where it comes from, for the person.
    pub fn from(&self) -> &str {
        match self {
            How::File { url, .. } => host(url),
            How::Npm(package) => package,
        }
    }
}

/// What an installation is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Doing {
    /// It downloads: how much is here, of how much when it is known.
    Downloads(u64, Option<u64>),
    /// It is unpacked, or npm installs it.
    Installs,
}

/// Why an agent was not installed. Nothing of it stays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// The list or the file did not come.
    Net(String),
    /// What came is not what the list says.
    Print,
    /// It is too large.
    Large,
    /// npm is not on this computer.
    NoNpm,
    /// It could not be unpacked, or npm failed: its last words.
    Install(String),
    /// Its program is not where the list says.
    NoProgram,
    /// The disk refused.
    Disk(String),
    /// The person stopped it.
    Stopped,
}

fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.rsplit('@').next().unwrap_or(host)
}

/// Only what nobody can change on the way; this computer is for the tests,
/// and for a list of one's own.
fn is_safe(url: &str) -> bool {
    let plain = !url.contains(|c: char| c.is_control() || c.is_whitespace());
    plain && (url.starts_with("https://") || url.starts_with("http://127.0.0.1:"))
}

/// A word that names a folder, and nothing else.
fn is_word(text: &str) -> bool {
    let good = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+');
    !text.is_empty() && text.len() <= 80 && !text.starts_with('.') && text.chars().all(good)
}

/// A package of npm with its version: no option, no address, no folder.
fn is_package(text: &str) -> bool {
    let good =
        |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+' | '@' | '/');
    let parts = text.strip_prefix('@').unwrap_or(text);
    parts.starts_with(|c: char| c.is_ascii_alphanumeric())
        && text.len() <= 200
        && text.chars().all(good)
        && !text.contains("..")
        && text.matches('/').count() == usize::from(text.starts_with('@'))
}

/// The program, as a path inside of the folder.
fn inside(command: &str) -> Option<PathBuf> {
    let path = Path::new(command);
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::Normal(part) => clean.push(part),
            _ => return None,
        }
    }
    (clean.components().count() > 0 && !command.contains(|c: char| c.is_control())).then_some(clean)
}

/// Reads the list, for a system and a processor as Rust names them. What says
/// something odd is left out.
pub fn read(list: &str, system: &str, processor: &str) -> Result<Vec<Offer>, String> {
    let list: Value = serde_json::from_str(list).map_err(|e| e.to_string())?;
    let agents = list["agents"].as_array().ok_or("there are no agents")?;
    let system = if system == "macos" { "darwin" } else { system };
    let here = format!("{system}-{processor}");
    let mut all: Vec<Offer> = agents.iter().filter_map(|one| offer(one, &here)).collect();
    all.sort_by_key(|one| one.name.to_lowercase());
    Ok(all)
}

fn offer(one: &Value, here: &str) -> Option<Offer> {
    let text = |value: &Value| {
        let text = value.as_str().unwrap_or_default();
        safe_line(text)
    };
    let (id, version) = (one["id"].as_str()?, one["version"].as_str()?);
    if !is_word(id) || !is_word(version) {
        return None;
    }
    let ways = &one["distribution"];
    // One made for this computer first: it needs nothing else.
    let file = Some(&ways["binary"][here]).filter(|way| way.is_object());
    let npm = Some(&ways["npx"]).filter(|way| way.is_object());
    let way = file.or(npm);
    // A variable to set is not something VYRON does for an agent.
    let plain = |way: &&Value| way["env"].as_object().is_none_or(serde_json::Map::is_empty);
    let how = way.filter(plain).and_then(|way| match file {
        Some(_) => {
            let url = way["archive"].as_str().filter(|url| is_safe(url))?;
            let print = way["sha256"].as_str().map(str::to_ascii_lowercase);
            let whole =
                |print: &String| print.len() == 64 && print.bytes().all(|b| b.is_ascii_hexdigit());
            if print.as_ref().is_some_and(|print| !whole(print)) {
                return None;
            }
            Some(How::File {
                url: url.to_owned(),
                print,
                program: inside(way["cmd"].as_str()?)?,
            })
        }
        None => {
            let package = way["package"].as_str().filter(|name| is_package(name))?;
            Some(How::Npm(package.to_owned()))
        }
    });
    let args = way.and_then(|way| way["args"].as_array());
    let args = args.into_iter().flatten().filter_map(Value::as_str);
    let page = one["website"].as_str().or(one["repository"].as_str());
    Some(Offer {
        id: id.to_owned(),
        name: Some(text(&one["name"])).filter(|name| !name.trim().is_empty())?,
        version: version.to_owned(),
        about: text(&one["description"]),
        license: text(&one["license"]),
        page: page.filter(|page| is_safe(page)).map(str::to_owned),
        how,
        args: args.take(30).map(str::to_owned).collect(),
    })
}

/// Asks for the list.
pub fn list(address: &str) -> Result<Vec<Offer>, Trouble> {
    let net = |e: String| Trouble::Net(e);
    let agent = Client::new(Wait::Within(Duration::from_secs(40))).agent();
    let mut answer = agent.get(address).call().map_err(|e| net(e.to_string()))?;
    if answer.status().as_u16() != 200 {
        return Err(net(format!("HTTP {}", answer.status().as_u16())));
    }
    let text = answer.body_mut().with_config().limit(MOST_LIST);
    let text = text.read_to_string().map_err(|e| net(e.to_string()))?;
    read(&text, std::env::consts::OS, std::env::consts::ARCH).map_err(net)
}

/// Installs an agent in its own folder of `store`, and gives its program. It
/// takes its place there only once it is whole.
pub fn install(
    offer: &Offer,
    store: &Path,
    stop: &AtomicBool,
    say: &mut dyn FnMut(Doing),
) -> Result<PathBuf, Trouble> {
    let disk = |e: std::io::Error| Trouble::Disk(e.to_string());
    let how = offer.how.as_ref().ok_or(Trouble::NoProgram)?;
    let home = store.join(&offer.id);
    let (place, new) = (
        home.join(&offer.version),
        home.join(format!("{}.new", offer.version)),
    );
    let _ = std::fs::remove_dir_all(&new);
    std::fs::create_dir_all(&new).map_err(disk)?;
    let made = match how {
        How::File {
            url,
            print,
            program,
        } => bring(url, print.as_deref(), program, &new, stop, say),
        How::Npm(package) => {
            let npm = process::which("npm").ok_or(Trouble::NoNpm);
            npm.and_then(|npm| by_npm(npm.into(), package, &new, stop, say))
        }
    };
    let done = made.and_then(|program| {
        // A link may lead out of the folder: that is not what was installed.
        let real = |path: &Path| path.canonicalize().map_err(|_| Trouble::NoProgram);
        if !real(&new.join(&program))?.starts_with(real(&new)?) {
            return Err(Trouble::NoProgram);
        }
        // Only now: before, it could be that of a program elsewhere.
        if matches!(how, How::File { .. }) {
            startable(&new.join(&program)).map_err(disk)?;
        }
        let _ = std::fs::remove_dir_all(&place);
        std::fs::rename(&new, &place).map_err(disk)?;
        Ok(place.join(program))
    });
    if done.is_err() {
        let _ = std::fs::remove_dir_all(&new);
    }
    done
}

/// Lets its owner start it, where that is a right of the file.
fn startable(program: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = program.metadata()?.permissions().mode();
        std::fs::set_permissions(program, std::fs::Permissions::from_mode(mode | 0o100))?;
    }
    let _ = program;
    Ok(())
}

/// The program that unpacks. That of Windows itself, which reads every kind:
/// the one of Git, often found first, does not.
fn unpacks() -> OsString {
    let windows = std::env::var_os("SystemRoot").filter(|_| cfg!(windows));
    let own = windows.map(|root| Path::new(&root).join("System32").join("tar.exe"));
    let own = own.filter(|program| program.is_file());
    own.map_or_else(|| "tar".into(), Into::into)
}

/// Downloads a file, and unpacks it.
fn bring(
    url: &str,
    print: Option<&str>,
    program: &Path,
    folder: &Path,
    stop: &AtomicBool,
    say: &mut dyn FnMut(Doing),
) -> Result<PathBuf, Trouble> {
    let kind = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();
    let packed = [".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".zip"];
    let packed = packed.iter().find(|end| kind.ends_with(**end));
    let file = match packed {
        Some(end) => folder.join(format!("vyron-download{end}")),
        None => folder.join(program),
    };
    let disk = |e: std::io::Error| Trouble::Disk(e.to_string());
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(disk)?;
    }
    let found = download(url, &file, stop, say)?;
    if print.is_some_and(|print| print != found) {
        return Err(Trouble::Print);
    }
    if packed.is_some() {
        say(Doing::Installs);
        // It refuses what would go out of the folder. By its name alone: a
        // `C:` before it would be the name of a computer for some.
        let name = file.file_name().unwrap_or_default().to_owned();
        let line = vec![unpacks(), "--no-same-owner".into(), "-xf".into(), name];
        run(line, folder, stop)?;
        std::fs::remove_file(&file).map_err(disk)?;
    }
    Ok(program.to_path_buf())
}

/// Writes what is at this address in a file, and gives its print.
fn download(
    url: &str,
    file: &Path,
    stop: &AtomicBool,
    say: &mut dyn FnMut(Doing),
) -> Result<String, Trouble> {
    let net = |e: String| Trouble::Net(e);
    let disk = |e: std::io::Error| Trouble::Disk(e.to_string());
    let agent = Client::new(Wait::DownloadOf(MOST)).agent();
    let mut answer = agent.get(url).call().map_err(|e| net(e.to_string()))?;
    if answer.status().as_u16() != 200 {
        return Err(net(format!("HTTP {}", answer.status().as_u16())));
    }
    let whole = answer.body().content_length();
    if whole.is_some_and(|whole| whole > MOST) {
        return Err(Trouble::Large);
    }
    let body = answer.body_mut().with_config().limit(MOST + 1);
    let mut body = body.reader();
    let mut out = std::fs::File::create(file).map_err(disk)?;
    let (mut print, mut here) = (Sha256::new(), 0u64);
    let mut room = vec![0u8; 1 << 16];
    let mut told = 0;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(Trouble::Stopped);
        }
        let read = body.read(&mut room).map_err(|e| net(e.to_string()))?;
        if read == 0 {
            break;
        }
        here += read as u64;
        if here > MOST {
            return Err(Trouble::Large);
        }
        print.update(&room[..read]);
        out.write_all(&room[..read]).map_err(disk)?;
        // Not at each piece: a word a megabyte is enough.
        if here - told > 1 << 20 {
            told = here;
            say(Doing::Downloads(here, whole));
        }
    }
    out.sync_all().map_err(disk)?;
    Ok(print
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Installs a package of npm there, and finds its program.
fn by_npm(
    npm: OsString,
    package: &str,
    folder: &Path,
    stop: &AtomicBool,
    say: &mut dyn FnMut(Doing),
) -> Result<PathBuf, Trouble> {
    say(Doing::Installs);
    // Its own project: npm would look for one above.
    let disk = |e: std::io::Error| Trouble::Disk(e.to_string());
    std::fs::write(folder.join("package.json"), "{\"private\":true}\n").map_err(disk)?;
    let mut line = vec![npm];
    line.extend(
        [
            "install",
            "--no-audit",
            "--no-fund",
            "--loglevel=error",
            "--",
        ]
        .map(OsString::from),
    );
    line.push(package.into());
    run(line, folder, stop)?;
    let name = match package.strip_prefix('@') {
        Some(rest) => format!("@{}", rest.split('@').next().unwrap_or(rest)),
        None => package.split('@').next().unwrap_or(package).to_owned(),
    };
    let modules = Path::new("node_modules");
    let said = std::fs::read_to_string(folder.join(modules).join(&name).join("package.json"));
    let said: Value = said
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .ok_or(Trouble::NoProgram)?;
    let program = program_of(&said["bin"], &name).ok_or(Trouble::NoProgram)?;
    let mut program = modules.join(".bin").join(program);
    if cfg!(windows) {
        program.set_extension("cmd");
    }
    Ok(program)
}

/// The program of a package: the one that has its name, else its first.
fn program_of(bin: &Value, package: &str) -> Option<String> {
    let short = package.rsplit('/').next().unwrap_or(package);
    let name = match bin {
        Value::String(_) => short.to_owned(),
        Value::Object(all) if all.contains_key(short) => short.to_owned(),
        Value::Object(all) => all.keys().next()?.clone(),
        _ => return None,
    };
    is_word(&name).then_some(name)
}

/// Runs what installs, without the variables that hold a secret.
fn run(line: Vec<OsString>, folder: &Path, stop: &AtomicBool) -> Result<(), Trouble> {
    let id = TaskId::random().map_err(|e| Trouble::Install(e.to_string()))?;
    let env = secret_variables(&[])
        .into_iter()
        .map(|name| (name.into(), None));
    let order = Order {
        id,
        command: String::new(),
        through: line,
        folder: folder.to_path_buf(),
        room: None,
        limit: Some(WITHIN),
        env: env.collect(),
        outputs: Outputs::Together,
        may: &|| true,
    };
    let mut last = String::new();
    let done = process::run(order, stop, &mut |step| {
        if let Step::Line(line) = step
            && let line = String::from_utf8_lossy(line)
            && !line.trim().is_empty()
        {
            last = line.trim().to_owned();
        }
    });
    match done.ended() {
        Ended::Succeeded => Ok(()),
        Ended::Stopped => Err(Trouble::Stopped),
        Ended::NotStarted(why) => Err(Trouble::Install(why.clone())),
        Ended::Failed(_) | Ended::TimedOut | Ended::Lost => Err(Trouble::Install(safe_line(&last))),
    }
}

/// Whether a program is one that was installed here.
pub fn is_here(store: &Path, program: &Path) -> bool {
    program.starts_with(store)
}

/// Erases what no agent of the settings uses any more.
pub fn sweep(store: &Path, used: &[PathBuf]) {
    let folders = |of: &Path| {
        let all = std::fs::read_dir(of).into_iter().flatten().flatten();
        all.map(|one| one.path()).filter(|path| path.is_dir())
    };
    for agent in folders(store) {
        for version in folders(&agent) {
            if !used.iter().any(|program| program.starts_with(&version)) {
                let _ = std::fs::remove_dir_all(&version);
            }
        }
        // Only when nothing is left in it.
        let _ = std::fs::remove_dir(&agent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn entry(id: &str, distribution: &str) -> String {
        format!(
            r#"{{"id":"{id}","name":"Agent {id}","version":"1.2.0","description":"It helps",
                "license":"MIT","website":"https://example.com/{id}","distribution":{distribution}}}"#
        )
    }

    fn offers(all: &[String]) -> Vec<Offer> {
        let list = format!(r#"{{"version":"1.0.0","agents":[{}]}}"#, all.join(","));
        read(&list, "macos", "aarch64").unwrap()
    }

    #[test]
    fn the_list_says_what_there_is_for_this_computer() {
        let print = "A".repeat(64);
        let file = format!(
            r#"{{"binary":{{"darwin-aarch64":{{"archive":"https://example.com/a.tar.gz",
                "cmd":"./bin/a","args":["acp"],"sha256":"{print}"}}}},"npx":{{"package":"a@1.2.0"}}}}"#
        );
        let all = offers(&[
            entry(
                "b",
                r#"{"npx":{"package":"@nora/b@1.2.0","args":["--acp"]}}"#,
            ),
            entry("a", &file),
            entry(
                "c",
                r#"{"binary":{"linux-x86_64":{"archive":"https://x.io/c","cmd":"c"}}}"#,
            ),
            entry("d", r#"{"uvx":{"package":"d==1.2.0"}}"#),
            entry("e", r#"{"npx":{"package":"e@1.2.0","env":{"E":"1"}}}"#),
        ]);
        let ids: Vec<&str> = all.iter().map(|one| one.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c", "d", "e"]);
        let file = How::File {
            url: "https://example.com/a.tar.gz".into(),
            print: Some("a".repeat(64)),
            program: Path::new("bin").join("a"),
        };
        assert_eq!(all[0].how, Some(file));
        assert_eq!(
            (all[0].args.as_slice(), all[0].license.as_str()),
            (&["acp".to_owned()][..], "MIT")
        );
        assert_eq!(all[1].how, Some(How::Npm("@nora/b@1.2.0".into())));
        // Not for this computer, by another tool, or with a variable to set.
        assert!(all[2..].iter().all(|one| one.how.is_none()));
        assert!(read("{}", "linux", "x86_64").is_err());
    }

    /// Whoever writes the list does not choose where VYRON writes, nor what
    /// it runs to install.
    #[test]
    fn an_odd_entry_is_not_shown() {
        let file = |url: &str, cmd: &str, print: &str| {
            format!(
                r#"{{"binary":{{"darwin-aarch64":{{"archive":"{url}","cmd":"{cmd}"{print}}}}}}}"#
            )
        };
        let good = "https://example.com/a.zip";
        for odd in [
            entry("../a", r#"{"npx":{"package":"a"}}"#),
            entry("a", &file("http://example.com/a.zip", "a", "")),
            entry("a", &file(good, "../a", "")),
            entry("a", &file(good, "/bin/sh", "")),
            entry("a", &file(good, "", "")),
            entry("a", &file(good, "a", r#","sha256":"12""#)),
            entry("a", r#"{"npx":{"package":"--global"}}"#),
            entry("a", r#"{"npx":{"package":"https://example.com/a.tgz"}}"#),
            entry("a", r#"{"npx":{"package":"../a"}}"#),
            entry("a", r#"{"npx":{"package":"a b"}}"#),
        ] {
            let shown = offers(std::slice::from_ref(&odd));
            assert!(shown.iter().all(|one| one.how.is_none()), "{odd}");
        }
    }

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl Folder {
        fn new(name: &str) -> Folder {
            let id = TaskId::random().unwrap();
            let folder = std::env::temp_dir().join(format!("vyron-public-{name}-{id}"));
            std::fs::create_dir_all(&folder).unwrap();
            Folder(folder)
        }
    }

    /// Gives these bytes to whoever asks, `times` times.
    fn serves(bytes: Vec<u8>, times: usize) -> String {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = door.local_addr().unwrap();
        std::thread::spawn(move || {
            for _ in 0..times {
                let (mut one, _) = door.accept().unwrap();
                let _ = one.read(&mut [0; 4096]);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                );
                let _ = one.write_all(head.as_bytes());
                let _ = one.write_all(&bytes);
            }
        });
        format!("http://{at}")
    }

    fn print_of(bytes: &[u8]) -> String {
        let print = Sha256::digest(bytes);
        print.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn one(url: String, print: Option<String>, program: &str) -> Offer {
        Offer {
            id: "helper".into(),
            name: "Helper".into(),
            version: "1.2.0".into(),
            about: String::new(),
            license: String::new(),
            page: None,
            how: Some(How::File {
                url,
                print,
                program: program.into(),
            }),
            args: Vec::new(),
        }
    }

    #[test]
    fn what_is_installed_is_what_the_list_says() {
        let folder = Folder::new("whole");
        let made = folder.0.join("made");
        std::fs::create_dir_all(made.join("bin")).unwrap();
        std::fs::write(made.join("bin/helper"), "it helps").unwrap();
        let packed = std::process::Command::new("tar")
            .args(["-czf", "a.tar.gz", "-C", "made", "bin"])
            .current_dir(&folder.0)
            .status()
            .unwrap();
        assert!(packed.success());
        let bytes = std::fs::read(folder.0.join("a.tar.gz")).unwrap();
        let store = folder.0.join("agents");
        let url = format!("{}/a.tar.gz", serves(bytes.clone(), 2));
        let stop = AtomicBool::new(false);
        // Another print: nothing of it stays.
        let bad = one(url.clone(), Some("0".repeat(64)), "bin/helper");
        assert_eq!(
            install(&bad, &store, &stop, &mut |_| {}),
            Err(Trouble::Print)
        );
        assert_eq!(std::fs::read_dir(store.join("helper")).unwrap().count(), 0);
        let good = one(url, Some(print_of(&bytes)), "bin/helper");
        let program = install(&good, &store, &stop, &mut |_| {}).unwrap();
        assert_eq!(
            program,
            store.join("helper").join("1.2.0").join("bin/helper")
        );
        assert_eq!(std::fs::read_to_string(&program).unwrap(), "it helps");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = program.metadata().unwrap().permissions().mode();
            assert_ne!(mode & 0o100, 0, "it can be started");
        }
        assert!(is_here(&store, &program) && !is_here(&store, &folder.0.join("a")));
        // It stays while an agent of the settings uses it.
        sweep(&store, std::slice::from_ref(&program));
        assert!(program.exists());
        sweep(&store, &[]);
        assert!(!store.join("helper").exists());
    }

    #[test]
    fn a_program_alone_is_installed_and_a_stop_leaves_nothing() {
        let folder = Folder::new("alone");
        let store = folder.0.join("agents");
        let url = format!("{}/helper", serves(b"it helps".to_vec(), 3));
        let stop = AtomicBool::new(false);
        let program = install(
            &one(url.clone(), None, "helper"),
            &store,
            &stop,
            &mut |_| {},
        );
        assert_eq!(std::fs::read(program.unwrap()).unwrap(), b"it helps");
        // Again, in its own place.
        assert!(
            install(
                &one(url.clone(), None, "helper"),
                &store,
                &stop,
                &mut |_| {}
            )
            .is_ok()
        );
        stop.store(true, Ordering::Relaxed);
        let mut other = one(url, None, "helper");
        other.version = "1.3.0".into();
        assert_eq!(
            install(&other, &store, &stop, &mut |_| {}),
            Err(Trouble::Stopped)
        );
        let kept: Vec<_> = std::fs::read_dir(store.join("helper")).unwrap().collect();
        assert_eq!(kept.len(), 1);
    }

    /// An archive whose program is a link to something of the computer is not
    /// that agent.
    #[cfg(unix)]
    #[test]
    fn a_program_out_of_its_folder_is_refused() {
        let folder = Folder::new("link");
        use std::os::unix::fs::PermissionsExt;
        let other = folder.0.join("other");
        std::fs::write(&other, "of the person").unwrap();
        let mode = |mode| std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&other, mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&other, folder.0.join("helper")).unwrap();
        let packed = std::process::Command::new("tar")
            .args(["-czf", "a.tgz", "helper"])
            .current_dir(&folder.0)
            .status()
            .unwrap();
        assert!(packed.success());
        let url = format!(
            "{}/a.tgz",
            serves(std::fs::read(folder.0.join("a.tgz")).unwrap(), 1)
        );
        let done = install(
            &one(url, None, "helper"),
            &folder.0.join("agents"),
            &AtomicBool::new(false),
            &mut |_| {},
        );
        assert_eq!(done, Err(Trouble::NoProgram));
        // Nor does it get a right by it.
        let now = other.metadata().unwrap().permissions().mode();
        assert_eq!(now & 0o777, 0o600);
    }

    /// With a made-up npm, which writes what it was asked and a package of its
    /// own: the real one asks its registry.
    #[cfg(unix)]
    #[test]
    fn a_package_is_installed_in_a_folder_of_its_own() {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new("npm");
        let npm = folder.0.join("npm");
        let script = "#!/bin/sh\necho \"$*\" > asked\nd=node_modules/@nora/helper\n\
                      mkdir -p $d node_modules/.bin\n\
                      echo '{\"bin\":{\"helper\":\"h.js\"}}' > $d/package.json\n\
                      echo hi > node_modules/.bin/helper\n";
        std::fs::write(&npm, script).unwrap();
        std::fs::set_permissions(&npm, std::fs::Permissions::from_mode(0o755)).unwrap();
        let place = folder.0.join("place");
        std::fs::create_dir_all(&place).unwrap();
        let stop = AtomicBool::new(false);
        let install =
            |npm: &Path| by_npm(npm.into(), "@nora/helper@1.2.0", &place, &stop, &mut |_| {});
        let program = install(&npm).unwrap();
        assert_eq!(program, Path::new("node_modules/.bin/helper"));
        assert!(place.join(program).exists());
        // The package comes after the options, in a project of its own.
        let asked = std::fs::read_to_string(place.join("asked")).unwrap();
        assert!(
            asked.trim_end().ends_with(" -- @nora/helper@1.2.0"),
            "{asked}"
        );
        assert!(place.join("package.json").exists());
        std::fs::write(&npm, "#!/bin/sh\necho 'no such package' >&2\nexit 1\n").unwrap();
        assert_eq!(
            install(&npm),
            Err(Trouble::Install("no such package".into()))
        );
    }

    #[test]
    fn the_program_of_a_package_has_its_name() {
        let bin = |text: &str| serde_json::from_str::<Value>(text).unwrap();
        assert_eq!(
            program_of(&bin(r#""a.js""#), "@nora/helper").as_deref(),
            Some("helper")
        );
        let two = bin(r#"{"other":"o.js","helper":"h.js"}"#);
        assert_eq!(program_of(&two, "helper").as_deref(), Some("helper"));
        assert_eq!(
            program_of(&bin(r#"{"talk":"t.js"}"#), "helper").as_deref(),
            Some("talk")
        );
        assert_eq!(program_of(&bin(r#"{"../x":"t.js"}"#), "helper"), None);
        assert_eq!(program_of(&Value::Null, "helper"), None);
    }
}
