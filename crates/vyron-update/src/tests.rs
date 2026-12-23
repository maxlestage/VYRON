use super::*;
use std::cell::RefCell;
use std::collections::HashMap;

const RELEASES: &str = "https://api.test/releases";
const HERE: &str = "linux-x86_64";

/// A GitHub of files: addresses to bytes, and the addresses asked for.
struct Web {
    files: HashMap<String, Vec<u8>>,
    asked: RefCell<Vec<String>>,
}

impl Web {
    fn get(&self, url: &str, most: usize) -> Result<Vec<u8>, String> {
        self.asked.borrow_mut().push(url.to_owned());
        let bytes = self.files.get(url).ok_or(format!("{url}: HTTP 404"))?;
        Ok(bytes[..bytes.len().min(most + 1)].to_vec())
    }
}

/// A release of `version`, its files and its manifest signed by `key`.
struct Made {
    tag: String,
    prerelease: bool,
    files: Vec<(String, Vec<u8>)>,
    manifest: Option<Vec<u8>>,
    signature: Option<String>,
}

fn url(tag: &str, name: &str) -> String {
    format!("https://dl.test/{tag}/{name}")
}

fn release(version: &str, key: &str) -> Made {
    let program = format!("the program {version}").into_bytes();
    let image = format!("the AppImage {version}").into_bytes();
    let files = vec![
        (format!("vyron-{version}-{HERE}"), program),
        (format!("VYRON-{version}-x86_64.AppImage"), image),
        (
            format!("vyron-{version}-linux-x86_64.tar.gz"),
            b"archive".to_vec(),
        ),
    ];
    let mut manifest = Manifest {
        format: FORMAT,
        version: version.to_owned(),
        files: BTreeMap::new(),
        expires: now() + VALID_FOR,
    };
    for (name, bytes) in &files {
        if let Some((platform, kind)) = classify(name, version) {
            manifest
                .files
                .entry(platform.to_owned())
                .or_default()
                .insert(
                    kind,
                    File {
                        name: name.clone(),
                        sha256: sha256(bytes),
                        size: bytes.len() as u64,
                    },
                );
        }
    }
    let manifest = serde_json::to_vec_pretty(&manifest).unwrap();
    Made {
        tag: format!("v{version}"),
        prerelease: version.contains('-'),
        signature: Some(sign(&manifest, key).unwrap()),
        manifest: Some(manifest),
        files,
    }
}

fn web(releases: &[Made]) -> Web {
    let mut files = HashMap::new();
    let mut list = Vec::new();
    for r in releases {
        let mut assets = Vec::new();
        let mut add = |name: &str, bytes: Vec<u8>| {
            assets.push(serde_json::json!({
                "name": name,
                "browser_download_url": url(&r.tag, name),
                "size": bytes.len(),
            }));
            files.insert(url(&r.tag, name), bytes);
        };
        for (name, bytes) in &r.files {
            add(name, bytes.clone());
        }
        if let Some(m) = &r.manifest {
            add(MANIFEST, m.clone());
        }
        if let Some(s) = &r.signature {
            add(SIGNATURE, s.clone().into_bytes());
        }
        list.push(serde_json::json!({
            "tag_name": r.tag,
            "draft": false,
            "prerelease": r.prerelease,
            "html_url": format!("https://github.test/releases/{}", r.tag),
            "body": format!("What {} brings.", r.tag),
            "published_at": "2026-12-20T10:00:00Z",
            "assets": assets,
        }));
    }
    files.insert(RELEASES.to_owned(), serde_json::to_vec(&list).unwrap());
    Web {
        files,
        asked: RefCell::new(Vec::new()),
    }
}

fn find_in(
    web: &Web,
    current: &str,
    channel: Channel,
    key: &str,
) -> Result<Option<Update>, UpdateError> {
    find(
        current,
        channel,
        HERE,
        RELEASES,
        &|u, m| web.get(u, m),
        &[key],
    )
}

