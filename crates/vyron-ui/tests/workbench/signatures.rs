//! Whose an extension is: said before it is installed, and an update from
//! another is refused.

use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use vyron_core::CommandId;
use vyron_core::i18n::Locale;
use vyron_extensions::Library;
use vyron_extensions::signature::{new_key, sign_folder};
use vyron_settings::Paths;
use vyron_ui::{Options, Workbench};

/// The folder of a version of an extension that asks for nothing, signed with
/// a key or not.
fn hello(name: &str, version: &str, key: Option<&Path>) -> PathBuf {
    let folder = temp(name);
    let manifest = format!(
        "id = \"nora.hello\"\nname = \"Hello\"\nversion = \"{version}\"\napi = \"1.1\"\nmain = \"main.ry\"\nauthor = \"Nora Petit\"\n\n[[commands]]\nid = \"say\"\ntitle = \"Say hello\"\n"
    );
    std::fs::write(folder.join("extension.toml"), manifest).unwrap();
    std::fs::write(folder.join("main.ry"), "fn run(cx) = {log: \"hello\"}\n").unwrap();
    if let Some(key) = key {
        sign_folder(&folder, key).unwrap();
    }
    folder
}

fn offer(h: &mut Harness<'static, Workbench>) {
    h.state_mut().run(CommandId::InstallExtension);
    settle(h);
}

fn click(h: &mut Harness<'static, Workbench>, label: &str) {
    h.get_by_label(label).click();
    settle(h);
}

/// The version installed, as the next launch finds it.
fn there(config: &Path) -> Option<String> {
    let library = Library::open(&Paths::under(config, config).extensions);
    let there = library.get("nora.hello");
    there.map(|e| e.manifest.version.to_string())
}

#[test]
fn whose_an_extension_is_is_said_and_nobody_takes_its_place() {
    let keys = temp("signature-keys");
    let (nora, other) = (keys.join("nora.key"), keys.join("other.key"));
    let hers = new_key(&nora).unwrap().to_string();
    let theirs = new_key(&other).unwrap().to_string();
    let folders = [
        hello("signature-1", "1.0.0", None),
        hello("signature-2", "1.0.1", None),
        hello("signature-3", "1.1.0", Some(&nora)),
        hello("signature-4", "1.2.0", Some(&nora)),
        hello("signature-5", "2.0.0", Some(&other)),
        hello("signature-6", "2.0.0", None),
        hello("signature-7", "1.3.0", Some(&nora)),
    ];
    // Changed since it was signed.
    std::fs::write(folders[6].join("main.ry"), "fn run(cx) = {}\n").unwrap();

    let config = temp("signature");
    let options = Options {
        paths: Some(Paths::under(&config, &config)),
        ..Options::default()
    };
    let mut h = harness(options, folders.iter().cloned().map(Some).collect());
    h.state_mut().run(CommandId::ShowExtensions);
    settle(&mut h);

    // It asks for nothing, and is not signed: it is said, and it can be left.
    offer(&mut h);
    h.get_by_label_contains("Not signed");
    h.get_by_label_contains("Nothing says who made it");
    click(&mut h, "Cancel");
    assert_eq!(there(&config), None);
    offer(&mut h);
    click(&mut h, "Allow and install");
    assert_eq!(there(&config).as_deref(), Some("1.0.1"));
    h.get_by_label("Not signed");

    // Signed for the first time: the key is said, then no more.
    offer(&mut h);
    let line = format!("Signed with the key {hers}");
    h.get_by_label_contains(&line);
    h.get_by_label_contains("compare this key with the one they publish");
    click(&mut h, "Allow and install");
    h.get_by_label(&line);
    offer(&mut h);
    assert!(h.query_by_label("Allow and install").is_none());
    assert_eq!(there(&config).as_deref(), Some("1.2.0"));

    // Another author, or nobody, under the same name.
    for refused in [format!("signed with the key {theirs}"), "not signed".into()] {
        offer(&mut h);
        // In its window, and in the status bar once it is closed.
        let title = "“Hello” was not changed";
        assert_eq!(h.query_all_by_label(title).count(), 2);
        h.get_by_label_contains("someone else may have made it");
        h.get_by_label(&format!("Installed: {line}"));
        let refused = refused[..1].to_uppercase() + &refused[1..];
        h.get_by_label(&format!("Refused: {refused}"));
        assert!(h.query_by_label("Allow and install").is_none());
        click(&mut h, "Close");
        assert_eq!(h.query_all_by_label(title).count(), 1);
        assert_eq!(there(&config).as_deref(), Some("1.2.0"));
    }

    h.state_mut()
        .change_settings(|s| s.appearance.locale = Some(Locale::Fr));
    offer(&mut h);
    assert_eq!(
        h.state().message().unwrap().text,
        "Impossible d'installer cette extension : un de ses fichiers a changé depuis sa signature. Rien n'a été installé."
    );
    assert_eq!(there(&config).as_deref(), Some("1.2.0"));
}
