//! A newer version of an extension: VYRON says it without being asked, at the
//! moments it looks for one of its own; a click brings it, a permission more is
//! asked for apart, and one that fails leaves the version that was there.

use crate::common::*;
use crate::tools::until_shown;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use vyron_core::CommandId;
use vyron_extensions::{Index, Library, Package, Sandbox, Withdrawn};
use vyron_settings::Paths;
use vyron_ui::updates::Updates;
use vyron_ui::{Options, Workbench};
use vyron_update::Install;

/// The extension “Yearbook” of Nora Petit, in Rythme.
fn book(version: &str, api: &str, permissions: &str) -> Package {
    let folder = temp(&format!("newer-book-{version}"));
    let manifest = format!(
        "id = \"nora.book\"\nname = \"Yearbook\"\nversion = \"{version}\"\napi = \"{api}\"\n\
         author = \"Nora Petit\"\nmain = \"main.ry\"\npermissions = [{permissions}]\n\n\
         [[commands]]\nid = \"say\"\ntitle = \"Say hello\"\n"
    );
    std::fs::write(folder.join("extension.toml"), manifest).unwrap();
    std::fs::write(folder.join("main.ry"), "fn run(cx) = {log: \"hello\"}\n").unwrap();
    let package = Package::from_folder(&Sandbox::new(), &folder).unwrap();
    std::fs::remove_dir_all(folder).unwrap();
    package
}

/// A catalog online with these: its folder, its address, what was asked of it.
fn site(name: &str, packages: &[Package]) -> (PathBuf, String, Arc<Mutex<Vec<String>>>) {
    let site = temp(name);
    publish(&site, &Index::of(packages), packages);
    let (address, asked) = file_server(site.clone());
    (site, format!("{address}/index.json"), asked)
}

fn publish(site: &Path, index: &Index, packages: &[Package]) {
    for (entry, p) in index.extensions.iter().zip(packages) {
        let file = site.join(&entry.manifest.path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, &p.manifest_text).unwrap();
        std::fs::write(site.join(&entry.module.path), &p.wasm).unwrap();
    }
    std::fs::write(site.join("index.json"), index.to_json()).unwrap();
}

/// A VYRON that looks for its own updates where there is none, at once.
fn options(config: &Path, catalog: &str) -> Options {
    Options {
        paths: Some(Paths::under(config, config)),
        catalog: Some(catalog.to_owned()),
        updates: Some(Updates {
            url: catalog.replace("index.json", "releases.json"),
            current: "0.1.0".into(),
            keys: Vec::new(),
            platform: Some("linux-x86_64".into()),
            install: Install::Program(config.join("vyron")),
            downloads: config.join("Downloads"),
            first_check: Duration::ZERO,
        }),
        ..Options::default()
    }
}

fn click(h: &mut Harness<'static, Workbench>, label: &str) {
    h.get_by_label(label).click();
    settle(h);
}

/// The version that the next launch finds, turned on and whole.
fn there(config: &Path) -> String {
    let library = Library::open(&Paths::under(config, config).extensions);
    assert!(library.broken.is_empty(), "{:?}", library.broken);
    let book = library.get("nora.book").unwrap();
    assert!(book.enabled && !book.modified);
    book.manifest.version.to_string()
}

fn install(config: &Path, package: &Package) {
    let mut library = Library::open(&Paths::under(config, config).extensions);
    library.install(package).unwrap();
}

fn said(h: &Harness<'static, Workbench>) -> String {
    h.state()
        .message()
        .map(|m| m.text.clone())
        .unwrap_or_default()
}