#[test]
fn a_signature_is_checked_with_the_public_key() {
    let (private, public) = new_key().unwrap();
    let (_, other) = new_key().unwrap();
    let signature = sign(b"the manifest", &private).unwrap();
    assert_eq!(public_key(&private).unwrap(), public);
    assert!(verify(b"the manifest", &signature, &[&public]));
    assert!(verify(b"the manifest", &signature, &[&other, &public]));
    assert!(!verify(b"the manifest", &signature, &[&other]));
    assert!(!verify(b"the manifesT", &signature, &[&public]));
    assert!(!verify(b"the manifest", "not base64 !", &[&public]));
    assert!(!verify(b"the manifest", &signature, &["not a key"]));
}

/// A rehearsal of a release signs with a key made for it: what it signs is
/// nothing to a VYRON given to people, and the program that signs a real
/// release does not take that key.
#[test]
fn a_trial_key_is_refused_by_a_vyron_for_people() {
    let (trial, public) = new_key().unwrap();
    let web = web(&[release("0.2.0", &trial)]);
    let get = |u: &str, m| web.get(u, m);
    let found = |keys: &[&str]| find("0.1.0", Channel::Stable, HERE, RELEASES, &get, keys);
    assert_eq!(
        found(TRUSTED_KEYS),
        Err(UpdateError::BadSignature("v0.2.0".into()))
    );
    assert!(found(&[&public]).unwrap().is_some());

    let refused = trusted_key(&trial, TRUSTED_KEYS).unwrap_err();
    assert!(refused.contains(&public), "{refused}");
    assert!(!refused.contains(&trial), "the private key is never shown");
    let mut keys = TRUSTED_KEYS.to_vec();
    keys.push(&public);
    assert_eq!(trusted_key(&trial, &keys), Ok(public.clone()));
    assert!(trusted_key("", &keys).is_err());
}

/// A signature made elsewhere: test 2 of RFC 8032, section 7.1. Whatever
/// library checks them, the signatures of the releases stay plain Ed25519.
#[test]
fn a_signature_made_elsewhere_is_checked() {
    let public = "PUAXw+hDiVqStwqnTRt+vJyYLM8uxJaMwM1V8Sr0Zgw=";
    let signature =
        "kqAJqfDUyrhyDoILX2QlQKKye1QWUD+Ps3YiI+vbadoIWsHkPhWZbkWPNhPQ8R2MOHsurrQwKu6wDSkWErsMAA==";
    assert!(verify(&[0x72], signature, &[public]));
    assert!(!verify(&[0x73], signature, &[public]));
    // The same with the order of the group added to its second half: a
    // second signature of the same bytes, which RFC 8032 refuses.
    let twin =
        "kqAJqfDUyrhyDoILX2QlQKKye1QWUD+Ps3YiI+vbadr1LbdBWXirxhssLrau6/ygOHsurrQwKu6wDSkWErsMEA==";
    assert!(!verify(&[0x72], twin, &[public]));
}

#[test]
fn the_newest_signed_release_of_the_channel_is_offered() {
    let (private, public) = new_key().unwrap();
    let web = web(&[
        release("0.3.0-beta.1", &private),
        release("0.2.1", &private),
        release("0.2.0", &private),
        release("0.1.0", &private),
    ]);
    let update = find_in(&web, "0.1.0", Channel::Stable, &public)
        .unwrap()
        .unwrap();
    assert_eq!(update.version.to_string(), "0.2.1");
    assert!(!update.preview);
    assert_eq!(update.notes, "What v0.2.1 brings.");
    assert_eq!(update.page, "https://github.test/releases/v0.2.1");
    // The files of this system, each with its address.
    let kinds: Vec<Kind> = update.files.keys().copied().collect();
    assert_eq!(kinds, [Kind::Exe, Kind::Appimage]);
    assert_eq!(
        update.files[&Kind::Exe].1,
        url("v0.2.1", "vyron-0.2.1-linux-x86_64")
    );
    // Previews when asked for.
    let preview = find_in(&web, "0.1.0", Channel::Preview, &public)
        .unwrap()
        .unwrap();
    assert_eq!(preview.version.to_string(), "0.3.0-beta.1");
    assert!(preview.preview);
    // Up to date: nothing, and no manifest downloaded.
    web.asked.borrow_mut().clear();
    assert_eq!(find_in(&web, "0.2.1", Channel::Stable, &public), Ok(None));
    assert_eq!(*web.asked.borrow(), [RELEASES]);
    // A preview of a version already out is older than it.
    assert_eq!(find_in(&web, "0.3.0", Channel::Preview, &public), Ok(None));
}

