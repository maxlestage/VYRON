//! The names of the packages (`scripts/package-version.sh`), what the
//! updater makes of them, the files of a release
//! (`scripts/release-files.sh`), put together as the CI does it, and the
//! copy its rehearsal works in (`scripts/rehearsal.sh`).

#[cfg(unix)]
use vyron_update::Kind;
use vyron_update::classify;

/// A trial package has the version of a release and the commit it is built
/// from: it is never taken for the file of that release.
#[test]
fn a_trial_package_is_not_a_file_of_the_release() {
    for name in [
        "vyron-0.2.0-abc1234-linux-x86_64",
        "vyron-0.2.0-abc1234-windows-x86_64.exe",
        "vyron_0.2.0-abc1234_amd64.deb",
        "vyron-0.2.0-abc1234-1.x86_64.rpm",
        "VYRON-0.2.0-abc1234-x86_64.AppImage",
        "VYRON-0.2.0-abc1234-arm64.dmg",
        "VYRON-0.2.0-abc1234-x86_64.msi",
    ] {
        assert_eq!(classify(name, "0.2.0"), None, "{name}");
    }
}

/// What the names of the packages say (`scripts/package-version.sh`): the
/// version alone for a release, which this updater reads.
#[cfg(unix)]
#[test]
fn a_release_keeps_its_name_and_a_trial_package_has_its_commit() {
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/package-version.sh");
    let named = |reference: &str, commit: &str| {
        let out = std::process::Command::new("bash")
            .arg(&script)
            .env("GITHUB_REF", reference)
            .env("VYRON_COMMIT", commit)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let version = env!("CARGO_PKG_VERSION");
    let commit = "0123456789abcdef0123456789abcdef01234567";
    let tag = format!("refs/tags/v{version}");
    assert_eq!(named(&tag, commit), version);
    assert_eq!(
        classify(
            &format!("vyron-{}-linux-x86_64", named(&tag, commit)),
            version
        ),
        Some(("linux-x86_64", Kind::Exe))
    );
    let trial = named("refs/heads/master", commit);
    assert_eq!(trial, format!("{version}-0123456"));
    assert_ne!(trial, named("refs/heads/master", &commit.replace('0', "f")));
    // Without the variable, the commit of these sources, or that it is not
    // known: never the name of a release.
    let here = named("", "");
    assert!(here.starts_with(&format!("{version}-")), "{here}");
}

/// Each package replaces the one before it: a trial one that of an older
/// commit, the release its trial ones, and the trial ones made after the
/// release that release. Compared by Debian itself, where it is here.
#[cfg(unix)]
#[test]
fn a_package_comes_after_those_it_replaces() {
    use std::process::Command;
    let dir = std::env::temp_dir().join(format!("vyron-package-versions-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/package-version.sh"
    );
    std::fs::copy(script, dir.join("scripts/package-version.sh")).unwrap();
    let workspace = "[workspace.package]\nversion = \"0.1.0\"\n";
    std::fs::write(dir.join("Cargo.toml"), workspace).unwrap();
    let git = |args: &[&str], date: &str| {
        let out = Command::new("git")
            .args(["-c", "user.name=Nora Petit", "-c"])
            .arg("user.email=nora@example.com")
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    };
    let version = |reference: &str| {
        let out = Command::new("bash")
            .args(["scripts/package-version.sh", "system"])
            .env("GITHUB_REF", reference)
            .env_remove("VYRON_COMMIT")
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let commit = |date: &str| {
        git(&["commit", "-q", "--allow-empty", "-m", "Work"], date);
        version("refs/heads/master")
    };
    git(&["init", "-q"], "");
    let first = commit("2026-12-01T10:00:00+0100");
    assert!(first.starts_with("0.1.0~git20261201090000."), "{first}");
    let second = commit("2026-12-20T10:00:00Z");
    let release = version("refs/tags/v0.1.0");
    assert_eq!(release, "0.1.0");
    // As scripts/release.sh writes it.
    let notes = "## VYRON 0.1.0 - 2026-12-21\n\n- Work\n";
    std::fs::write(dir.join("CHANGELOG.md"), notes).unwrap();
    let after = commit("2026-12-22T10:00:00Z");
    let _ = std::fs::remove_dir_all(&dir);

    // `~` comes before the end of the version, `+` after it.
    let order = [first, second, release, after];
    assert!(order[1].starts_with("0.1.0~git20261220100000."));
    assert!(order[3].starts_with("0.1.0+git20261222100000."));
    if Command::new("dpkg").arg("--version").output().is_err() {
        return;
    }
    for pair in order.windows(2) {
        let older = Command::new("dpkg")
            .args(["--compare-versions", &pair[0], "lt", &pair[1]])
            .status()
            .unwrap();
        assert!(older.success(), "{pair:?}");
    }
}

/// A folder of its own in the temporary one, gone at the end, whatever
/// happens.
#[cfg(unix)]
struct Folder(std::path::PathBuf);

#[cfg(unix)]
impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("vyron-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
}

#[cfg(unix)]
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A script of the repository, run by bash.
#[cfg(unix)]
fn script(name: &str, args: &[&std::path::Path]) -> std::process::Output {
    let scripts = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    std::process::Command::new("bash")
        .arg(scripts.join(name))
        .args(args)
        .output()
        .unwrap()
}

/// The names of the files of a folder, in order.
#[cfg(unix)]
fn names(folder: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// What a program of a rehearsal says of itself, and `for-people.sh` looks
/// for.
#[cfg(unix)]
const REHEARSAL: &[u8] = b"\x7fELF\0\xff This VYRON was built for a rehearsal of a release\0";

/// Only a program that was read, and does not say it was made for a
/// rehearsal, is for people: one that is missing is not.
#[cfg(unix)]
#[test]
fn a_program_of_a_rehearsal_is_not_for_people() {
    let folder = Folder::new("for-people");
    let [good, rehearsal, empty, missing] =
        ["good", "a rehearsal", "empty", "missing"].map(|name| folder.0.join(name));
    std::fs::write(&good, b"\x7fELF\0\xff\xfe VYRON\0\n").unwrap();
    std::fs::write(&rehearsal, REHEARSAL).unwrap();
    std::fs::write(&empty, b"").unwrap();
    let said = |programs: &[&std::path::Path]| script("for-people.sh", programs).status.code();
    assert_eq!(said(&[&good]), Some(0));
    assert_eq!(said(&[&good, &rehearsal]), Some(1));
    for none in [&empty, &missing, &folder.0] {
        assert_eq!(said(&[&good, none]), Some(2), "{}", none.display());
    }
    assert_eq!(said(&[]), Some(2));
}

/// The artifacts of a run for a tag, as the CI downloads them: a folder for
/// each system, and one for each installer.
#[cfg(unix)]
fn artifacts(folder: &std::path::Path, version: &str) {
    let put = |path: String, bytes: &[u8]| {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    };
    for system in ["linux-x86_64", "linux-arm64", "macos-arm64", "macos-x86_64"] {
        let program = format!("the program of {system}");
        put(
            format!("vyron-{version}-{system}/vyron"),
            program.as_bytes(),
        );
        put(format!("vyron-{version}-{system}/README.md"), b"VYRON");
    }
    put(
        format!("vyron-{version}-windows-x86_64/vyron.exe"),
        b"the program of windows",
    );
    for name in [
        format!("vyron_{version}_amd64.deb"),
        format!("vyron_{version}_arm64.deb"),
        format!("vyron-{version}-1.x86_64.rpm"),
        format!("vyron-{version}-1.aarch64.rpm"),
        format!("VYRON-{version}-x86_64.AppImage"),
        format!("VYRON-{version}-aarch64.AppImage"),
        format!("VYRON-{version}-arm64.dmg"),
        format!("VYRON-{version}-x86_64.dmg"),
        format!("VYRON-{version}-x86_64.msi"),
    ] {
        put(format!("{name}/{name}"), name.as_bytes());
    }
    for (what, system) in [
        ("server", "linux-x86_64"),
        ("server", "linux-arm64"),
        ("worker", "linux-x86_64"),
        ("worker", "linux-arm64"),
        ("worker", "macos-arm64"),
        ("worker", "windows-x86_64"),
    ] {
        let exe = if system.starts_with("windows") {
            ".exe"
        } else {
            ""
        };
        let program = format!("the {what} of {system}");
        put(
            format!("team-{what}-{version}-{system}/vyron-{what}{exe}"),
            program.as_bytes(),
        );
        put(format!("team-{what}-{version}-{system}/server.md"), b"How");
    }
    // What the CI keeps beside them goes in no release.
    put("mesures/mesures.json".into(), b"{}");
}

/// The step of the CI that only a tag runs, on a folder like the one it
/// downloads, then the manifest: a release is not its first time.
#[cfg(unix)]
#[test]
fn the_files_of_a_release_are_put_together() {
    use std::os::unix::fs::PermissionsExt;
    let zip = std::process::Command::new("zip").arg("-v").output();
    if zip.is_err() && std::env::var_os("CI").is_none() {
        return;
    }
    let folder = Folder::new("release files");
    let version = "0.2.0-beta.1";
    let of = std::path::Path::new(version);
    let from = |name: &str| {
        let from = folder.0.join(name);
        artifacts(&from, version);
        (from, folder.0.join(format!("{name} out")))
    };

    let (all, out) = from("all");
    let done = script("release-files.sh", &[&all, of, &out]);
    assert!(done.status.success(), "{done:?}");
    let files = names(&out);
    assert_eq!(files.len(), 25, "{files:?}");
    let read = |name: &str| std::fs::read(out.join(name)).unwrap();
    let program = "vyron-0.2.0-beta.1-linux-arm64";
    assert_eq!(read(program), b"the program of linux-arm64");
    for name in [program, "VYRON-0.2.0-beta.1-x86_64.AppImage"] {
        let mode = std::fs::metadata(out.join(name)).unwrap().permissions();
        assert_ne!(mode.mode() & 0o100, 0, "{name} can be started");
    }
    let archive = std::process::Command::new("tar")
        .arg("-tzf")
        .arg(out.join("vyron-0.2.0-beta.1-macos-arm64.tar.gz"))
        .output()
        .unwrap();
    let inside = String::from_utf8(archive.stdout).unwrap();
    assert!(
        inside.lines().any(|l| l == "vyron-macos-arm64/vyron"),
        "{inside}"
    );
    // The server and the workers of a team, that start as they are.
    let archive = std::process::Command::new("tar")
        .arg("-tvzf")
        .arg(out.join("vyron-server-0.2.0-beta.1-linux-x86_64.tar.gz"))
        .output()
        .unwrap();
    let inside = String::from_utf8(archive.stdout).unwrap();
    let program = |l: &str| l.starts_with("-rwx") && l.ends_with("/vyron-server");
    assert!(inside.lines().any(program), "{inside}");
    assert!(files.contains(&"vyron-worker-0.2.0-beta.1-windows-x86_64.zip".to_owned()));

    // Signed: two more, and every way of installing has its file.
    let (private, public) = vyron_update::new_key().unwrap();
    let manifest = vyron_update::write_manifest(&out, version, &private).unwrap();
    assert_eq!(names(&out).len(), 27);
    let json = read(vyron_update::MANIFEST);
    let signature = String::from_utf8(read(vyron_update::SIGNATURE)).unwrap();
    assert!(vyron_update::verify(&json, &signature, &[&public]));
    assert_eq!(
        serde_json::from_slice::<vyron_update::Manifest>(&json).unwrap(),
        manifest
    );
    let kinds = |system: &str| -> Vec<Kind> { manifest.files[system].keys().copied().collect() };
    assert_eq!(manifest.files.len(), 5);
    let linux = [Kind::Exe, Kind::Appimage, Kind::Deb, Kind::Rpm];
    for (system, wanted) in [
        ("linux-x86_64", &linux[..]),
        ("linux-arm64", &linux[..]),
        ("macos-arm64", &[Kind::Exe, Kind::Dmg]),
        ("macos-x86_64", &[Kind::Exe, Kind::Dmg]),
        ("windows-x86_64", &[Kind::Exe, Kind::Msi]),
    ] {
        assert_eq!(kinds(system), wanted, "{system}");
    }
    // Nothing of another version: no manifest that says nothing.
    assert!(vyron_update::write_manifest(&out, "0.2.0", &private).is_err());
    // The program that signs wants them all: each of them is missed.
    assert_eq!(vyron_update::complete(&out, version), Ok(()));
    for (name, _, _) in vyron_update::release_files(version) {
        let whole = read(&name);
        std::fs::write(out.join(&name), b"").unwrap();
        let empty = vyron_update::complete(&out, version).unwrap_err();
        std::fs::remove_file(out.join(&name)).unwrap();
        let missing = vyron_update::complete(&out, version).unwrap_err();
        for why in [empty, missing] {
            assert!(why.ends_with(&format!(": {name}")), "{why}");
        }
        std::fs::write(out.join(&name), whole).unwrap();
    }

    // Never over what is there: the artifacts have not moved either.
    let (again, _) = from("again");
    let refused = script("release-files.sh", &[&again, of, &out]);
    assert!(!refused.status.success());
    assert!(again.join("vyron-0.2.0-beta.1-linux-x86_64").is_dir());

    // An installer that is missing.
    let (short, out) = from("short");
    std::fs::remove_dir_all(short.join("VYRON-0.2.0-beta.1-x86_64.msi")).unwrap();
    let refused = script("release-files.sh", &[&short, of, &out]);
    assert!(!refused.status.success());
    let why = String::from_utf8(refused.stderr).unwrap();
    assert!(why.contains("25 files expected"), "{why}");
    // A team would find no server.
    let (short, out) = from("no server");
    std::fs::remove_file(short.join("team-server-0.2.0-beta.1-linux-arm64/vyron-server")).unwrap();
    let refused = script("release-files.sh", &[&short, of, &out]);
    assert!(!refused.status.success() && !out.exists());

    // As many as wanted, but not the right ones; nothing is copied.
    let (odd, out) = from("odd");
    let msi = odd.join("VYRON-0.2.0-beta.1-x86_64.msi");
    let file = msi.join("VYRON-0.2.0-beta.1-x86_64.msi");
    let refused = |wanted: &str| {
        let refused = script("release-files.sh", &[&odd, of, &out]);
        assert_eq!(refused.status.code(), Some(1), "{refused:?}");
        let why = String::from_utf8(refused.stderr).unwrap();
        assert!(why.contains(wanted), "{why}");
        assert!(!out.exists());
        assert!(odd.join("vyron-0.2.0-beta.1-linux-x86_64").is_dir());
    };
    std::fs::write(&file, b"").unwrap();
    refused("VYRON-0.2.0-beta.1-x86_64.msi is empty");
    std::fs::write(&file, b"the .msi").unwrap();
    let other = msi.join("VYRON-0.0.2-x86_64.msi");
    std::fs::rename(&file, &other).unwrap();
    refused("VYRON-0.0.2-x86_64.msi is not one of version 0.2.0-beta.1");
    std::fs::rename(&other, &file).unwrap();
    let twice = odd.join("twice");
    std::fs::create_dir_all(&twice).unwrap();
    std::fs::copy(&file, twice.join(file.file_name().unwrap())).unwrap();
    refused("VYRON-0.2.0-beta.1-x86_64.msi is there 2 times");
    std::fs::remove_dir_all(&twice).unwrap();

    // The disk is full while the .msi is copied: a file cut short is there,
    // and would be signed.
    let tools = folder.0.join("tools");
    std::fs::create_dir_all(&tools).unwrap();
    let full = "#!/bin/sh\nPATH=${PATH#*:}\ncase $1 in *.msi) \
        printf 'VYRON' > \"$2/${1##*/}\"; echo 'No space left on device' >&2; exit 1 ;; esac\n\
        exec cp \"$@\"\n";
    std::fs::write(tools.join("cp"), full).unwrap();
    let mode = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(tools.join("cp"), mode).unwrap();
    let mut path = tools.into_os_string();
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap());
    let cut = std::process::Command::new("bash")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scripts/release-files.sh"
        ))
        .args([odd.as_os_str(), of.as_os_str(), out.as_os_str()])
        .env("PATH", path)
        .output()
        .unwrap();
    assert!(!cut.status.success(), "{cut:?}");
    let why = String::from_utf8(cut.stderr).unwrap();
    assert!(why.contains("No space left"), "{why}");

    // A program of a rehearsal, or one that is missing: nothing is copied.
    let (wrong, out) = from("wrong");
    let program = wrong.join("vyron-0.2.0-beta.1-windows-x86_64/vyron.exe");
    std::fs::write(&program, REHEARSAL).unwrap();
    assert!(
        !script("release-files.sh", &[&wrong, of, &out])
            .status
            .success()
    );
    std::fs::remove_file(&program).unwrap();
    assert!(
        !script("release-files.sh", &[&wrong, of, &out])
            .status
            .success()
    );
    assert!(!out.exists());
}

/// Whatever the version says: a program of a rehearsal is packaged as
/// `0.0.x` only, below every version given to people.
#[cfg(unix)]
#[test]
fn a_program_of_a_rehearsal_goes_in_no_package() {
    let folder = Folder::new("no-package");
    let program = folder.0.join("vyron");
    std::fs::write(&program, REHEARSAL).unwrap();
    let out = folder.0.join("out");
    for args in [["linux", "x86_64"], ["macos", "arm64"], ["windows", ""]] {
        let [system, arch] = args.map(std::path::Path::new);
        let with: Vec<&std::path::Path> = if arch.as_os_str().is_empty() {
            vec![system, &program, &out]
        } else {
            vec![system, &program, arch, &out]
        };
        let refused = script("installers.sh", &with);
        assert_eq!(refused.status.code(), Some(1), "{refused:?}");
        let why = String::from_utf8(refused.stderr).unwrap();
        assert!(why.contains("not for people"), "{why}");
        assert!(names(&out).is_empty());
    }
}

/// Git sets these variables for a hook or a `git rebase --exec`, and obeys
/// them before the current folder. The rehearsal commits and tags in a copy:
/// it must not do it in the repository it was started from.
#[cfg(unix)]
#[test]
fn the_rehearsal_only_writes_in_its_copy() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;
    /// A command that knows no repository, whatever started the tests.
    fn free(program: &str) -> Command {
        let mut command = Command::new(program);
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_") {
                command.env_remove(name);
            }
        }
        command
    }
    let folder = Folder::new("rehearsal-copy");
    let repository = folder.0.join("repository");
    let scripts = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    std::fs::create_dir_all(repository.join("scripts")).unwrap();
    for name in ["rehearsal.sh", "release.sh"] {
        std::fs::copy(scripts.join(name), repository.join("scripts").join(name)).unwrap();
    }
    let workspace = "[workspace.package]\nversion = \"0.1.0\"\n";
    std::fs::write(repository.join("Cargo.toml"), workspace).unwrap();
    std::fs::write(repository.join("Cargo.lock"), "").unwrap();
    let notes = "# Changelog\n\n## Unreleased\n\nFaster.\n";
    std::fs::write(repository.join("CHANGELOG.md"), notes).unwrap();
    // Neither the lock file nor the notes are tried here: nothing is built.
    let tools = folder.0.join("tools");
    std::fs::create_dir_all(&tools).unwrap();
    std::fs::write(tools.join("cargo"), "#!/bin/sh\n").unwrap();
    let mode = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(tools.join("cargo"), mode).unwrap();
    let mut path = tools.into_os_string();
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap());

    let git = |args: &[&str]| {
        let out = free("git")
            .args(["-c", "user.name=Nora Petit", "-c"])
            .arg("user.email=nora@example.com")
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(&repository)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    git(&["init", "-q", "-b", "work"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "First"]);
    git(&["remote", "add", "origin", "https://example.com/vyron.git"]);
    let state = || {
        [
            git(&["for-each-ref"]),
            git(&["config", "--local", "--list"]),
            git(&["ls-files", "--stage"]),
            git(&["status", "--porcelain"]),
        ]
    };
    let before = state();

    let own = repository.join(".git");
    for (name, variables) in [
        ("alone", vec![]),
        ("hook", vec![("GIT_DIR", own.clone())]),
        (
            "all",
            vec![
                ("GIT_DIR", own.clone()),
                ("GIT_COMMON_DIR", own.clone()),
                ("GIT_WORK_TREE", repository.clone()),
                ("GIT_INDEX_FILE", own.join("index")),
                ("GIT_OBJECT_DIRECTORY", own.join("objects")),
            ],
        ),
    ] {
        let sources = folder.0.join(name);
        let done = free("bash")
            .arg(repository.join("scripts/rehearsal.sh"))
            .arg("sources")
            .arg(&sources)
            .envs(variables)
            .env("PATH", &path)
            .output()
            .unwrap();
        assert_eq!(state(), before, "{name}: {done:?}");
        assert!(done.status.success(), "{name}: {done:?}");
        for (letter, version) in [("A", "0.0.1"), ("B", "0.0.2")] {
            let made = std::fs::read_to_string(sources.join(letter).join("Cargo.toml")).unwrap();
            assert!(made.contains(version), "{name}: {made}");
        }
    }
}