#[test]
fn a_newer_version_is_told_of_and_asks_for_what_it_wants_more() {
    let write = "\"editor.read\", \"editor.write\"";
    let newer = book("1.1.0", "1.1", write);
    let (_site, address, asked) = site("newer-site", std::slice::from_ref(&newer));
    let config = temp("newer");
    install(&config, &book("1.0.0", "1.1", "\"editor.read\""));
    let case = concat!(env!("CARGO_MANIFEST_DIR"), "/../../extensions/case");
    let another = Package::from_folder(&Sandbox::new(), Path::new(case)).unwrap();
    install(&config, &another);
    let mut h = harness(options(&config, &address), vec![]);
    until_shown(&mut h, "Extensions: one update");
    settle(&mut h);
    assert_eq!(
        said(&h),
        "“Yearbook” has a newer version, 1.1.0: install it from the extensions."
    );
    // Only the list was read.
    let seen = || {
        let list = asked.lock().unwrap().clone();
        let ours = list.into_iter().filter(|path| path != "/releases.json");
        ours.collect::<Vec<String>>()
    };
    assert_eq!(seen(), ["/index.json", "/index.json.sig"]);
    assert_eq!(there(&config), "1.0.0");

    // In the card of the one installed, and there alone.
    click(&mut h, "Extensions: one update");
    assert_eq!(h.query_all_by_label("Update (1.1.0)").count(), 1);
    // Before the others, whatever its name.
    let top = |name: &str| h.get_by_label(name).rect().top();
    assert!(top("Yearbook") < top("Case"));
    click(&mut h, "Update (1.1.0)");
    h.get_by_label("Update “Yearbook”?");
    h.get_by_label("nora.book · from 1.0.0 to 1.1.0");
    let place = |label: &str| h.get_by_label(label).rect().top();
    let more = place("This version also asks to:")..place("You already let it:");
    let writes = h
        .query_all_by_label_contains("Change the text of the editor")
        .any(|node| more.contains(&node.rect().top()));
    assert!(writes, "apart from what it had");
    // Refused: nothing changes, and it stays offered.
    click(&mut h, "Cancel");
    assert_eq!(there(&config), "1.0.0");
    click(&mut h, "Update (1.1.0)");
    click(&mut h, "Allow and install");
    assert_eq!(said(&h), "“Yearbook” updated from 1.0.0 to 1.1.0.");
    assert_eq!(there(&config), "1.1.0");
    assert!(h.query_by_label("Update (1.1.0)").is_none());
    h.get_by_label("Extensions");
    drop(h);

    // Up to date, the next launch says nothing.
    let mut h = harness(options(&config, &address), vec![]);
    h.run_steps(4);
    settle(&mut h);
    assert!(!said(&h).contains("newer version"), "{}", said(&h));
}

#[test]
fn an_update_that_cannot_be_brought_leaves_the_one_there() {
    let newer = book("1.2.0", "1.1", "");
    let (site, address, _) = site("newer-bad", std::slice::from_ref(&newer));
    let config = temp("newer-stays");
    install(&config, &book("1.0.0", "1.1", ""));
    // What is served is not what the list says.
    let main = site.join("nora.book/1.2.0/main.ry");
    std::fs::write(&main, "fn run(cx) = {log: \"other\"}\n").unwrap();
    let mut h = harness(options(&config, &address), vec![]);
    until_shown(&mut h, "Extensions: one update");
    h.state_mut().run(CommandId::ShowExtensions);
    settle(&mut h);
    click(&mut h, "Update (1.2.0)");
    let why = said(&h);
    assert!(why.starts_with("“Yearbook” was not updated: "), "{why}");
    assert!(why.ends_with("Version 1.0.0 is still there, with what it keeps."));
    assert_eq!(there(&config), "1.0.0");

    // Downloaded whole, but the disk refuses it.
    std::fs::write(&main, &newer.wasm).unwrap();
    let folder = Paths::under(&config, &config).extensions;
    let state = folder.join("state.toml");
    let known = std::fs::read(&state).unwrap();
    std::fs::remove_file(&state).unwrap();
    std::fs::create_dir(&state).unwrap();
    click(&mut h, "Update (1.2.0)");
    if h.query_by_label("Allow and install").is_some() {
        click(&mut h, "Allow and install");
    }
    let why = said(&h);
    assert!(
        why.ends_with("Version 1.0.0 is still there, with what it keeps."),
        "{why}"
    );
    std::fs::remove_dir(&state).unwrap();
    std::fs::write(&state, &known).unwrap();
    assert_eq!(there(&config), "1.0.0");

    // Tried again, it comes.
    click(&mut h, "Update (1.2.0)");
    assert_eq!(said(&h), "“Yearbook” updated from 1.0.0 to 1.2.0.");
    assert_eq!(there(&config), "1.2.0");
}