/// The first version may be a preview, given to people who never chose the
/// previews: on Stable, they still hear of what repairs it.
#[test]
fn a_preview_leads_to_the_next_ones_of_its_number_then_to_its_stable_one() {
    let (private, public) = new_key().unwrap();
    let offered = |out: &[&str], current: &str| {
        let made: Vec<Made> = out.iter().map(|v| release(v, &private)).collect();
        find_in(&web(&made), current, Channel::Stable, &public)
            .unwrap()
            .map(|u| u.version.to_string())
    };
    let next = ["0.3.0-beta.1", "0.2.0-beta.2", "0.2.0-beta.1"];
    assert_eq!(
        offered(&next, "0.2.0-beta.1").as_deref(),
        Some("0.2.0-beta.2")
    );
    // Its stable version, once it is out, then the stable ones alone.
    let stable = [
        "0.3.0-beta.1",
        "0.2.1-beta.1",
        "0.2.0",
        "0.2.0-beta.2",
        "0.2.0-beta.1",
    ];
    assert_eq!(offered(&stable, "0.2.0-beta.1").as_deref(), Some("0.2.0"));
    assert_eq!(offered(&stable, "0.2.0"), None);
    // The next number is another road, and a stable VYRON hears of none.
    assert_eq!(offered(&["0.3.0-beta.1"], "0.2.0-beta.1"), None);
    assert_eq!(offered(&["0.2.1-beta.1"], "0.2.0-beta.1"), None);
    assert_eq!(offered(&next, "0.1.0"), None);
    // Never the one it has, nor an older one.
    assert_eq!(offered(&next[2..], "0.2.0-beta.1"), None);
    assert_eq!(offered(&next[2..], "0.2.0-beta.2"), None);

    // What GitHub says of a release and its number: a preview by either.
    let marked = |version: &str, prerelease: bool, current: &str| {
        let mut made = release(version, &private);
        made.prerelease = prerelease;
        find_in(&web(&[made]), current, Channel::Stable, &public)
            .unwrap()
            .is_some()
    };
    assert!(!marked("0.2.0", true, "0.1.0"));
    assert!(!marked("0.2.0-beta.2", false, "0.1.0"));
    assert!(marked("0.2.0-beta.2", false, "0.2.0-beta.1"));
}

#[test]
fn a_manifest_signed_by_another_key_is_refused() {
    let (private, _) = new_key().unwrap();
    let (_, trusted) = new_key().unwrap();
    let web = web(&[release("0.2.0", &private)]);
    assert_eq!(
        find_in(&web, "0.1.0", Channel::Stable, &trusted),
        Err(UpdateError::BadSignature("v0.2.0".into()))
    );
}

#[test]
fn a_manifest_changed_after_it_was_signed_is_refused() {
    let (private, public) = new_key().unwrap();
    let mut made = release("0.2.0", &private);
    // A file of the manifest pointed elsewhere, the signature kept.
    let changed = String::from_utf8(made.manifest.take().unwrap())
        .unwrap()
        .replace(&sha256(b"the program 0.2.0"), &sha256(b"something else"));
    made.manifest = Some(changed.into_bytes());
    let web = web(&[made]);
    assert_eq!(
        find_in(&web, "0.1.0", Channel::Stable, &public),
        Err(UpdateError::BadSignature("v0.2.0".into()))
    );
}

