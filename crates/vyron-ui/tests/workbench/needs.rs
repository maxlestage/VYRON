//! An extension that needs another: said before it is installed, installed
//! with it in two clicks, and said again when the other leaves.

use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::Path;
use vyron_core::CommandId;
use vyron_extensions::Library;
use vyron_settings::Paths;
use vyron_ui::{Options, Workbench};

/// The folder of an extension that needs others.
fn book(name: &str, id: &str, needs: &str) -> std::path::PathBuf {
    let folder = temp(name);
    let manifest = format!(
        "id = \"nora.{}\"\nname = \"{id}\"\nversion = \"1.0.0\"\napi = \"1.7\"\n\
         main = \"main.ry\"\ncategory = \"ui\"\n\n\
         [[commands]]\nid = \"say\"\ntitle = \"Say hello\"\n\n[needs]\n{needs}",
        id.to_lowercase()
    );
    std::fs::write(folder.join("extension.toml"), manifest).unwrap();
    std::fs::write(folder.join("main.ry"), "fn run(cx) = {log: \"hello\"}\n").unwrap();
    folder
}

fn click(h: &mut Harness<'static, Workbench>, label: &str) {
    h.get_by_label(label).click();
    settle(h);
}

/// The extensions installed, as the next launch finds them.
fn there(config: &Path) -> Vec<String> {
    let library = Library::open(&Paths::under(config, config).extensions);
    library.list.into_iter().map(|e| e.manifest.id).collect()
}

#[test]
fn an_extension_comes_with_the_one_it_needs_and_says_when_it_leaves() {
    let folders = [
        book("needs-far", "Far", "\"nora.nowhere\" = \"2\"\n").into(),
        book("needs-book", "Book", "\"vyron.case\" = \">=1\"\n").into(),
    ];
    let config = temp("needs");
    let options = Options {
        paths: Some(Paths::under(&config, &config)),
        ..Options::default()
    };
    let mut h = harness(options, folders.into());
    h.state_mut().run(CommandId::ShowExtensions);
    settle(&mut h);
    // The catalog puts each in its place.
    h.get_by_label("Engine");

    // Nothing here has what it needs: it is said, and what to do.
    h.state_mut().run(CommandId::InstallExtension);
    settle(&mut h);
    h.get_by_label_contains("“nora.nowhere” (2) is not installed.");
    h.get_by_label_contains("then start again");
    click(&mut h, "Close");
    assert!(there(&config).is_empty());

    // The catalog has it: it is installed first, then this one.
    h.state_mut().run(CommandId::InstallExtension);
    settle(&mut h);
    h.get_by_label_contains("“Case” (>=1) is not installed.");
    click(&mut h, "Install “Case” 1.0.0");
    h.get_by_label("Install “Case”?");
    click(&mut h, "Allow and install");
    assert_eq!(there(&config), ["vyron.case"]);
    h.get_by_label("Install “Book”?");
    h.get_by_label_contains("Not signed");
    click(&mut h, "Allow and install");
    assert_eq!(there(&config), ["nora.book", "vyron.case"]);

    // Removed, it says first who needs it, and that one says it then.
    h.state_mut().run(CommandId::ShowExtensions);
    settle(&mut h);
    assert!(h.query_by_label_contains("is not installed").is_none());
    h.get_all_by_label("Uninstall").last().unwrap().click();
    settle(&mut h);
    h.get_by_label("Uninstall “Case”?");
    h.get_by_label_contains("Others need it: Book.");
    h.get_all_by_label("Uninstall").last().unwrap().click();
    settle(&mut h);
    assert_eq!(there(&config), ["nora.book"]);
    h.get_by_label_contains("“Case” (>=1) is not installed.");
}
