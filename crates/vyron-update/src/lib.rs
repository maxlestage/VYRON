//! The updates of VYRON.
//!
//! Each release on GitHub carries a manifest, `vyron-update.json`: its
//! version, and for each system the files that update VYRON there, with
//! their SHA-256 and size. Beside it, `vyron-update.json.sig` is the
//! Ed25519 signature of the manifest, made by the CI with a key kept in a
//! secret of the repository. VYRON reads the list of releases, keeps the
//! newest one of its channel (previews only if asked, or if it is itself a
//! preview of the same number), and trusts its
//! manifest only if the signature is one of [`TRUSTED_KEYS`] and the
//! manifest says the version of the release. The file of this system is
//! then downloaded and kept only if it is what the manifest says.
//!
//! A program of its own (an archive, an AppImage) is replaced in place,
//! then VYRON starts again; an installed one (`.app`, `.msi`, `.deb`,
//! `.rpm`) gets its installer, opened for the person to finish.

use aws_lc_rs::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The releases of VYRON, newest first.
pub const RELEASES_URL: &str = "https://api.github.com/repos/maxlestage/VYRON/releases?per_page=30";

/// The name of the manifest in a release.
pub const MANIFEST: &str = "vyron-update.json";

/// The name of its signature in a release.
pub const SIGNATURE: &str = "vyron-update.json.sig";

/// The version of the format of the manifest this VYRON reads.
pub const FORMAT: u32 = 1;

/// The public keys whose signatures VYRON trusts, in base64: the key the
/// CI signs with, then a key of rescue, kept off line, that signs only if
/// the first is lost or stolen. A new key is added here, in a release
/// signed with one of these, before it signs anything.
pub const TRUSTED_KEYS: &[&str] = &[
    "R9YS2tZTAqRxVyZWyANGMtE6PkJRe8oQhbf+w9vP6XY=",
    "WY9gwFhiZin+kxsB3M327WwydHcSxj4EUwLD+sM3ce8=",
];

/// How long a manifest is believed, from when it was signed: a year. An
/// old manifest served in place of the new one stops being believed.
pub const VALID_FOR: u64 = 365 * 24 * 60 * 60;

/// The most the list of releases may weigh.
pub const MOST_RELEASES: usize = 8 << 20;
/// The most a manifest or a signature may weigh.
pub const MOST_MANIFEST: usize = 256 << 10;
/// The most a file of an update may weigh.
pub const MOST_FILE: usize = 512 << 20;

/// What downloads a file: its address and the most bytes it may have,
/// to its bytes or why not. [`http_get`] in VYRON, a table in the tests.
pub type Get<'a> = dyn Fn(&str, usize) -> Result<Vec<u8>, String> + 'a;

/// Which releases are offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Channel {
    /// The stable versions only; and to a VYRON that is itself a preview,
    /// the next previews of its number.
    #[default]
    Stable,
    /// The previews too (`0.3.0-beta.1`).
    Preview,
}

/// What updates VYRON on a system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The program alone, for a VYRON unpacked from an archive.
    Exe,
    /// The AppImage (Linux).
    Appimage,
    /// The `.deb` (Debian, Ubuntu).
    Deb,
    /// The `.rpm` (Fedora, openSUSE).
    Rpm,
    /// The `.dmg` with `VYRON.app` (macOS).
    Dmg,
    /// The `.msi` (Windows).
    Msi,
}

/// A file of a release, as the manifest says it must be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    /// Its name among the files of the release.
    pub name: String,
    /// Its SHA-256, in hexadecimal.
    pub sha256: String,
    /// Its size, in bytes.
    pub size: u64,
}

/// The manifest of a release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// The version of its format.
    pub format: u32,
    /// The version it brings, without `v`.
    pub version: String,
    /// For each system (`linux-x86_64`, `macos-arm64`…), its files.
    pub files: BTreeMap<String, BTreeMap<Kind, File>>,
    /// Until when it is believed, in seconds since 1970: signed with the
    /// rest, so that no one can serve an old one for ever.
    #[serde(default)]
    pub expires: u64,
}

/// A release, as GitHub lists it: what VYRON reads of it.
#[derive(Debug, Clone, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}