#[test]
fn an_old_signed_manifest_on_a_newer_release_is_refused() {
    let (private, public) = new_key().unwrap();
    // The signed manifest of 0.1.5 put on a release named 0.9.0: what
    // someone who can publish releases but has not the key could do to
    // send an old version with a known flaw.
    let old = release("0.1.5", &private);
    let mut made = release("0.9.0", &private);
    made.manifest = old.manifest;
    made.signature = old.signature;
    let web = web(&[made]);
    assert_eq!(
        find_in(&web, "0.1.0", Channel::Stable, &public),
        Err(UpdateError::WrongVersion("v0.9.0".into()))
    );
}

#[test]
fn an_expired_manifest_is_not_believed() {
    let (private, public) = new_key().unwrap();
    // An old manifest, rightly signed, served for ever to freeze VYRON on
    // a version with a known flaw: its date says it is no longer true.
    let mut made = release("0.2.0", &private);
    let mut manifest: Manifest = serde_json::from_slice(made.manifest.as_ref().unwrap()).unwrap();
    manifest.expires = now() - 1;
    let manifest = serde_json::to_vec_pretty(&manifest).unwrap();
    made.signature = Some(sign(&manifest, &private).unwrap());
    made.manifest = Some(manifest);
    let web = web(&[made]);
    assert_eq!(
        find_in(&web, "0.1.0", Channel::Stable, &public),
        Err(UpdateError::Expired("v0.2.0".into()))
    );
    // A manifest without a date is not believed either.
    let mut made = release("0.2.0", &private);
    let manifest = String::from_utf8(made.manifest.take().unwrap()).unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    value.as_object_mut().unwrap().remove("expires");
    let manifest = serde_json::to_vec_pretty(&value).unwrap();
    made.signature = Some(sign(&manifest, &private).unwrap());
    made.manifest = Some(manifest);
    let web = self::web(&[made]);
    assert_eq!(
        find_in(&web, "0.1.0", Channel::Stable, &public),
        Err(UpdateError::Expired("v0.2.0".into()))
    );
}

#[test]
fn a_release_without_a_manifest_is_passed_over() {
    let (private, public) = new_key().unwrap();
    let mut unsigned = release("0.3.0", &private);
    unsigned.manifest = None;
    unsigned.signature = None;
    let mut signature_alone = release("0.2.5", &private);
    signature_alone.manifest = None;
    let web = web(&[unsigned, signature_alone, release("0.2.0", &private)]);
    let update = find_in(&web, "0.1.0", Channel::Stable, &public)
        .unwrap()
        .unwrap();
    assert_eq!(update.version.to_string(), "0.2.0");
}

#[test]
fn a_manifest_of_another_format_is_said_so() {
    let (private, public) = new_key().unwrap();
    let mut made = release("0.2.0", &private);
    let manifest = String::from_utf8(made.manifest.take().unwrap())
        .unwrap()
        .replace(&format!("\"format\": {FORMAT}"), "\"format\": 9");
    made.signature = Some(sign(manifest.as_bytes(), &private).unwrap());
    made.manifest = Some(manifest.into_bytes());
    let web = web(&[made]);
    assert_eq!(
        find_in(&web, "0.1.0", Channel::Stable, &public),
        Err(UpdateError::Format(9))
    );
}

#[test]
fn what_is_downloaded_is_kept_only_if_it_is_the_file_of_the_manifest() {
    let (private, public) = new_key().unwrap();
    let mut web = web(&[release("0.2.0", &private)]);
    let update = find_in(&web, "0.1.0", Channel::Stable, &public)
        .unwrap()
        .unwrap();
    assert_eq!(
        download(&update, Kind::Exe, &|u, m| web.get(u, m)).unwrap(),
        b"the program 0.2.0"
    );
    assert_eq!(
        download(&update, Kind::Deb, &|u, m| web.get(u, m)),
        Err(UpdateError::NoFile)
    );
    // The file changed on the server: same size, other bytes.
    let program = url("v0.2.0", "vyron-0.2.0-linux-x86_64");
    web.files
        .insert(program.clone(), b"the PROGRAM 0.2.0".to_vec());
    assert_eq!(
        download(&update, Kind::Exe, &|u, m| web.get(u, m)),
        Err(UpdateError::Tampered("vyron-0.2.0-linux-x86_64".into()))
    );
    // Larger than the manifest says: not read further.
    web.files
        .insert(program, b"the program 0.2.0 and more".to_vec());
    assert_eq!(
        download(&update, Kind::Exe, &|u, m| web.get(u, m)),
        Err(UpdateError::TooBig("vyron-0.2.0-linux-x86_64".into()))
    );
}

