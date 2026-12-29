//! The packages of a release, from the window to the terminal. Nothing is
//! ever sent: the terminal of the tests only notes its commands.

use super::super::ChangelogState;
use super::super::release::Release;
use super::super::release::tests::{DAY, button, prepared, said};
use super::super::tests::git;
use crate::stage::{Folder, Stage};
use std::path::Path;
use vyron_core::process;
use vyron_panel::icons;

/// The shop is a crate that Cargo can pack, with these files too.
fn with(files: &[(&str, &str)]) -> impl FnOnce(&Path) {
    let files: Vec<(String, String)> = (files.iter())
        .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
        .collect();
    move |root| {
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/lib.rs"), "//! The shop.\n").unwrap();
        // As Cargo writes it: it would change another one.
        let lock = std::fs::read_to_string(root.join("Cargo.lock")).unwrap();
        std::fs::write(root.join("Cargo.lock"), format!("version = 4\n\n{lock}")).unwrap();
        for (name, text) in files {
            std::fs::write(root.join(name), text).unwrap();
        }
        git(root, DAY, &["add", "-A"]);
        git(root, DAY, &["commit", "-q", "-m", "chore: the shop"]);
    }
}

fn ends(stage: &mut Stage<ChangelogState>) {
    stage.wait(|p| !p.view.release.as_ref().is_some_and(Release::is_waited));
    stage.draw();
}

/// The release of the shop, made and sent, its packages shown.
fn released(files: &[(&str, &str)]) -> (Folder, Folder, Stage<ChangelogState>) {
    let (folder, there, mut stage) = prepared(with(files));
    stage.click("Commit and tag");
    ends(&mut stage);
    // The tag first: a package says where its files are.
    stage.assert_hides(&["crates.io"]);
    stage.click("Send the branch and the tag…");
    stage.click(&button(icons::SEND, "Send"));
    ends(&mut stage);
    stage.wait(|p| {
        let release = p.view.release.as_ref().unwrap();
        let packages = release.packages();
        packages.is_some_and(super::Packages::are_there)
    });
    ends(&mut stage);
    (folder, there, stage)
}

#[test]
fn a_crate_is_published_after_its_files_were_shown_and_a_yes() {
    let (folder, _there, mut stage) = released(&[]);
    // That of the tests is for nobody else.
    stage.assert_shows(&["shop 1.3.0  ·  crates.io"]);
    stage.click(&button(icons::SEARCH, "See what would leave"));
    ends(&mut stage);
    stage.assert_shows(&["shop-1.3.0.crate", "src/lib.rs", "CHANGELOG.md"]);
    stage.assert_shows(&["Publish shop 1.3.0 on crates.io? A published version"]);
    assert!(stage.host().terminal.is_empty());
    stage.click("Cancel");
    stage.assert_shows(&["shop 1.3.0  ·  crates.io"]);
    assert!(stage.host().terminal.is_empty());
    stage.click(&button(icons::SEARCH, "See what would leave"));
    ends(&mut stage);
    stage.click(&button(icons::SEND, "Publish"));
    let [(title, command)] = &stage.host().terminal[..] else {
        panic!("one terminal");
    };
    assert_eq!(title, "Publish v1.3.0");
    assert!(
        command.starts_with("cargo publish") && command.contains("shop@1.3.0"),
        "{command}"
    );
    // The terminal is under this window.
    assert!(!stage.view().open);
    stage.view().open = true;
    stage.draw();
    stage.assert_shows(&["The terminal “Publish v1.3.0” sends them."]);
    stage.click("Look again");
    ends(&mut stage);
    stage.assert_shows(&["shop 1.3.0  ·  crates.io", "See what would leave"]);
    assert_eq!(said(&folder.0, &["status", "--porcelain"]), "");
}

#[test]
fn a_private_file_stops_the_package() {
    let (_folder, _there, mut stage) = released(&[("cle.pem", "nothing\n")]);
    stage.click(&button(icons::SEARCH, "See what would leave"));
    ends(&mut stage);
    stage.assert_shows(&["cle.pem may hold keys or passwords"]);
    stage.assert_hides(&["A published version"]);
    let publish = button(icons::SEND, "Publish");
    assert!(!stage.is_enabled(&publish));
    stage.click(&publish);
    assert!(stage.host().terminal.is_empty());
}

#[test]
fn other_files_than_those_of_the_tag_are_not_published() {
    let (folder, _there, mut stage) = released(&[]);
    let root = &folder.0;
    // Changed after the look: seen at the press.
    std::fs::write(root.join("src/lib.rs"), "//! Another.\n").unwrap();
    stage.click(&button(icons::SEARCH, "See what would leave"));
    ends(&mut stage);
    stage.assert_shows(&["changes that Git does not have"]);
    git(root, DAY, &["commit", "-q", "-am", "More"]);
    stage.click("Look again");
    ends(&mut stage);
    stage.assert_shows(&["not those of v1.3.0"]);
    git(root, DAY, &["checkout", "-q", "v1.3.0"]);
    stage.click("Look again");
    ends(&mut stage);
    stage.assert_hides(&["not those of v1.3.0", "Look again"]);
    stage.assert_shows(&["See what would leave"]);
}

#[test]
fn nothing_of_a_folder_that_is_not_trusted_is_made_ready() {
    let (folder, _there, mut stage) = released(&[]);
    stage.host().held.push(folder.0.clone());
    stage.click(&button(icons::SEARCH, "See what would leave"));
    ends(&mut stage);
    stage.assert_shows(&["shop 1.3.0  ·  crates.io"]);
    stage.assert_hides(&["shop-1.3.0.crate"]);
}

#[test]
fn a_package_that_is_not_ready_says_why_and_stops_the_others() {
    if process::which("npm").is_none() {
        return;
    }
    let manifest = r#"{"name": "shop-js", "version": "1.2.0",
        "scripts": {"prepublishOnly": "node none.js"}}"#;
    let (_folder, _there, mut stage) = released(&[("package.json", manifest)]);
    stage.assert_shows(&["shop 1.3.0  ·  crates.io", "shop-js 1.3.0  ·  npm"]);
    stage.click(&button(icons::SEARCH, "See what would leave"));
    ends(&mut stage);
    stage.assert_shows(&["shop-js is not ready.", "shop-1.3.0.crate"]);
    assert!(!stage.is_enabled(&button(icons::SEND, "Publish")));
    // Without it, the other leaves.
    stage.click("Cancel");
    stage.click("shop-js 1.3.0  ·  npm");
    stage.click(&button(icons::SEARCH, "See what would leave"));
    ends(&mut stage);
    stage.click(&button(icons::SEND, "Publish"));
    let commands = &stage.host().terminal[0].1;
    assert!(!commands.contains("npm"), "{commands}");
}

/// A project that is on no server with pages still has packages to give.
#[test]
fn the_packages_of_a_release_made_before_are_offered_from_the_notes() {
    let (_folder, _there, mut stage) = released(&[]);
    stage.click("Back to the notes");
    stage.click("Publish v1.3.0…");
    ends(&mut stage);
    stage.wait(|p| {
        let release = p.view.release.as_ref().unwrap();
        release.packages().is_some_and(super::Packages::are_there)
    });
    stage.draw();
    stage.assert_shows(&[
        "not on a server where VYRON can show",
        "shop 1.3.0  ·  crates.io",
    ]);
}