/// A file of a release on GitHub.
#[derive(Debug, Clone, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// A newer version, its manifest checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    /// Its version.
    pub version: semver::Version,
    /// Whether it is a preview.
    pub preview: bool,
    /// Its notes, as written on its release.
    pub notes: String,
    /// The page of its release.
    pub page: String,
    /// When it was published (`2026-12-20T10:00:00Z`), if said.
    pub date: Option<String>,
    /// The files that update VYRON on this system, and their addresses.
    pub files: BTreeMap<Kind, (File, String)>,
}

/// Why there is no update to offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    /// Something could not be downloaded: why.
    Network(String),
    /// The list of releases or a manifest is not one: what is wrong.
    Unreadable(String),
    /// The newest release is signed, but not by a key VYRON trusts, or its
    /// manifest was changed after it was signed: which release.
    BadSignature(String),
    /// The manifest of a release says another version than the release:
    /// an old manifest put on a newer release.
    WrongVersion(String),
    /// The manifest is of a format this VYRON does not read.
    Format(u32),
    /// The release has no file for this system and this way of installing.
    NoFile,
    /// A file is larger than the manifest says, or than [`MOST_FILE`].
    TooBig(String),
    /// A file is not what the manifest says: which.
    Tampered(String),
    /// The update could not be put in place: why.
    Install(String),
    /// The update could not be put in place, and the program that was moved
    /// aside for it could not come back.
    Moved {
        /// Why the update could not be put in place.
        why: String,
        /// Where the program is now.
        program: PathBuf,
    },
    /// The manifest of the newest release is too old to be believed:
    /// which release.
    Expired(String),
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UpdateError::Network(why) => write!(f, "network: {why}"),
            UpdateError::Unreadable(why) => write!(f, "unreadable: {why}"),
            UpdateError::BadSignature(tag) => write!(f, "{tag}: the signature is not valid"),
            UpdateError::WrongVersion(tag) => {
                write!(f, "{tag}: the manifest is of another version")
            }
            UpdateError::Format(n) => write!(f, "manifest of format {n}, {FORMAT} expected"),
            UpdateError::NoFile => write!(f, "no file for this system"),
            UpdateError::TooBig(name) => write!(f, "{name}: too big"),
            UpdateError::Tampered(name) => write!(f, "{name}: not the file of the manifest"),
            UpdateError::Install(why) => write!(f, "install: {why}"),
            UpdateError::Moved { why, program } => {
                write!(f, "install: {why}; VYRON is now {}", program.display())
            }
            UpdateError::Expired(tag) => write!(f, "{tag}: its manifest expired"),
        }
    }
}

impl std::error::Error for UpdateError {}

/// The name of this system in the manifests, if VYRON is built for it.
pub fn platform() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("linux-x86_64"),
        ("linux", "aarch64") => Some("linux-arm64"),
        ("macos", "aarch64") => Some("macos-arm64"),
        ("macos", "x86_64") => Some("macos-x86_64"),
        ("windows", "x86_64") => Some("windows-x86_64"),
        _ => None,
    }
}

/// The SHA-256 of bytes, in hexadecimal.
pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A new key pair: the private key (PKCS#8, base64), to keep secret, and
/// the public key (base64), for [`TRUSTED_KEYS`].
pub fn new_key() -> Result<(String, String), String> {
    let rng = aws_lc_rs::rand::SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|e| e.to_string())?;
    let public = public_key(&BASE64.encode(pkcs8.as_ref()))?;
    Ok((BASE64.encode(pkcs8.as_ref()), public))
}

/// The public key (base64) of a private key (PKCS#8, base64).
pub fn public_key(private: &str) -> Result<String, String> {
    let pair = pair(private)?;
    Ok(BASE64.encode(pair.public_key().as_ref()))
}

fn pair(private: &str) -> Result<Ed25519KeyPair, String> {
    let der = BASE64
        .decode(private.trim())
        .map_err(|e| format!("the key is not base64: {e}"))?;
    Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der).map_err(|e| format!("not a key: {e}"))
}

/// The signature (base64) of bytes with a private key (PKCS#8, base64):
/// what the CI writes in [`SIGNATURE`].
pub fn sign(bytes: &[u8], private: &str) -> Result<String, String> {
    Ok(BASE64.encode(pair(private)?.sign(bytes).as_ref()))
}

