//! The updates of VYRON, against a GitHub of files served here: the
//! signed manifest checked, the program downloaded and replaced, a
//! release signed by another key refused, and the check made by itself
//! when VYRON starts, unless the settings say no.

use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use std::time::Duration;
use vyron_core::CommandId;
use vyron_ui::updates::{Status, Updates};
use vyron_ui::{Options, Workbench};
use vyron_update::{Install, MANIFEST, SIGNATURE};

const NEW_PROGRAM: &[u8] = b"VYRON 0.2.0, the program";

/// A GitHub with one release, 0.2.0, its manifest signed with `private`:
/// the folder it serves, its address, what was asked of it.
fn github(
    name: &str,
    private: &str,
) -> (
    PathBuf,
    String,
    std::sync::Arc<std::sync::Mutex<Vec<String>>>,
) {
    let site = temp(name);
    let release = site.join("download/v0.2.0");
    std::fs::create_dir_all(&release).unwrap();
    std::fs::write(release.join("vyron-0.2.0-linux-x86_64"), NEW_PROGRAM).unwrap();
    std::fs::write(release.join("vyron-0.2.0-linux-x86_64.tar.gz"), b"archive").unwrap();
    let manifest = vyron_update::manifest_of(&release, "0.2.0").unwrap();
    let json = serde_json::to_string_pretty(&manifest).unwrap();
    std::fs::write(release.join(MANIFEST), &json).unwrap();
    let signature = vyron_update::sign(json.as_bytes(), private).unwrap();
    std::fs::write(release.join(SIGNATURE), signature).unwrap();
    let (address, asked) = file_server(site.clone());
    let assets: Vec<serde_json::Value> = std::fs::read_dir(&release)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            let name = e.file_name().to_string_lossy().into_owned();
            serde_json::json!({
                "name": name,
                "size": e.metadata().unwrap().len(),
                "browser_download_url": format!("{address}/download/v0.2.0/{name}"),
            })
        })
        .collect();
    let releases = serde_json::json!([{
        "tag_name": "v0.2.0",
        "draft": false,
        "prerelease": false,
        "html_url": format!("{address}/releases/v0.2.0"),
        "body": "Nora Petit made the editor faster.",
        "published_at": "2026-12-20T10:00:00Z",
        "assets": assets,
    }]);
    std::fs::write(site.join("releases.json"), releases.to_string()).unwrap();
    (site, address, asked)
}

/// The updates of a VYRON 0.1.0 unpacked in a folder of its own.
fn updates(address: &str, public: &str, program: &Path, first_check: Duration) -> Updates {
    Updates {
        url: format!("{address}/releases.json"),
        current: "0.1.0".into(),
        keys: vec![public.to_owned()],
        platform: Some("linux-x86_64".into()),
        install: Install::Program(program.to_path_buf()),
        downloads: program.parent().unwrap().join("Downloads"),
        first_check,
    }
}

fn wait_updates(h: &mut Harness<'static, Workbench>) {
    let start = std::time::Instant::now();
    loop {
        h.run_steps(2);
        if !h.state().app.updates.busy() || start.elapsed() > Duration::from_secs(20) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    h.run();
}

#[test]
fn a_signed_update_is_offered_downloaded_checked_and_put_in_place() {
    let (private, public) = vyron_update::new_key().unwrap();
    let (_site, address, asked) = github("updates-signed", &private);
    let folder = temp("updates-program");
    let program = folder.join("vyron");
    std::fs::write(&program, b"VYRON 0.1.0").unwrap();
    let mut h = harness(
        Options {
            updates: Some(updates(
                &address,
                &public,
                &program,
                Duration::from_secs(3600),
            )),
            ..Options::default()
        },
        vec![],
    );
    // Help › Check for Updates…
    h.state_mut().run(CommandId::CheckForUpdates);
    h.step();
    wait_updates(&mut h);
    h.get_by_label("VYRON 0.2.0 is available. You have version 0.1.0.");
    h.get_by_label("Nora Petit made the editor faster.");
    h.get_by_label_contains("signed with the key of VYRON");
    // Offered in the status bar too.
    h.get_by_label_contains("VYRON 0.2.0 available");
    // Nothing downloaded but the list and the manifest before the click.
    let names = |asked: &std::sync::Mutex<Vec<String>>| asked.lock().unwrap().clone();
    assert_eq!(
        names(&asked),
        [
            "/releases.json".to_owned(),
            format!("/download/v0.2.0/{MANIFEST}"),
            format!("/download/v0.2.0/{SIGNATURE}"),
        ]
    );
    assert_eq!(std::fs::read(&program).unwrap(), b"VYRON 0.1.0");

    h.get_by_label_contains("Install and restart").click();
    h.step();
    wait_updates(&mut h);
    assert!(
        names(&asked)
            .last()
            .is_some_and(|p| p == "/download/v0.2.0/vyron-0.2.0-linux-x86_64")
    );
    // The program is the new one, and nothing else is left beside it.
    assert_eq!(std::fs::read(&program).unwrap(), NEW_PROGRAM);
    let left: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, ["vyron"]);
    h.get_by_label_contains("VYRON 0.2.0 is installed.");
    h.get_by_label("Restart now");
    assert!(matches!(h.state().app.updates.status, Status::Done(..)));
}