#[test]
fn the_way_vyron_was_installed_says_how_it_is_updated() {
    let none: Option<PathBuf> = None;
    let programs = [PathBuf::from(r"C:\Program Files")];
    let of = |exe: &str, os: &str, image: Option<PathBuf>, debian: bool| {
        Install::of(Path::new(exe), os, image, &programs, debian)
    };
    assert_eq!(
        of(
            "/home/nora/vyron-linux-x86_64/vyron",
            "linux",
            none.clone(),
            true
        ),
        Install::Program(PathBuf::from("/home/nora/vyron-linux-x86_64/vyron"))
    );
    assert_eq!(
        of(
            "/tmp/.mount_VYRON/usr/bin/vyron",
            "linux",
            Some(PathBuf::from("/home/nora/VYRON.AppImage")),
            true
        ),
        Install::AppImage(PathBuf::from("/home/nora/VYRON.AppImage"))
    );
    assert_eq!(
        of("/usr/bin/vyron", "linux", none.clone(), true).kind(),
        Kind::Deb
    );
    assert_eq!(
        of("/usr/bin/vyron", "linux", none.clone(), false).kind(),
        Kind::Rpm
    );
    assert_eq!(
        of(
            "/Applications/VYRON.app/Contents/MacOS/vyron",
            "macos",
            none.clone(),
            false
        )
        .kind(),
        Kind::Dmg
    );
    assert_eq!(
        of(
            "/Users/nora/vyron-macos-arm64/vyron",
            "macos",
            none.clone(),
            false
        )
        .kind(),
        Kind::Exe
    );
    assert_eq!(
        of(
            r"C:\Program Files\VYRON\vyron.exe",
            "windows",
            none.clone(),
            false
        )
        .kind(),
        Kind::Msi
    );
    assert_eq!(
        of(
            r"c:/program files/VYRON/vyron.exe",
            "windows",
            none.clone(),
            false
        )
        .kind(),
        Kind::Msi
    );
    assert_eq!(
        of(
            r"C:\Program Files Extra\vyron.exe",
            "windows",
            none.clone(),
            false
        )
        .kind(),
        Kind::Exe
    );
    assert_eq!(
        of(r"C:\Users\nora\vyron\vyron.exe", "windows", none, false).kind(),
        Kind::Exe
    );
}