/// Whether `signature` (base64) is the signature of `bytes` by one of
/// `keys` (base64).
pub fn verify(bytes: &[u8], signature: &str, keys: &[&str]) -> bool {
    let Ok(signature) = BASE64.decode(signature.trim()) else {
        return false;
    };
    keys.iter().any(|key| {
        BASE64.decode(key).is_ok_and(|key| {
            UnparsedPublicKey::new(&ED25519, key)
                .verify(bytes, &signature)
                .is_ok()
        })
    })
}

/// Whether a release is offered to a VYRON of version `current`.
/// `prerelease` is what GitHub says of it: a stable number marked as a
/// preview is one, and so is a preview number that is not marked.
fn offered(
    new: &semver::Version,
    prerelease: bool,
    current: &semver::Version,
    channel: Channel,
) -> bool {
    if new <= current {
        return false;
    }
    if channel == Channel::Preview {
        return true;
    }
    if new.pre.is_empty() {
        return !prerelease;
    }
    // Who has a preview did not always choose the previews (the first version
    // may be one): it leads to the next ones of its number, which may repair
    // it, then to its stable version.
    let number = |v: &semver::Version| (v.major, v.minor, v.patch);
    !current.pre.is_empty() && number(new) == number(current)
}

/// The newest release of `channel` newer than `current`, its manifest
/// signed by one of `keys`, with the files of `platform`; None when
/// VYRON is up to date. Releases without a manifest (made before VYRON
/// could update itself) are passed over; a manifest that does not check
/// stops everything: it is said, not passed over.
pub fn find(
    current: &str,
    channel: Channel,
    platform: &str,
    releases_url: &str,
    get: &Get<'_>,
    keys: &[&str],
) -> Result<Option<Update>, UpdateError> {
    let current = semver::Version::parse(current)
        .map_err(|e| UpdateError::Unreadable(format!("{current}: {e}")))?;
    let bytes = get(releases_url, MOST_RELEASES).map_err(UpdateError::Network)?;
    let releases: Vec<Release> =
        serde_json::from_slice(&bytes).map_err(|e| UpdateError::Unreadable(e.to_string()))?;
    let mut newer: Vec<(semver::Version, Release)> = releases
        .into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let v = semver::Version::parse(r.tag_name.trim_start_matches('v')).ok()?;
            offered(&v, r.prerelease, &current, channel).then_some((v, r))
        })
        .collect();
    newer.sort_by(|a, b| b.0.cmp(&a.0));
    for (version, release) in newer {
        let asset = |name: &str| release.assets.iter().find(|a| a.name == name);
        let (Some(manifest), Some(signature)) = (asset(MANIFEST), asset(SIGNATURE)) else {
            continue;
        };
        let manifest_bytes =
            get(&manifest.browser_download_url, MOST_MANIFEST).map_err(UpdateError::Network)?;
        let signature =
            get(&signature.browser_download_url, MOST_MANIFEST).map_err(UpdateError::Network)?;
        if !verify(&manifest_bytes, &String::from_utf8_lossy(&signature), keys) {
            return Err(UpdateError::BadSignature(release.tag_name));
        }
        let read: Manifest = serde_json::from_slice(&manifest_bytes)
            .map_err(|e| UpdateError::Unreadable(format!("{MANIFEST}: {e}")))?;
        if read.format != FORMAT {
            return Err(UpdateError::Format(read.format));
        }
        if semver::Version::parse(&read.version).ok() != Some(version.clone()) {
            return Err(UpdateError::WrongVersion(release.tag_name));
        }
        if read.expires <= now() {
            return Err(UpdateError::Expired(release.tag_name));
        }
        let files = read
            .files
            .get(platform)
            .into_iter()
            .flatten()
            .filter_map(|(kind, file)| {
                // A file of another size than the manifest says is not
                // offered: it would be refused once downloaded.
                let asset = asset(&file.name).filter(|a| a.size == file.size)?;
                Some((*kind, (file.clone(), asset.browser_download_url.clone())))
            })
            .collect();
        return Ok(Some(Update {
            preview: !version.pre.is_empty(),
            version,
            notes: release.body.unwrap_or_default(),
            page: release.html_url,
            date: release.published_at,
            files,
        }));
    }
    Ok(None)
}