#[test]
fn a_release_signed_with_another_key_is_not_offered_nor_downloaded() {
    let (private, _) = vyron_update::new_key().unwrap();
    let (_, trusted) = vyron_update::new_key().unwrap();
    let (_site, address, asked) = github("updates-other-key", &private);
    let program = temp("updates-other-program").join("vyron");
    std::fs::write(&program, b"VYRON 0.1.0").unwrap();
    let mut h = harness(
        Options {
            updates: Some(updates(
                &address,
                &trusted,
                &program,
                Duration::from_secs(3600),
            )),
            ..Options::default()
        },
        vec![],
    );
    h.state_mut().run(CommandId::CheckForUpdates);
    h.step();
    wait_updates(&mut h);
    h.get_by_label(
        "Version 0.2.0 on GitHub is not signed with the key of VYRON: it is not offered.",
    );
    assert!(h.query_by_label_contains("Install and restart").is_none());
    assert!(h.query_by_label_contains("VYRON 0.2.0 available").is_none());
    assert!(
        !asked
            .lock()
            .unwrap()
            .iter()
            .any(|p| p.ends_with("linux-x86_64"))
    );
    assert_eq!(std::fs::read(&program).unwrap(), b"VYRON 0.1.0");
}

#[test]
fn vyron_looks_by_itself_when_it_starts_unless_the_settings_say_no() {
    let (private, public) = vyron_update::new_key().unwrap();
    let (_site, address, asked) = github("updates-by-itself", &private);
    let program = temp("updates-by-itself-program").join("vyron");
    std::fs::write(&program, b"VYRON 0.1.0").unwrap();

    // Told no (before its first look, half a second after it starts):
    // nothing is asked of GitHub, however long it runs.
    let mut h = harness(
        Options {
            updates: Some(updates(
                &address,
                &public,
                &program,
                Duration::from_millis(500),
            )),
            ..Options::default()
        },
        vec![],
    );
    h.state_mut().change_settings(|s| s.updates.check = false);
    for _ in 0..40 {
        h.run_steps(2);
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(asked.lock().unwrap().is_empty());
    drop(h);

    // By default: it looks, says it once, and offers it in the status bar;
    // nothing is downloaded or installed without a click.
    let mut h = harness(
        Options {
            updates: Some(updates(&address, &public, &program, Duration::ZERO)),
            ..Options::default()
        },
        vec![],
    );
    assert!(h.state().settings().updates.check);
    h.run_steps(2);
    wait_updates(&mut h);
    assert!(h.state().app.updates.available().is_some());
    assert!(!h.state().app.updates.open);
    h.get_by_label_contains("VYRON 0.2.0 available").click();
    h.run();
    h.get_by_label("VYRON 0.2.0 is available. You have version 0.1.0.");
    assert!(h.state().message().is_some_and(|m| {
        m.text == "VYRON 0.2.0 is available: click it in the status bar to install it."
    }));
    assert_eq!(asked.lock().unwrap().len(), 3);
    assert_eq!(std::fs::read(&program).unwrap(), b"VYRON 0.1.0");
}

#[test]
fn the_newest_version_is_said_up_to_date() {
    let (private, public) = vyron_update::new_key().unwrap();
    let (_site, address, _) = github("updates-up-to-date", &private);
    let program = temp("updates-up-to-date-program").join("vyron");
    let mut config = updates(&address, &public, &program, Duration::from_secs(3600));
    config.current = "0.2.0".into();
    let mut h = harness(
        Options {
            updates: Some(config),
            ..Options::default()
        },
        vec![],
    );
    h.state_mut().run(CommandId::CheckForUpdates);
    h.step();
    wait_updates(&mut h);
    h.get_by_label_contains("You have the latest version: VYRON 0.2.0.");
}

#[test]
fn without_updates_the_command_says_so_and_asks_nothing() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::CheckForUpdates);
    h.step();
    h.run();
    h.get_by_label("Updates are not available on this system.");
}