#[test]
fn a_program_is_replaced_and_an_installer_is_saved() {
    let dir = std::env::temp_dir().join(format!("vyron-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let program = dir.join("vyron");
    std::fs::write(&program, "old").unwrap();
    let file = |name: &str| File {
        name: name.into(),
        sha256: String::new(),
        size: 3,
    };
    let applied = apply(
        &Install::Program(program.clone()),
        &file("vyron-0.2.0-linux-x86_64"),
        b"new",
        &dir.join("downloads"),
    )
    .unwrap();
    assert_eq!(applied, Applied::Restart(program.clone()));
    assert_eq!(std::fs::read(&program).unwrap(), b"new");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&program).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
    }
    // On Windows, the old one waits there until the new one starts.
    if cfg!(windows) {
        assert_eq!(std::fs::read(old_program(&program)).unwrap(), b"old");
        settle_old(&program);
    }
    // Nothing left beside it.
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["vyron"]);

    let applied = apply(
        &Install::Installer(Kind::Deb),
        &file("vyron_0.2.0_amd64.deb"),
        b"deb",
        &dir.join("downloads"),
    )
    .unwrap();
    let saved = dir.join("downloads").join("vyron_0.2.0_amd64.deb");
    assert_eq!(applied, Applied::Installer(saved.clone()));
    assert_eq!(std::fs::read(&saved).unwrap(), b"deb");
    // A file or a link of that name, put there beforehand, is never
    // written through: it is replaced, and what it pointed to kept.
    #[cfg(unix)]
    {
        let elsewhere = dir.join("elsewhere");
        std::fs::write(&elsewhere, "kept").unwrap();
        let _ = std::fs::remove_file(&saved);
        std::os::unix::fs::symlink(&elsewhere, &saved).unwrap();
        apply(
            &Install::Installer(Kind::Deb),
            &file("vyron_0.2.0_amd64.deb"),
            b"deb",
            &dir.join("downloads"),
        )
        .unwrap();
        assert_eq!(std::fs::read(&elsewhere).unwrap(), b"kept");
        assert!(!std::fs::symlink_metadata(&saved).unwrap().is_symlink());
        assert_eq!(std::fs::read(&saved).unwrap(), b"deb");
    }
    // Two names of temporary files are never the same.
    let a = write_fresh(&dir, "x", b"1").unwrap();
    let b = write_fresh(&dir, "x", b"2").unwrap();
    assert_ne!(a, b);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&a).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "only its owner may touch it");
    }
    // A name that would leave the folder is refused.
    assert!(
        apply(
            &Install::Installer(Kind::Deb),
            &file("../vyron.deb"),
            b"deb",
            &dir.join("downloads"),
        )
        .is_err()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A folder of its own for a test, empty.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-update-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The files of a folder and what they hold, by name.
fn files_of(dir: &Path) -> Vec<(String, String)> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let path = e.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read_to_string(path).unwrap())
        })
        .collect();
    files.sort();
    files
}

fn held(files: &[(&str, &str)]) -> Vec<(String, String)> {
    let owned = |(name, text): &(&str, &str)| ((*name).to_owned(), (*text).to_owned());
    files.iter().map(owned).collect()
}

/// The exchange as Windows needs it, on any system, where each renaming
/// whose number (from 0) is in `broken` fails, as when an antivirus holds
/// the file.
fn exchange_with(dir: &Path, broken: &[usize]) -> Result<(), UpdateError> {
    let target = dir.join("vyron.exe");
    std::fs::write(&target, "before").unwrap();
    let fresh = write_fresh(dir, "vyron.exe", b"after").unwrap();
    let step = std::cell::Cell::new(0);
    exchange(&fresh, &target, Some(&old_program(&target)), &|from, to| {
        let n = step.replace(step.get() + 1);
        if broken.contains(&n) {
            return Err(std::io::Error::other(format!("step {n} is refused")));
        }
        std::fs::rename(from, to)
    })
}