/// Downloads the file of `kind` of an update and checks it is the one of
/// the manifest: its bytes.
pub fn download(update: &Update, kind: Kind, get: &Get<'_>) -> Result<Vec<u8>, UpdateError> {
    let (file, url) = update.files.get(&kind).ok_or(UpdateError::NoFile)?;
    if file.size > MOST_FILE as u64 {
        return Err(UpdateError::TooBig(file.name.clone()));
    }
    let bytes = get(url, file.size as usize).map_err(UpdateError::Network)?;
    if bytes.len() as u64 > file.size {
        return Err(UpdateError::TooBig(file.name.clone()));
    }
    if bytes.len() as u64 != file.size || sha256(&bytes) != file.sha256.to_ascii_lowercase() {
        return Err(UpdateError::Tampered(file.name.clone()));
    }
    Ok(bytes)
}

/// How VYRON was installed here, which says how it is updated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Install {
    /// A program of its own, unpacked from an archive: replaced in place.
    Program(PathBuf),
    /// An AppImage: replaced in place.
    AppImage(PathBuf),
    /// Installed by an installer of this kind: the new installer is opened.
    Installer(Kind),
}

impl Install {
    /// How the VYRON that runs was installed.
    pub fn here() -> Install {
        let exe = place_now(std::env::current_exe().unwrap_or_default());
        let program_files = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
            .iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from)
            .collect::<Vec<_>>();
        Install::of(
            &exe,
            std::env::consts::OS,
            std::env::var_os("APPIMAGE").map(PathBuf::from),
            &program_files,
            Path::new("/etc/debian_version").exists(),
        )
    }

    /// How a VYRON at `exe` was installed on `os`, with `appimage` the
    /// AppImage it runs from, `program_files` the folders of programs of
    /// Windows, and whether the system is a Debian.
    pub fn of(
        exe: &Path,
        os: &str,
        appimage: Option<PathBuf>,
        program_files: &[PathBuf],
        debian: bool,
    ) -> Install {
        match os {
            "linux" => {
                if let Some(image) = appimage {
                    Install::AppImage(image)
                } else if exe.starts_with("/usr") || exe.starts_with("/opt") {
                    Install::Installer(if debian { Kind::Deb } else { Kind::Rpm })
                } else {
                    Install::Program(exe.to_path_buf())
                }
            }
            "macos" if exe.to_string_lossy().contains(".app/Contents/MacOS/") => {
                Install::Installer(Kind::Dmg)
            }
            "windows" if program_files.iter().any(|p| windows_under(exe, p)) => {
                Install::Installer(Kind::Msi)
            }
            _ => Install::Program(exe.to_path_buf()),
        }
    }

    /// The file of an update this installation needs.
    pub fn kind(&self) -> Kind {
        match self {
            Install::Program(_) => Kind::Exe,
            Install::AppImage(_) => Kind::Appimage,
            Install::Installer(kind) => *kind,
        }
    }
}

/// Whether a Windows path is in a folder, whatever the case of its letters
/// and its separators.
fn windows_under(path: &Path, folder: &Path) -> bool {
    let text = |p: &Path| p.to_string_lossy().to_lowercase().replace('/', "\\");
    let folder = text(folder);
    let folder = folder.trim_end_matches('\\');
    !folder.is_empty() && text(path).starts_with(&format!("{folder}\\"))
}

/// What was done with an update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    /// The program was replaced: VYRON starts again from it.
    Restart(PathBuf),
    /// The installer was saved there, to be opened.
    Installer(PathBuf),
}

