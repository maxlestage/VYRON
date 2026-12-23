//! The names of the packages (`scripts/package-version.sh`) and what the
//! updater makes of them.

use vyron_update::{Kind, classify};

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