#[test]
fn nothing_is_looked_for_without_extensions_nor_against_the_settings() {
    let newer = book("1.3.0", "1.1", "");
    let (site, address, asked) = site("newer-quiet", std::slice::from_ref(&newer));
    let index = |asked: &Mutex<Vec<String>>| {
        let asked = asked.lock().unwrap();
        asked.iter().any(|path| path.starts_with("/index.json"))
    };
    let wait = |h: &mut Harness<'static, Workbench>| {
        for _ in 0..20 {
            h.run_steps(2);
            std::thread::sleep(Duration::from_millis(20));
        }
        settle(h);
    };
    // No extension here.
    let config = temp("newer-none");
    let mut h = harness(options(&config, &address), vec![]);
    wait(&mut h);
    assert!(!index(&asked));
    drop(h);

    // One, but the settings say no, before the first look.
    install(&config, &book("1.0.0", "1.1", ""));
    let mut later = options(&config, &address);
    let updates = later.updates.as_mut().unwrap();
    updates.first_check = Duration::from_millis(300);
    let mut h = harness(later, vec![]);
    h.state_mut().change_settings(|s| s.updates.check = false);
    wait(&mut h);
    assert!(!index(&asked));
    h.get_by_label("Extensions");
    h.state_mut().change_settings(|s| s.updates.check = true);
    drop(h);

    // One made for a later VYRON: it is not told of, its card says what to do.
    let mut list = Index::of(std::slice::from_ref(&newer));
    list.extensions[0].api = vyron_extensions::Api::parse("1.99").unwrap();
    std::fs::write(site.join("index.json"), list.to_json()).unwrap();
    let mut h = harness(options(&config, &address), vec![]);
    wait(&mut h);
    assert!(index(&asked));
    h.get_by_label("Extensions");
    h.state_mut().run(CommandId::ShowExtensions);
    settle(&mut h);
    h.get_by_label_contains("Made for extension API 1.99: update VYRON");
    drop(h);

    // A site that does not answer says nothing.
    std::fs::remove_file(site.join("index.json")).unwrap();
    let mut h = harness(options(&config, &address), vec![]);
    wait(&mut h);
    h.state_mut().run(CommandId::ShowExtensions);
    settle(&mut h);
    assert!(h.query_by_label_contains("could not be read").is_none());
    h.get_by_label("Look online");
}

#[test]
fn an_extension_taken_back_from_the_catalog_is_told_of() {
    let first = book("1.0.0", "1.1", "");
    let (site, address, _) = site("newer-back", std::slice::from_ref(&first));
    let config = temp("newer-back-here");
    install(&config, &first);
    let mut list = Index::of(std::slice::from_ref(&first));
    list.withdrawn.push(Withdrawn {
        id: "nora.book".into(),
        versions: "<=1.0.0".into(),
        why: "It loses the last page.".into(),
        whys: [("fr".into(), "Elle perd la dernière page.".into())].into(),
    });
    std::fs::write(site.join("index.json"), list.to_json()).unwrap();
    let folder = temp("newer-back-folder");
    std::fs::write(folder.join("extension.toml"), &first.manifest_text).unwrap();
    std::fs::write(folder.join("main.ry"), &first.wasm).unwrap();
    let mut h = harness(options(&config, &address), vec![Some(folder)]);
    for _ in 0..200 {
        h.run_steps(2);
        if said(&h).contains("Yearbook") {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    settle(&mut h);
    assert_eq!(
        said(&h),
        "“Yearbook” was withdrawn from the catalog: It loses the last page."
    );
    // For as long as it is on, in the bar of the views too.
    h.get_by_label("Extensions withdrawn from the catalog: 1");
    // Told, and left as it was; the catalog does not offer it any more.
    assert_eq!(there(&config), "1.0.0");
    h.state_mut().run(CommandId::ShowExtensions);
    settle(&mut h);
    h.get_by_label_contains("Withdrawn from the catalog: It loses the last page.");
    h.state_mut()
        .change_settings(|s| s.appearance.locale = Some(vyron_core::i18n::Locale::Fr));
    settle(&mut h);
    h.get_by_label_contains("Retirée du catalogue : Elle perd la dernière page.");
    h.state_mut()
        .change_settings(|s| s.appearance.locale = Some(vyron_core::i18n::Locale::En));
    settle(&mut h);
    click(&mut h, "Uninstall");
    if h.query_by_label("Uninstall “Yearbook”?").is_some() {
        h.query_all_by_label("Uninstall").last().unwrap().click();
        settle(&mut h);
    }
    assert!(h.query_by_label("Yearbook").is_none(), "nor offered again");

    // From a folder, it is said before it is installed.
    h.state_mut().run(CommandId::InstallExtension);
    settle(&mut h);
    h.get_by_label_contains("Withdrawn from the catalog: It loses the last page.");
    click(&mut h, "Cancel");
}