/// Puts a downloaded update in place: the program replaced (the old one
/// keeps running until VYRON starts again), or the installer saved in
/// `downloads`. After an error, the program is still at its place, but for
/// [`UpdateError::Moved`].
pub fn apply(
    install: &Install,
    file: &File,
    bytes: &[u8],
    downloads: &Path,
) -> Result<Applied, UpdateError> {
    let fail = |e: std::io::Error| UpdateError::Install(e.to_string());
    match install {
        Install::Program(target) | Install::AppImage(target) => {
            let folder = target
                .parent()
                .ok_or_else(|| UpdateError::Install("no folder".into()))?;
            let name = target
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let fresh = write_fresh(folder, &name, bytes).map_err(fail)?;
            if let Err(e) = executable(&fresh) {
                let _ = std::fs::remove_file(&fresh);
                return Err(fail(e));
            }
            // A program that runs cannot be replaced on Windows, but it can
            // be renamed: the old one goes when VYRON starts again.
            let old = cfg!(windows).then(|| old_program(target));
            exchange(&fresh, target, old.as_deref(), &|from, to| {
                std::fs::rename(from, to)
            })?;
            Ok(Applied::Restart(target.clone()))
        }
        Install::Installer(_) => {
            if !safe_name(&file.name) {
                return Err(UpdateError::Install(format!("{}: bad name", file.name)));
            }
            std::fs::create_dir_all(downloads).map_err(fail)?;
            let path = downloads.join(&file.name);
            let fresh = write_fresh(downloads, &file.name, bytes).map_err(fail)?;
            if let Err(e) = std::fs::rename(&fresh, &path) {
                let _ = std::fs::remove_file(&fresh);
                return Err(fail(e));
            }
            Ok(Applied::Installer(path))
        }
    }
}

/// Puts `fresh` at the place of the program `target`, which is first moved
/// to `old` where a program that runs cannot be replaced. If a step fails,
/// the program comes back to its place, and `fresh` is removed. The steps
/// go through `rename`: the tests make any of them fail, on any system.
///
/// After [`UpdateError::Moved`] the only program left is `old`: the next
/// try does not touch it, and puts `fresh` at the empty place.
fn exchange(
    fresh: &Path,
    target: &Path,
    old: Option<&Path>,
    rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), UpdateError> {
    let fail = |e: std::io::Error| UpdateError::Install(e.to_string());
    let put = || {
        let Some(old) = old else {
            return rename(fresh, target).map_err(fail);
        };
        let moved = |why: std::io::Error| UpdateError::Moved {
            why: why.to_string(),
            program: old.to_path_buf(),
        };
        if !target.exists() && old.exists() {
            return rename(fresh, target).map_err(moved);
        }
        // It takes the place of the one of an update before, never removed
        // first: it could be the only program left.
        rename(target, old).map_err(fail)?;
        let Err(why) = rename(fresh, target) else {
            return Ok(());
        };
        // Better the version before than none.
        match rename(old, target) {
            Ok(()) => Err(fail(why)),
            Err(_) => Err(moved(why)),
        }
    };
    let done = put();
    if done.is_err() {
        let _ = std::fs::remove_file(fresh);
    }
    done
}

/// Writes `bytes` in a new file of `folder`, of a name no one can guess,
/// made by this call alone (never a file or a link already there), and on
/// the disk before it is renamed: only the owner can touch it meanwhile.
fn write_fresh(folder: &Path, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use aws_lc_rs::rand::SecureRandom;
    use std::io::Write;
    let mut random = [0u8; 12];
    aws_lc_rs::rand::SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| std::io::Error::other("no randomness"))?;
    let tag: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let fresh = folder.join(format!(".{name}.{tag}{FRESH_END}"));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = options.open(&fresh)?;
    let written = out.write_all(bytes).and_then(|()| out.sync_all());
    if let Err(e) = written {
        drop(out);
        let _ = std::fs::remove_file(&fresh);
        return Err(e);
    }
    Ok(fresh)
}

/// How the name of a file being written ends.
const FRESH_END: &str = ".new";

/// How old a file being written is when nothing writes it any more.
const LEFT_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// How the name of a program replaced on Windows ends.
const OLD_END: &str = ".old.exe";

/// Where the program replaced on Windows waits to be removed.
pub fn old_program(target: &Path) -> PathBuf {
    target.with_extension("old.exe")
}

/// The place an old program had: `vyron.exe` for `vyron.old.exe`, none for
/// a program that is not an old one.
fn place_of(old: &Path) -> Option<PathBuf> {
    let name = old.file_name()?.to_str()?;
    let stem = name.strip_suffix(OLD_END).filter(|s| !s.is_empty())?;
    Some(old.with_file_name(format!("{stem}.exe")))
}

/// Where the program that runs is now: started as an old one, it may have
/// been put back to its place since, and the system still says the name it
/// had.
fn place_now(exe: PathBuf) -> PathBuf {
    match place_of(&exe) {
        Some(place) if !exe.exists() && place.exists() => place,
        _ => exe,
    }
}