#[test]
fn a_program_that_runs_is_exchanged_and_the_old_one_waits() {
    let dir = folder("exchange");
    // Even with the old program of an update before still there.
    std::fs::write(dir.join("vyron.old.exe"), "older").unwrap();
    exchange_with(&dir, &[]).unwrap();
    let wanted = held(&[("vyron.exe", "after"), ("vyron.old.exe", "before")]);
    assert_eq!(files_of(&dir), wanted);
    // The new one starts: the old one goes.
    settle_old(&dir.join("vyron.exe"));
    assert_eq!(files_of(&dir), held(&[("vyron.exe", "after")]));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_update_that_fails_leaves_the_program_at_its_place() {
    let dir = folder("back");
    for step in [0, 1] {
        assert_eq!(
            exchange_with(&dir, &[step]),
            Err(UpdateError::Install(format!("step {step} is refused")))
        );
        // The program is there, and nothing else is left.
        assert_eq!(files_of(&dir), held(&[("vyron.exe", "before")]));
    }
    // Where the program can be replaced at once, too.
    let target = dir.join("vyron.exe");
    let fresh = write_fresh(&dir, "vyron.exe", b"after").unwrap();
    let refused = |_: &Path, _: &Path| Err(std::io::Error::other("refused"));
    assert!(exchange(&fresh, &target, None, &refused).is_err());
    assert_eq!(files_of(&dir), held(&[("vyron.exe", "before")]));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_program_that_cannot_come_back_is_said_where_and_repairs_itself() {
    let dir = folder("moved");
    let old = dir.join("vyron.old.exe");
    let error = exchange_with(&dir, &[1, 2]).unwrap_err();
    assert_eq!(
        error,
        UpdateError::Moved {
            why: "step 1 is refused".into(),
            program: old.clone(),
        }
    );
    assert!(error.to_string().contains(&old.display().to_string()));
    assert_eq!(files_of(&dir), held(&[("vyron.old.exe", "before")]));
    // An update that starts from there never removes the only program, and
    // while it fails, still says where that one is.
    let target = dir.join("vyron.exe");
    let fresh = write_fresh(&dir, "vyron.exe", b"after").unwrap();
    let refused = |_: &Path, _: &Path| Err(std::io::Error::other("still held"));
    assert_eq!(
        exchange(&fresh, &target, Some(&old), &refused),
        Err(UpdateError::Moved {
            why: "still held".into(),
            program: old.clone(),
        })
    );
    assert_eq!(files_of(&dir), held(&[("vyron.old.exe", "before")]));
    // Opened from there, it takes its name back, and is updated at it.
    settle_old(&old);
    assert_eq!(files_of(&dir), held(&[("vyron.exe", "before")]));
    assert_eq!(place_now(old), target);
    assert_eq!(place_now(target.clone()), target);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_second_try_repairs_a_program_that_could_not_come_back() {
    let dir = folder("again");
    let old = dir.join("vyron.old.exe");
    assert!(exchange_with(&dir, &[1, 2]).is_err());
    assert_eq!(files_of(&dir), held(&[("vyron.old.exe", "before")]));
    // Nothing is held any more: the same session tries again.
    let target = dir.join("vyron.exe");
    let fresh = write_fresh(&dir, "vyron.exe", b"after").unwrap();
    let rename = |from: &Path, to: &Path| std::fs::rename(from, to);
    exchange(&fresh, &target, Some(&old), &rename).unwrap();
    let wanted = held(&[("vyron.exe", "after"), ("vyron.old.exe", "before")]);
    assert_eq!(files_of(&dir), wanted);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_old_program_opened_beside_the_new_one_changes_nothing() {
    let dir = folder("both");
    std::fs::write(dir.join("vyron.exe"), "after").unwrap();
    std::fs::write(dir.join("vyron.old.exe"), "before").unwrap();
    let old = dir.join("vyron.old.exe");
    settle_old(&old);
    assert_eq!(files_of(&dir).len(), 2);
    assert_eq!(place_now(old.clone()), old);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_update_never_finished_is_removed_later() {
    let dir = folder("unfinished");
    let program = dir.join("vyron");
    std::fs::write(&program, "before").unwrap();
    write_fresh(&dir, "vyron", b"aft").unwrap();
    // Not ours, whatever they look like.
    std::fs::write(dir.join(".vyron.notes.new"), "kept").unwrap();
    std::fs::write(dir.join(".other.0123456789abcdef01234567.new"), "kept").unwrap();
    // Just written: another VYRON may still be at it.
    remove_unfinished(&program, LEFT_FOR);
    assert_eq!(files_of(&dir).len(), 4);
    remove_unfinished(&program, Duration::ZERO);
    let wanted = [
        (".other.0123456789abcdef01234567.new", "kept"),
        (".vyron.notes.new", "kept"),
        ("vyron", "before"),
    ];
    assert_eq!(files_of(&dir), held(&wanted));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_files_of_a_release_are_named_as_the_ci_makes_them() {
    let v = "0.3.0-beta.1";
    let cases = [
        (
            "vyron-0.3.0-beta.1-linux-x86_64",
            Some(("linux-x86_64", Kind::Exe)),
        ),
        (
            "vyron-0.3.0-beta.1-linux-arm64",
            Some(("linux-arm64", Kind::Exe)),
        ),
        (
            "vyron-0.3.0-beta.1-macos-arm64",
            Some(("macos-arm64", Kind::Exe)),
        ),
        (
            "vyron-0.3.0-beta.1-macos-x86_64",
            Some(("macos-x86_64", Kind::Exe)),
        ),
        (
            "vyron-0.3.0-beta.1-windows-x86_64.exe",
            Some(("windows-x86_64", Kind::Exe)),
        ),
        (
            "VYRON-0.3.0-beta.1-x86_64.AppImage",
            Some(("linux-x86_64", Kind::Appimage)),
        ),
        (
            "VYRON-0.3.0-beta.1-aarch64.AppImage",
            Some(("linux-arm64", Kind::Appimage)),
        ),
        (
            "vyron_0.3.0-beta.1_amd64.deb",
            Some(("linux-x86_64", Kind::Deb)),
        ),
        (
            "vyron_0.3.0-beta.1_arm64.deb",
            Some(("linux-arm64", Kind::Deb)),
        ),
        (
            "vyron-0.3.0-beta.1-1.x86_64.rpm",
            Some(("linux-x86_64", Kind::Rpm)),
        ),
        (
            "vyron-0.3.0-beta.1-1.aarch64.rpm",
            Some(("linux-arm64", Kind::Rpm)),
        ),
        (
            "VYRON-0.3.0-beta.1-arm64.dmg",
            Some(("macos-arm64", Kind::Dmg)),
        ),
        (
            "VYRON-0.3.0-beta.1-x86_64.dmg",
            Some(("macos-x86_64", Kind::Dmg)),
        ),
        (
            "VYRON-0.3.0-beta.1-x86_64.msi",
            Some(("windows-x86_64", Kind::Msi)),
        ),
        ("vyron-0.3.0-beta.1-linux-x86_64.tar.gz", None),
        ("vyron-0.3.0-beta.1-windows-x86_64.zip", None),
        ("SHA256SUMS", None),
        (MANIFEST, None),
        ("vyron-0.2.0-linux-x86_64", None),
    ];
    for (name, expected) in cases {
        assert_eq!(classify(name, v), expected, "{name}");
    }
}

#[test]
fn the_manifest_of_a_folder_lists_its_files_with_their_fingerprints() {
    let dir = std::env::temp_dir().join(format!("vyron-manifest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("vyron-0.2.0-linux-x86_64"), "program").unwrap();
    std::fs::write(dir.join("VYRON-0.2.0-x86_64.msi"), "msi").unwrap();
    std::fs::write(dir.join("SHA256SUMS"), "sums").unwrap();
    let manifest = manifest_of(&dir, "0.2.0").unwrap();
    assert_eq!(manifest.version, "0.2.0");
    // Believed a year from now, no more.
    let left = manifest.expires - now();
    assert!(left > VALID_FOR - 60 && left <= VALID_FOR, "{left}");
    assert_eq!(manifest.files.len(), 2);
    assert_eq!(
        manifest.files["linux-x86_64"][&Kind::Exe],
        File {
            name: "vyron-0.2.0-linux-x86_64".into(),
            sha256: sha256(b"program"),
            size: 7,
        }
    );
    assert_eq!(manifest.files["windows-x86_64"][&Kind::Msi].size, 3);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn vyron_trusts_one_key_at_least_and_each_is_a_key() {
    // That of the CI, and one of rescue kept off line.
    assert_eq!(TRUSTED_KEYS.len(), 2);
    assert_ne!(TRUSTED_KEYS[0], TRUSTED_KEYS[1]);
    for key in TRUSTED_KEYS {
        let bytes = BASE64.decode(key).expect("base64");
        assert_eq!(bytes.len(), 32, "{key}");
    }
}

#[test]
fn this_system_has_a_name_in_the_manifests() {
    // The five systems the CI builds for: the others have none.
    if cfg!(any(
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        all(
            target_os = "macos",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        all(target_os = "windows", target_arch = "x86_64"),
    )) {
        assert!(platform().is_some());
    }
}