/// Repairs and removes what an update left behind. Called when VYRON
/// starts, before [`Install::here`].
pub fn clean_after_update() {
    if cfg!(windows)
        && let Ok(exe) = std::env::current_exe()
    {
        settle_old(&exe);
    }
    if let Install::Program(program) | Install::AppImage(program) = Install::here() {
        remove_unfinished(&program, LEFT_FOR);
    }
}

/// The old program, once VYRON runs from `exe`. Normally `exe` is the new
/// one: the old one is removed. But an update cut short (the computer
/// stopped, or see [`UpdateError::Moved`]) leaves the old one alone, opened
/// by hand: it takes its name back, and the shortcuts work again.
fn settle_old(exe: &Path) {
    match place_of(exe) {
        Some(place) if !place.exists() => {
            let _ = std::fs::rename(exe, place);
        }
        // Both are there: the person opened the old one on purpose.
        Some(_) => {}
        None => {
            let _ = std::fs::remove_file(old_program(exe));
        }
    }
}

/// Removes the updates of `program` never finished (VYRON closed while it
/// wrote one), of `age` at least: another VYRON may be writing a newer one.
fn remove_unfinished(program: &Path, age: Duration) {
    let (Some(folder), Some(name)) = (program.parent(), program.file_name()) else {
        return;
    };
    let start = format!(".{}.", name.to_string_lossy());
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        // Exactly the names of `write_fresh`: any other file is not ours.
        let ours = entry.file_name().to_str().is_some_and(|n| {
            n.strip_prefix(&start)
                .and_then(|n| n.strip_suffix(FRESH_END))
                .is_some_and(|t| t.len() == 24 && t.bytes().all(|b| b.is_ascii_hexdigit()))
        });
        let left = || {
            let written = entry.metadata().and_then(|m| m.modified()).ok()?;
            Some(written.elapsed().ok()? >= age)
        };
        if ours && left() == Some(true) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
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

/// Whether a name of the manifest is a plain file name.
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '~' | '+'))
}

/// Opens an installer with the program the system gives it, which shows its
/// own window: the `.dmg`
/// in the Finder, the `.msi` with Windows Installer, the `.deb` or `.rpm`
/// with the software center.
pub fn open_with_system(path: &Path) -> std::io::Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("msiexec");
        c.arg("/i");
        c
    } else {
        std::process::Command::new("xdg-open")
    };
    command.arg(path).spawn().map(|_| ())
}

/// The files of a release of `version` that VYRON updates itself with:
/// their names, those of `scripts/installers.sh` and of
/// `scripts/release-files.sh`, with the system and the way of installing
/// each is for.
pub fn release_files(version: &str) -> [(String, &'static str, Kind); 14] {
    let program = |system| (format!("vyron-{version}-{system}"), system, Kind::Exe);
    [
        program("linux-x86_64"),
        program("linux-arm64"),
        program("macos-arm64"),
        program("macos-x86_64"),
        (
            format!("vyron-{version}-windows-x86_64.exe"),
            "windows-x86_64",
            Kind::Exe,
        ),
        (
            format!("VYRON-{version}-x86_64.AppImage"),
            "linux-x86_64",
            Kind::Appimage,
        ),
        (
            format!("VYRON-{version}-aarch64.AppImage"),
            "linux-arm64",
            Kind::Appimage,
        ),
        (
            format!("vyron_{version}_amd64.deb"),
            "linux-x86_64",
            Kind::Deb,
        ),
        (
            format!("vyron_{version}_arm64.deb"),
            "linux-arm64",
            Kind::Deb,
        ),
        (
            format!("vyron-{version}-1.x86_64.rpm"),
            "linux-x86_64",
            Kind::Rpm,
        ),
        (
            format!("vyron-{version}-1.aarch64.rpm"),
            "linux-arm64",
            Kind::Rpm,
        ),
        (
            format!("VYRON-{version}-arm64.dmg"),
            "macos-arm64",
            Kind::Dmg,
        ),
        (
            format!("VYRON-{version}-x86_64.dmg"),
            "macos-x86_64",
            Kind::Dmg,
        ),
        (
            format!("VYRON-{version}-x86_64.msi"),
            "windows-x86_64",
            Kind::Msi,
        ),
    ]
}

/// Which system and which kind a file of a release of `version` is for,
/// by its name; None for the files that update nothing (archives,
/// SHA256SUMS…). The names are those of [`release_files`].
pub fn classify(name: &str, version: &str) -> Option<(&'static str, Kind)> {
    release_files(version)
        .into_iter()
        .find(|(n, _, _)| n == name)
        .map(|(_, p, k)| (p, k))
}

/// Whether `folder` has every file of [`release_files`], none of them empty;
/// the error names those that are not there. What signs a release asks it
/// first: a manifest without the file of a system is still a good one, and
/// tells nobody what it lacks but the people who wait for that file.
pub fn complete(folder: &Path, version: &str) -> Result<(), String> {
    let missing: Vec<String> = release_files(version)
        .into_iter()
        .map(|(name, _, _)| name)
        .filter(|name| {
            !std::fs::metadata(folder.join(name)).is_ok_and(|m| m.is_file() && m.len() > 0)
        })
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{}: missing or empty: {}",
        folder.display(),
        missing.join(", ")
    ))
}

/// The manifest of the files of a release in `folder`, for `version`.
pub fn manifest_of(folder: &Path, version: &str) -> Result<Manifest, String> {
    let mut files: BTreeMap<String, BTreeMap<Kind, File>> = BTreeMap::new();
    let mut entries: Vec<_> = std::fs::read_dir(folder)
        .map_err(|e| format!("{}: {e}", folder.display()))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((platform, kind)) = classify(&name, version) else {
            continue;
        };
        let bytes = std::fs::read(entry.path()).map_err(|e| format!("{name}: {e}"))?;
        files.entry(platform.to_owned()).or_default().insert(
            kind,
            File {
                name,
                sha256: sha256(&bytes),
                size: bytes.len() as u64,
            },
        );
    }
    Ok(Manifest {
        format: FORMAT,
        version: version.to_owned(),
        files,
        expires: now() + VALID_FOR,
    })
}

/// The public key of `private` when it is one of `keys`, tried on a text:
/// what another key signs would be refused by every VYRON.
pub fn trusted_key(private: &str, keys: &[&str]) -> Result<String, String> {
    let public = public_key(private)?;
    if !keys.contains(&public.as_str()) {
        return Err(format!("the key {public} is not one that VYRON trusts"));
    }
    let signature = sign(b"VYRON", private)?;
    if !verify(b"VYRON", &signature, keys) {
        return Err("a signature made with the key does not check".to_owned());
    }
    Ok(public)
}

/// Writes [`MANIFEST`] and [`SIGNATURE`] in `folder` for the files of
/// `version` that are there, signed with `private`; an error when there is
/// none. It asks neither whether VYRON trusts the key nor whether the
/// release is whole: see [`trusted_key`] and [`complete`].
pub fn write_manifest(folder: &Path, version: &str, private: &str) -> Result<Manifest, String> {
    let manifest = manifest_of(folder, version)?;
    if manifest.files.is_empty() {
        return Err(format!(
            "no file of version {version} in {}",
            folder.display()
        ));
    }
    let mut json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    json.push('\n');
    let signature = sign(json.as_bytes(), private)?;
    for (name, text) in [(MANIFEST, json), (SIGNATURE, signature)] {
        std::fs::write(folder.join(name), text).map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(manifest)
}

/// The time, in seconds since 1970.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Downloads a file, at most `most` bytes: what VYRON reads the releases
/// and their files with.
pub fn http_get(url: &str, most: usize) -> Result<Vec<u8>, String> {
    // A large file over a slow line: the reading has its own limit.
    let agent = vyron_net::Client::new(vyron_net::Wait::Download).agent();
    let mut request = agent.get(url);
    if url.starts_with("https://api.github.com/") {
        request = request.header("Accept", "application/vnd.github+json");
    }
    let mut response = request.call().map_err(|e| format!("{url}: {e}"))?;
    let status = response.status().as_u16();
    if status >= 400 {
        return Err(format!("{url}: HTTP {status}"));
    }
    response
        .body_mut()
        .with_config()
        // One more byte than allowed: what is larger is then seen.
        .limit(most as u64 + 1)
        .read_to_vec()
        .map_err(|e| format!("{url}: {e}"))
}

#[cfg(test)]
mod tests;
