//! The tools: studios, security, insight and the other windows of their own.

use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vyron_core::{CommandId, Locale};
use vyron_settings::Paths;
use vyron_ui::{Options, Workbench};

#[test]
fn extensions_install_with_their_permissions_and_run_from_the_palette() {
    let config = temp("extensions");
    let paths = Paths::under(&config, &config);
    let stats = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/stats");
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            ..Options::default()
        },
        vec![Some(stats)],
    );
    h.state_mut().run(CommandId::ShowExtensions);
    // The modules of the catalog are compiled beside the interface: the
    // first frame only starts it.
    h.step();
    assert!(h.state().is_busy());
    settle(&mut h);
    h.get_by_label("INSTALLED · 0");
    h.get_by_label("CATALOG");

    // From the catalog: its permissions are asked for first.
    h.get_all_by_label("Install").next().unwrap().click();
    h.run();
    h.get_by_label("Install “Case”?");
    // In the question, and for three extensions of the catalog.
    assert_eq!(
        h.get_all_by_label_contains("Change the text of the editor")
            .count(),
        4
    );
    h.get_by_label("Allow and install").click();
    h.run();
    assert_eq!(h.state().message().unwrap().text, "“Case” 1.0.0 installed.");
    h.get_by_label("INSTALLED · 1");
    assert!(paths.extensions.join("vyron.case/extension.wasm").is_file());

    // Its commands are in the palette: on the word at the caret.
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Paste("let parseHttpRequest = 1;".into()));
    h.run();
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_caret(8, false);
    palette_run(&mut h, "snake");
    wait_for_extension(&mut h, |wb| {
        wb.active_document()
            .unwrap()
            .buffer
            .text()
            .contains("parse_http")
    });
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.buffer.text(), "let parse_http_request = 1;");
    assert_eq!(doc.buffer.selected_text(), "parse_http_request");

    // From a folder, the same way; its message is shown.
    h.state_mut().run(CommandId::InstallExtension);
    // Its module is compiled beside the interface, then offered.
    assert!(h.state().is_busy());
    settle(&mut h);
    h.get_by_label("Install “Text statistics”?");
    assert!(h.get_all_by_label_contains("Show messages").count() >= 2);
    h.get_by_label("Allow and install").click();
    h.run();
    h.get_by_label("INSTALLED · 2");
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .select(0, 0);
    palette_run(&mut h, "count words");
    wait_for_extension(&mut h, |wb| {
        wb.message()
            .is_some_and(|m| m.text.starts_with("Text statistics"))
    });
    assert_eq!(
        h.state().message().unwrap().text,
        "Text statistics · 4 words · 1 lines · 27 characters (24 not blank) · 1 min to read"
    );

    // Turned off, its commands leave the palette; off it stays.
    h.get_by_label("Enabled Case").click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    h.event(Event::Text("snake".into()));
    h.run();
    assert!(h.query_by_label_contains("To snake_case").is_none());
    h.key_press(Key::Escape);
    h.run();
    let again = vyron_extensions_state(&paths);
    assert!(again.contains("vyron.case"), "{again}");

    // Uninstalled, it is gone from the disk.
    h.get_all_by_label("Uninstall").next().unwrap().click();
    h.run();
    assert_eq!(h.state().message().unwrap().text, "“Case” uninstalled.");
    h.get_by_label("INSTALLED · 1");
    assert!(!paths.extensions.join("vyron.case").exists());

    // Changed on the disk behind its back: it is off, until installed again,
    // and its permissions are asked for again.
    let module = paths.extensions.join("vyron.text-stats/extension.wasm");
    let mut bytes = std::fs::read(&module).unwrap();
    bytes.push(0);
    std::fs::write(&module, bytes).unwrap();
    drop(h);
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            ..Options::default()
        },
        vec![],
    );
    h.state_mut().run(CommandId::ShowExtensions);
    settle(&mut h);
    h.get_by_label_contains("Modified on the disk since it was installed");
    assert!(h.query_by_label("Enabled Text statistics").is_none());
    h.get_by_label("Install again").click();
    h.run();
    h.get_by_label("Install “Text statistics”?");
    h.get_by_label("Allow and install").click();
    h.run();
    assert!(h.query_by_label_contains("Modified on the disk").is_none());
    h.get_by_label("Enabled Text statistics");
}

#[test]
fn neovim_mode_edits_with_a_real_neovim() {
    if vyron_nvim::find_program("", &vyron_nvim::NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let dir = project();
    let mut h = harness(
        Options {
            folder: Some(dir.clone()),
            ..Default::default()
        },
        vec![],
    );
    settle(&mut h);
    h.state_mut()
        .change_settings(|s| s.neovim.args = vec!["--clean".into(), "-n".into()]);
    h.state_mut().run(CommandId::ToggleNeovim);
    until(&mut h, "Neovim starts", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains('~'))
    });
    assert!(h.state().settings().neovim.enabled, "the choice is kept");
    h.get_by_role_and_label(Role::MultilineTextInput, "Neovim");
    // The explorer opens files in Neovim.
    h.get_by_label("▸ src").click();
    settle(&mut h);
    h.get_by_label("main.rs").click();
    until(&mut h, "the file in Neovim", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains("println!"))
    });
    // Keys go to Neovim, even those that are shortcuts of VYRON.
    h.get_by_role_and_label(Role::MultilineTextInput, "Neovim")
        .click();
    h.step();
    h.event(Event::Text("ggOhello <vyron>".into()));
    h.key_press(Key::Escape);
    until(&mut h, "the typed text", |wb| {
        wb.neovim_screen()
            .is_some_and(|s| s.starts_with("hello <vyron>"))
    });
    // Ctrl+A is "select all" in VYRON, "increment" in Neovim.
    h.event(Event::Text("Otask 41".into()));
    h.key_press(Key::Escape);
    h.key_press_modifiers(Modifiers::CTRL, Key::A);
    until(&mut h, "Ctrl+A goes to Neovim", |wb| {
        wb.neovim_screen().is_some_and(|s| s.starts_with("task 42"))
    });
    // Back to VYRON: Neovim asks about the changed buffer.
    h.state_mut().run(CommandId::ToggleNeovim);
    until(&mut h, "the question", |wb| {
        wb.neovim_screen()
            .is_some_and(|s| s.contains("Save changes"))
    });
    h.event(Event::Text("N".into()));
    until(&mut h, "Neovim exits", |wb| !wb.neovim_running());
    assert!(!h.state().settings().neovim.enabled);
    assert!(
        std::fs::read_to_string(dir.join("src/main.rs"))
            .unwrap()
            .starts_with("fn main"),
        "nothing saved"
    );
}

#[test]
fn a_neovim_set_aside_gives_the_window_back_and_hides_nothing_typed() {
    if vyron_nvim::find_program("", &vyron_nvim::NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let known = std::fs::canonicalize(project()).unwrap();
    let stranger = std::fs::canonicalize(temp("nvim-aside")).unwrap();
    let file = stranger.join("a.txt");
    std::fs::write(&file, "on the disk\n").unwrap();
    let options = Options {
        trust_folders: true,
        folder: Some(known.clone()),
        ..Default::default()
    };
    let mut h = harness(options, vec![]);
    settle(&mut h);
    h.state_mut().run(CommandId::TrustFolder);
    h.state_mut()
        .change_settings(|s| s.neovim.args = vec!["--clean".into(), "-n".into()]);
    h.state_mut().run(CommandId::ToggleNeovim);
    until(&mut h, "Neovim starts", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains('~'))
    });
    // A buffer not saved, then a folder not trusted: VYRON's own editor.
    h.get_by_role_and_label(Role::MultilineTextInput, "Neovim")
        .click();
    h.step();
    h.event(Event::Text("inotes of Nora".into()));
    h.key_press(Key::Escape);
    until(&mut h, "the typed text", |wb| {
        wb.neovim_screen()
            .is_some_and(|s| s.contains("notes of Nora"))
    });
    h.state_mut().open_folder(stranger.clone());
    settle(&mut h);
    assert!(!h.state().neovim_running());

    // Closing the window: Neovim is shown for its question, and cancelled,
    // it gives the window back.
    h.state_mut().run(CommandId::Quit);
    until(&mut h, "the question", |wb| {
        wb.neovim_running()
            && wb
                .neovim_screen()
                .is_some_and(|s| s.contains("Save changes"))
    });
    h.event(Event::Text("C".into()));
    until(&mut h, "it is set aside again", |wb| !wb.neovim_running());
    h.state_mut().open_path(file.clone());
    settle(&mut h);
    let shown = h.state().active_document().and_then(|d| d.path.clone());
    assert_eq!(shown.as_deref(), Some(file.as_path()));

    // Typed here, then trusted: Neovim waits for it to be saved.
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("typed here\n");
    h.state_mut().run(CommandId::TrustFolder);
    h.step();
    h.step();
    assert!(!h.state().neovim_running(), "the text typed is still shown");
    let said = h.state().message().map(|m| m.text.clone());
    assert_eq!(said.as_deref(), Some(Locale::En.strings().nvim_unsaved));
    h.state_mut().run(CommandId::Save);
    until(&mut h, "Neovim comes back on it", |wb| {
        wb.neovim_running() && wb.neovim_screen().is_some_and(|s| s.contains("typed here"))
    });

    // The question cancelled before is forgotten: turned off, Neovim
    // exits, and VYRON stays.
    h.state_mut().run(CommandId::ToggleNeovim);
    until(&mut h, "the question", |wb| {
        wb.neovim_screen()
            .is_some_and(|s| s.contains("Save changes"))
    });
    h.event(Event::Text("N".into()));
    until(&mut h, "Neovim exits", |wb| wb.neovim_screen().is_none());
    let said = h.state().message().map(|m| m.text.clone());
    assert_eq!(said.as_deref(), Some(Locale::En.strings().nvim_exited));
    assert!(!h.state().is_closing());
}

#[test]
fn dependency_guardian_lists_the_dependencies_and_finds_what_to_update() {
    let dir = temp("guardian");
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = \"1.0\"\nrand = \"0.8\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.100\"\n\n[[package]]\nname = \"rand\"\nversion = \"0.8.5\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("requirements.txt"), "requests==2.31.0\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::G);
    h.run();
    assert!(h.state().understand.guardian.open);
    let names: Vec<&str> = h
        .state()
        .understand
        .guardian
        .deps
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(names, ["rand", "serde", "requests"]);
    h.get_by_value("3 dependencies in 2 manifests");
    h.get_by_value("requirements.txt");

    // Checked against the small server, never the real registries.
    let address = registries();
    h.state_mut().understand.guardian.sources = Some(vyron_deps::Sources {
        crates: format!("{address}/crates"),
        npm: format!("{address}/npm"),
        pypi: format!("{address}/pypi"),
        go: format!("{address}/go"),
        osv: format!("{address}/osv"),
    });
    h.get_by_label("Check online").click();
    h.run_steps(2);
    settle(&mut h);
    h.run();
    assert!(h.state().understand.guardian.findings.is_some());
    h.get_by_value("1 vulnerable · 2 to update · 0 up to date");
    h.get_by_value("1.0.228");
    h.get_by_value("0.9.2");
    h.get_by_value("Requests leaks a header");
    h.get_by_value("fixed in 2.32.0");
    // The bill of materials, with the vulnerability found.
    h.get_by_label(&format!("{}  Export the SBOM", vyron_ui::icons::SAVE))
        .click();
    h.run();
    let bom: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("sbom.cdx.json")).unwrap()).unwrap();
    assert_eq!(bom["bomFormat"], "CycloneDX");
    let purls: Vec<&str> = bom["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["purl"].as_str().unwrap())
        .collect();
    assert_eq!(
        purls,
        [
            "pkg:cargo/rand@0.8.5",
            "pkg:cargo/serde@1.0.100",
            "pkg:pypi/requests@2.31.0"
        ]
    );
    assert_eq!(
        bom["vulnerabilities"][0]["affects"][0]["ref"],
        "pkg:pypi/requests@2.31.0"
    );
    // Only the vulnerable one.
    // The filter comes before the chip of the row.
    h.get_all_by_label("Vulnerable").next().unwrap().click();
    h.run();
    assert_eq!(
        h.state().understand.guardian.filter,
        vyron_ui::guardian::Filter::Vulnerable
    );
    assert!(h.query_by_label("serde").is_none());
    h.get_by_label("requests");
    // The name opens the manifest at its line.
    h.get_by_label("requests").click();
    h.run();
    settle(&mut h);
    assert!(!h.state().understand.guardian.open);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with("requirements.txt"));
}

#[test]
fn code_radar_gathers_the_notes_and_the_secrets_of_the_project() {
    let dir = temp("radar");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\n    // TODO: read the arguments\n    run(); // FIXME: too slow\n}\n",
    )
    .unwrap();
    // Built here, so that this file holds no real-looking token.
    let token = format!("ghp_{}", "Zq8Xw2Lm4N".repeat(4));
    std::fs::write(dir.join("config.toml"), format!("token = \"{token}\"\n")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::R);
    h.run_steps(2);
    settle(&mut h);
    h.run();
    let radar = h.state().understand.radar.radar.as_ref().expect("read");
    assert_eq!(radar.markers.len(), 2);
    h.get_by_label("Notes (2)");
    h.get_by_value(&native("src/main.rs"));
    h.get_by_label("read the arguments");
    h.get_by_label("too slow");
    // The secrets: only the start of the token is shown.
    h.get_by_label("Secrets (1)").click();
    h.run();
    h.get_by_value("GitHub token");
    h.get_by_value("ghp_Zq8X…");
    assert!(h.query_by_value(&token).is_none());
    h.get_by_value("Out of Git");
    // A click opens the line.
    h.get_by_label("config.toml:1").click();
    h.run();
    settle(&mut h);
    assert!(!h.state().understand.radar.open);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with("config.toml"));
}

#[test]
fn hotspots_draws_the_code_and_ranks_what_changes_most() {
    let dir = temp("hotspots");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args(["-c", "user.name=Ada", "-c", "user.email=ada@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
    };
    if git(&["init", "-q"]).is_none() {
        return; // No git here.
    }
    std::fs::write(dir.join("src/stable.rs"), "fn a() {}\n".repeat(40)).unwrap();
    std::fs::write(dir.join("src/busy.rs"), "fn b() {}\n".repeat(10)).unwrap();
    git(&["add", "-A"]).unwrap();
    git(&["commit", "-q", "-m", "First"]).unwrap();
    for i in 0..4 {
        std::fs::write(
            dir.join("src/busy.rs"),
            format!("fn b{i}() {{}}\n").repeat(10),
        )
        .unwrap();
        git(&["commit", "-q", "-am", "Again"]).unwrap();
    }
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowHotspots);
    h.run();
    settle(&mut h);
    h.run();
    let data = h.state().understand.hotspots.data.as_ref().expect("read");
    assert_eq!(data.files.len(), 2);
    h.get_by_value("2 code files · 50 lines");
    h.get_by_value("Look here first");
    // The busy file first, then the stable one.
    h.get_by_value("10 lines · commits: 5 · src");
    h.get_by_value("40 lines · commits: 1 · src");
    // Another period reads again.
    h.get_by_label("30 days").click();
    h.run();
    settle(&mut h);
    assert_eq!(h.state().understand.hotspots.days, 30);
    // A click opens the file.
    h.get_by_label("busy.rs").click();
    h.run();
    settle(&mut h);
    assert!(!h.state().understand.hotspots.open);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with("busy.rs"));
}

#[test]
fn the_health_of_the_project_says_what_to_do_first() {
    let dir = temp("health");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    // Built here, so that this file holds no real-looking token.
    let token = format!("ghp_{}", "Zq8Xw2Lm4N".repeat(4));
    std::fs::write(dir.join("config.toml"), format!("token = \"{token}\"\n")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    // The welcome screen of the project reads it, and says what comes first.
    h.run();
    settle(&mut h);
    h.run();
    assert!(
        h.state().understand.health.data.is_some(),
        "read on the welcome screen"
    );
    assert!(h.query_all_by_label_contains("Health of").count() >= 1);
    h.get_by_label("Secrets in the code: 1");
    // The whole of it: the grade, then the steps in order.
    h.get_by_label("See all").click();
    h.run();
    settle(&mut h);
    h.run();
    assert!(h.state().understand.health.open);
    let health = h.state().understand.health.data.as_ref().unwrap();
    // A secret (high) and tests never run (low).
    assert_eq!((health.score, health.grade()), (72, 'C'));
    h.get_by_label("72 / 100");
    // In the window, and on the welcome card behind it.
    assert_eq!(h.query_all_by_label("Do this first").count(), 2);
    h.get_by_label("Then");
    h.get_by_label("Tests never run in Test Radar");
    h.get_by_label("ghp_Zq8X…");
    assert!(h.query_by_label(&token).is_none());
    assert_eq!(h.query_all_by_label_contains("Open Code Radar").count(), 1);
    // A click opens the line of the secret.
    h.get_by_label("config.toml:1").click();
    h.run();
    settle(&mut h);
    assert!(!h.state().understand.health.open);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with("config.toml"));
    // From the palette, the tool of a step.
    h.state_mut().run(CommandId::ShowProjectHealth);
    h.run();
    h.get_by_label_contains("Open Test Radar").click();
    h.run();
    settle(&mut h);
    assert!(!h.state().understand.health.open);
}

/// A shop in Git, whose basket changed a lot in the last months: 13
/// commits of two people in 90 days, 480 lines; a third one wrote in it
/// long ago. False when there is no git here.
fn shop_with_a_past(dir: &std::path::Path) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let git = |args: &[&str], who: &str, ago: u64| {
        let date = format!("{} +0000", now - ago * 86_400);
        std::process::Command::new("git")
            .current_dir(dir)
            .args(["-c", &format!("user.name={who}")])
            .args([
                "-c",
                &format!("user.email={}@example.com", who.to_lowercase()),
            ])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !git(&["init", "-q"], "Nora", 0) {
        return false;
    }
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/shop.rs"), "fn shop() {}\n".repeat(200)).unwrap();
    let commit = |who: &str, ago: u64, lines: usize| {
        let text = format!("fn line_{ago}() {{}}\n").repeat(lines);
        std::fs::write(dir.join("src/cart.rs"), text).unwrap();
        assert!(git(&["add", "-A"], who, ago));
        assert!(git(&["commit", "-q", "-m", "Work on the basket"], who, ago));
    };
    commit("Ana", 200, 250);
    commit("Leo", 88, 280);
    for i in 0..12 {
        commit("Nora", 60 - i * 5, 300 + usize::try_from(i).unwrap() * 16);
    }
    std::fs::write(dir.join("src/cart.rs"), "fn line() {}\n".repeat(480)).unwrap();
    true
}

/// The day `ago` days before today: a score, and the basket as it was.
fn past_day(
    ago: i32,
    score: u8,
    basket: (usize, usize, usize),
) -> vyron_understand::health_days::Day {
    use vyron_understand::health::Kind;
    use vyron_understand::health_days::{Day, Spot, before, today};
    Day {
        day: before(today(), ago),
        score,
        steps: vec![(Kind::Flaky, 2), (Kind::Untested, 0)],
        spots: vec![Spot {
            file: "src/cart.rs".into(),
            commits: basket.0,
            lines: basket.1,
            authors: basket.2,
        }],
        worse: Vec::new(),
    }
}

/// The days kept of the project in this folder.
fn days_of(paths: &Paths, dir: &Path) -> vyron_understand::health_days::Days {
    let project = vyron_panel::fake::project_in(paths.state.parent().unwrap(), dir);
    let kept = paths.state.with_file_name("health");
    vyron_understand::health_days::Days::of_project(&kept, &project)
}

#[test]
fn the_health_keeps_its_days_draws_them_and_tells_the_hot_spot_getting_worse() {
    use egui_kittest::kittest::NodeT;
    use vyron_understand::health_days::today;
    let dir = std::fs::canonicalize(temp("health-days")).unwrap();
    if !shop_with_a_past(&dir) {
        return; // No git here.
    }
    let config = temp("health-days-config");
    let paths = Paths::under(&config, &config);
    let kept = days_of(&paths, &dir);
    // Open every five days for three months, but the last ones.
    for i in 0..15 {
        let ago = 85 - i * 5;
        let score = u8::try_from(60 + i).unwrap();
        let grown = usize::try_from(i).unwrap();
        kept.keep(&past_day(ago, score, (5 + grown / 3, 280 + grown, 3)))
            .unwrap();
    }
    let open = || {
        let options = Options {
            paths: Some(paths.clone()),
            ..Options::default()
        };
        let mut h = harness(options, vec![Some(dir.clone())]);
        h.state_mut().run(CommandId::OpenFolder);
        settle(&mut h);
        h.run();
        settle(&mut h);
        h.run();
        h
    };
    let said = |h: &Harness<'static, Workbench>| {
        let text = h.state().message().map(|m| m.text.clone());
        text.unwrap_or_default().contains("getting worse")
    };
    let mut h = open();
    // The welcome screen tells it, and a message, once.
    assert_eq!(
        h.query_all_by_label_contains("Hot spots getting worse: 1")
            .count(),
        1
    );
    assert!(said(&h), "{:?}", h.state().message());

    // The window: the curve, the change in a month, what is worse.
    h.state_mut().run(CommandId::ShowProjectHealth);
    h.run();
    let score = h.state().understand.health.data.as_ref().unwrap().score;
    let curve = h.get_by_label_contains("Score of 16 days");
    let words = curve.accesskit_node().label().unwrap_or_default();
    assert!(words.contains("60 out of 100"), "{words}");
    assert!(words.ends_with(&format!("{score} out of 100")), "{words}");
    let change = i32::from(score) - 71;
    assert!(change > 0);
    h.get_by_label_contains(&format!("+{change} since "));
    h.get_by_label("commits in 90 days: 8 → 13 · lines: 291 → 480 · authors still around: 3 → 2");
    // The day under the pointer, with what took its points.
    let rect = curve.rect();
    h.hover_at(egui::pos2(rect.left() + 21.0, rect.center().y));
    h.run_steps(8);
    h.get_by_label_contains("−10  Unstable tests: 2");
    // A click opens the file.
    h.get_all_by_label("src/cart.rs").next().unwrap().click();
    h.run();
    settle(&mut h);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with("cart.rs"));

    // The day is kept, once, and the next session does not say it again.
    let days = kept.read().unwrap();
    assert_eq!(days.len(), 16);
    let last = days.last().unwrap();
    assert_eq!((last.day, last.score), (today(), score));
    assert_eq!(last.worse, ["src/cart.rs"]);
    drop(h);
    let _ = std::fs::remove_file(&paths.state);
    let h = open();
    assert_eq!(h.state().understand.health.trend.worse.len(), 1);
    assert!(!said(&h));
    assert_eq!(kept.read().unwrap().len(), 16);
}

#[test]
fn a_hot_spot_getting_worse_is_not_told_in_another_project() {
    let dir = std::fs::canonicalize(temp("health-left")).unwrap();
    if !shop_with_a_past(&dir) {
        return; // No git here.
    }
    let other = std::fs::canonicalize(project()).unwrap();
    let config = temp("health-left-config");
    let paths = Paths::under(&config, &config);
    let kept = days_of(&paths, &dir);
    kept.keep(&past_day(35, 70, (8, 291, 3))).unwrap();
    let options = Options {
        paths: Some(paths),
        ..Options::default()
    };
    let folders = vec![Some(dir.clone()), Some(other), Some(dir)];
    let mut h = harness(options, folders);
    let told = |h: &Harness<'static, Workbench>| {
        let text = h.state().message().map(|m| m.text.clone());
        text.unwrap_or_default().contains("getting worse")
    };
    // The folder is listed, then its health is read.
    let finish = |h: &mut Harness<'static, Workbench>| {
        for _ in 0..3 {
            settle(h);
            h.run();
        }
    };
    // Its reading starts, and another project is opened when it is over
    // but not told yet.
    h.state_mut().run(CommandId::OpenFolder);
    h.state_mut().run(CommandId::ShowProjectHealth);
    h.state_mut().understand.health.open = false;
    let start = std::time::Instant::now();
    while kept.read().unwrap().len() < 2 && start.elapsed().as_secs() < 20 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(kept.read().unwrap()[1].worse, [""; 0], "not told yet");
    assert!(h.state().understand.health.reading());
    h.state_mut().run(CommandId::OpenFolder);
    assert!(!h.state().understand.health.reading());
    finish(&mut h);
    assert!(!told(&h), "{:?}", h.state().message());
    // Told when the project is back.
    h.state_mut().run(CommandId::OpenFolder);
    finish(&mut h);
    assert!(told(&h), "{:?}", h.state().message());
    assert_eq!(kept.read().unwrap()[1].worse, ["src/cart.rs"]);
}

#[test]
fn the_same_folder_opened_again_while_its_health_is_read_is_read_anew() {
    let dir = std::fs::canonicalize(project()).unwrap();
    let folders = vec![Some(dir.clone()), Some(dir)];
    let mut h = harness(Options::default(), folders);
    h.state_mut().run(CommandId::OpenFolder);
    h.state_mut().run(CommandId::ShowProjectHealth);
    h.state_mut().understand.health.open = false;
    assert!(h.state().understand.health.reading());
    h.state_mut().run(CommandId::OpenFolder);
    assert!(!h.state().understand.health.reading());
    // Shown by the welcome screen.
    for _ in 0..3 {
        settle(&mut h);
        h.run();
    }
    assert!(h.state().understand.health.data.is_some());
}

#[test]
fn the_health_of_the_day_is_kept_without_being_shown_but_not_without_git() {
    let dir = std::fs::canonicalize(project()).unwrap();
    let config = temp("health-quiet-config");
    let paths = Paths::under(&config, &config);
    let kept = days_of(&paths, &dir);
    let open = |trust_folders| {
        let options = Options {
            paths: Some(paths.clone()),
            trust_folders,
            folder: Some(dir.clone()),
            files: vec![dir.join("src/main.rs")],
            ..Options::default()
        };
        // A second a frame: more than half a minute goes by.
        let mut h = harness_stepped(options, vec![], 1.0);
        settle(&mut h);
        for _ in 0..40 {
            h.run_steps(1);
        }
        let start = std::time::Instant::now();
        while h.state().understand.health.reading() && start.elapsed().as_secs() < 20 {
            settle(&mut h);
        }
        h
    };
    // Not trusted: read by nobody, and nothing is kept.
    let mut h = open(true);
    assert!(h.state().is_restricted());
    assert_eq!(kept.read().unwrap(), []);
    // Even asked for: without Git the score is not the real one.
    h.state_mut().run(CommandId::ShowProjectHealth);
    settle(&mut h);
    h.run();
    assert!(h.state().understand.health.data.is_some());
    assert!(
        h.query_all_by_label("Read without Git while the folder is not trusted: a partial grade.")
            .count()
            > 0
    );
    assert_eq!(kept.read().unwrap(), []);
    drop(h);
    let _ = std::fs::remove_file(&paths.state);

    let mut h = open(false);
    assert!(h.state().active_document().is_some(), "opened on a file");
    let days = kept.read().unwrap();
    assert_eq!(days.len(), 1, "read aside");
    // With a single day, no curve yet: the window says when it begins.
    h.state_mut().run(CommandId::ShowProjectHealth);
    h.run();
    h.get_by_label_contains("the curve begins with the second one");
    assert_eq!(h.query_all_by_label_contains("Score of").count(), 0);
}

/// The search of Project Graph: another field, under it, takes a question.
fn search_of_the_graph<'h>(h: &'h Harness<'_, Workbench>) -> egui_kittest::Node<'h> {
    h.get_by(|n| n.placeholder() == Some(Locale::En.strings().pg_search))
}

#[test]
fn a_long_cycle_stays_in_the_window_of_the_graph() {
    let dir = temp("graph-long-cycle");
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..30 {
        let next = (i + 1) % 30;
        let text = format!("import {{ v }} from './step{next}.js';\nexport const v = {i};\n");
        std::fs::write(dir.join(format!("step{i}.js")), text).unwrap();
    }
    let mut h = harness(Options::default(), vec![Some(dir)]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::P);
    h.run();
    settle(&mut h);
    h.run();
    h.get_by_value("Cycles (1)");
    let screen = h.ctx.content_rect();
    for i in 0..30 {
        // In the explorer too, behind.
        for file in h.get_all_by_label(&format!("step{i}.js")) {
            let rect = file.rect();
            assert!(rect.right() < screen.right(), "step{i}.js: {rect:?}");
        }
    }
    let search = search_of_the_graph(&h).rect();
    assert!(
        search.width() < 320.0,
        "the column is not pushed: {search:?}"
    );
}

#[test]
fn project_graph_links_the_files_and_finds_the_cycles() {
    let dir = temp("graph");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    for (file, text) in [
        (
            "src/app.js",
            "import { a } from './a.js';\nimport { b } from './b.js';\n",
        ),
        (
            "src/a.js",
            "import { b } from './b.js';\nexport const a = 1;\n",
        ),
        (
            "src/b.js",
            "import { a } from './a.js';\nexport const b = 2;\n",
        ),
        ("src/lone.js", "export const c = 3;\n"),
    ] {
        std::fs::write(dir.join(file), text).unwrap();
    }
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::P);
    h.run();
    settle(&mut h);
    h.run();
    let layout = h
        .state()
        .understand
        .project_graph
        .layout
        .as_ref()
        .expect("read");
    assert_eq!(layout.graph.nodes.len(), 4);
    assert_eq!(layout.graph.edges.len(), 4);
    h.get_by_value("4 files · 4 links");
    // a.js and b.js use each other.
    h.get_by_value("Cycles (1)");
    h.get_by_label("a.js");
    // The search picks a file: what it uses, what uses it.
    search_of_the_graph(&h).focus();
    h.run();
    h.event(Event::Text("app".into()));
    h.run();
    h.run();
    h.get_by_value(&native("src/app.js"));
    h.get_by_value("Uses (2)");
    h.get_by_value("Used by (0)");
    // By folder: one folder, no link.
    h.get_by_label("Folders").click();
    h.run();
    h.run();
    assert_eq!(
        h.state()
            .understand
            .project_graph
            .layout
            .as_ref()
            .unwrap()
            .graph
            .nodes
            .len(),
        1
    );
    h.get_by_label("Files").click();
    h.run();
    h.run();
    // Another search; Open opens the file.
    h.state_mut().understand.project_graph.search.clear();
    h.run();
    search_of_the_graph(&h).focus();
    h.event(Event::Text("lone".into()));
    h.run();
    h.run();
    h.get_by_label("Open").click();
    h.run();
    settle(&mut h);
    assert!(!h.state().understand.project_graph.open);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with("lone.js"));
}

#[test]
fn project_memory_keeps_notes_pinned_to_lines_that_move() {
    let dir = temp("memory");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join(".vyron")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {\n    start();\n}\n").unwrap();
    // Written by someone else: the line moved since.
    std::fs::write(
        dir.join(".vyron/memory.json"),
        r#"{"version":1,"entries":[
            {"id":1,"kind":"decision","title":"Start before the window","body":"The window needs the engine.","pin":{"file":"src/main.rs","line":1,"code":"start();"},"author":"Ada","time":1700000000},
            {"id":2,"kind":"warning","title":"Never block the interface"}
        ]}"#,
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let main = std::fs::canonicalize(dir.join("src/main.rs")).unwrap();
    h.state_mut().open_path(main.clone());
    settle(&mut h);
    h.run();
    // The entry is found at its line, shown at its end.
    let pins = &h.state().active_document().unwrap().pins.marks;
    assert_eq!(pins.len(), 1);
    assert_eq!(pins[0].line, 1);
    h.get_by_label("Start before the window");
    // The assistant is told about it, the warnings first.
    let brief = h.state().understand.memory.memory.brief(6000);
    assert!(
        brief.find("Warning: Never block").unwrap()
            < brief.find("Decision: Start before the window").unwrap()
    );

    // A new note, pinned to the line of the caret.
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_caret(0, false);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::K);
    h.run();
    h.run();
    assert!(h.state().understand.memory.open);
    h.get_by_value("Pinned to src/main.rs:1");
    h.event(Event::Text("Keep main small".into()));
    h.run();
    h.get_by_label("Save").click();
    h.run();
    h.run();
    let text = std::fs::read_to_string(dir.join(".vyron/memory.json")).unwrap();
    assert!(text.contains("\"title\": \"Keep main small\""), "{text}");
    assert!(text.contains("\"code\": \"fn main() {\""), "{text}");
    // The search keeps what matches.
    h.get_by_value("3 entries · in .vyron/memory.json");
    h.state_mut().understand.memory.search = "engine".into();
    h.run();
    // In the window and at the end of its line; the other one only at
    // the end of its line.
    assert_eq!(h.get_all_by_label("Start before the window").count(), 2);
    assert_eq!(h.get_all_by_label("Keep main small").count(), 1);
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().understand.memory.open);

    // Lines come above: the pins follow, and are written where they are
    // once the file is saved.
    {
        let doc = h.state_mut().active_document_mut().unwrap();
        doc.buffer.set_caret(0, false);
        doc.buffer.insert("// The program.\n\n");
    }
    h.run();
    let lines: Vec<usize> = h
        .state()
        .active_document()
        .unwrap()
        .pins
        .marks
        .iter()
        .map(|m| m.line)
        .collect();
    assert_eq!(lines, [2, 3]);
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    h.run();
    let m = vyron_understand::memory::Memory::load(&dir).unwrap();
    let line_of = |id: u64| m.get(id).unwrap().pin.as_ref().unwrap().line;
    assert_eq!(line_of(1), 4);
    let note = m
        .entries
        .iter()
        .find(|e| e.title == "Keep main small")
        .unwrap();
    assert_eq!(line_of(note.id), 3);

    // Changed elsewhere (a pull): read again.
    std::fs::write(
        dir.join(".vyron/memory.json"),
        r#"{"entries":[{"id":9,"title":"Only this one"}]}"#,
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2100));
    h.run();
    assert_eq!(h.state().understand.memory.memory.entries.len(), 1);
    assert!(h.state().active_document().unwrap().pins.marks.is_empty());
}

#[test]
fn project_memory_keeps_what_a_pull_brings_at_the_same_moment() {
    let dir = temp("memory-pull");
    std::fs::create_dir_all(dir.join(".vyron")).unwrap();
    std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    let file = dir.join(".vyron/memory.json");
    let pinned = r#"{"id":1,"title":"Two","pin":{"file":"a.txt","line":2,"code":"two"}}"#;
    std::fs::write(&file, format!(r#"{{"entries":[{pinned}]}}"#)).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let text = std::fs::canonicalize(dir.join("a.txt")).unwrap();
    h.state_mut().open_path(text);
    settle(&mut h);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.set_caret(0, false);
    doc.buffer.insert("zero\n");
    h.run();
    // Someone else's entry comes, and the file is saved before it is read.
    let theirs = r#"{"id":2,"title":"Theirs"}"#;
    std::fs::write(&file, format!(r#"{{"entries":[{pinned},{theirs}]}}"#)).unwrap();
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    let memory = vyron_understand::memory::Memory::load(&dir).unwrap();
    assert_eq!(memory.get(1).unwrap().pin.as_ref().unwrap().line, 3);
    assert_eq!(memory.get(2).expect("kept").title, "Theirs");
    // It is in the window too.
    let shown = &h.state().understand.memory.memory;
    assert_eq!(*shown, memory);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn visual_pipeline_draws_the_jobs_of_the_ci_and_what_they_wait_for() {
    let dir = temp("pipeline");
    std::fs::create_dir_all(dir.join(".github/workflows")).unwrap();
    std::fs::write(
        dir.join(".github/workflows/ci.yml"),
        "name: CI\non: [push]\njobs:\n  test:\n    name: Tests\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      - name: Unit tests\n        run: cargo test\n  build:\n    needs: test\n    runs-on: ${{ matrix.os }}\n    strategy:\n      matrix:\n        os: [ubuntu-latest, macos-latest]\n    steps:\n      - run: cargo build\n",
    )
    .unwrap();
    std::fs::write(dir.join(".gitlab-ci.yml"), "deploy:\n  script: [./go]\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowPipeline);
    h.run();
    h.run();
    h.get_by_value("2 workflows · 3 jobs");
    h.get_by_value("push");
    // A job: its steps, what it waits for, where it runs.
    h.get_by_label("build").click();
    h.run();
    h.run();
    h.get_by_value("2 runs (matrix)");
    h.get_by_value("‹matrix.os›");
    h.get_by_value("Steps (1)");
    h.get_by_value("Tests").click();
    h.run();
    h.run();
    h.get_by_value("Unit tests");
    h.get_by_value("actions/checkout@v4");
    // The other workflow.
    h.get_by_label("\u{EC6F} GitLab CI").click();
    h.run();
    h.get_by_label("deploy");
    // Open in the file: at the line of the job.
    h.get_by_label("deploy").click();
    h.run();
    h.get_by_label("Open in the file").click();
    h.run();
    settle(&mut h);
    assert!(!h.state().understand.pipeline.open);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with(".gitlab-ci.yml"));
}

#[test]
fn visual_pipeline_shows_how_the_last_run_went() {
    use vyron_forge::runs::{Run, RunJob, State};
    use vyron_panel::servers::Server;
    let dir = temp("pipeline-run");
    std::fs::create_dir_all(dir.join(".github/workflows")).unwrap();
    std::fs::write(
        dir.join(".github/workflows/ci.yml"),
        "jobs:\n  test:\n    name: Tests\n    steps: []\n  build:\n    name: Build ${{ matrix.os }}\n    needs: test\n    steps: []\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowPipeline);
    h.run();
    // As if read on GitHub.
    let job = |name: &str, state, seconds| RunJob {
        id: 0,
        name: name.into(),
        state,
        page: None,
        seconds,
    };
    let run = Run {
        id: 1,
        number: 7,
        state: State::Failure,
        page: None,
        branch: "main".into(),
        sha: "0123456789".into(),
        event: "push".into(),
        started: 0,
        jobs: vec![
            job("Tests", State::Success, Some(150)),
            job("Build ubuntu", State::Success, Some(60)),
            job("Build macos", State::Failure, Some(90)),
        ],
    };
    {
        let follow = &mut h.state_mut().understand.pipeline.follow;
        follow.server = Some(Server {
            kind: Some(vyron_forge::Kind::GitHub),
            address: vyron_forge::Address::parse("https://github.com").unwrap(),
            path: "acme/app".into(),
            login: None,
            token: std::sync::Arc::new(|| Ok(None)),
        });
        follow.read.insert(
            std::path::PathBuf::from(".github/workflows/ci.yml"),
            vyron_ui::pipeline::follow::Read::now(vec![run]),
        );
    }
    h.run();
    h.run();
    h.get_by_value("failed");
    h.get_by_value("0123456");
    // The build of the matrix: the failed run counts.
    h.get_by_label("Build ${{ matrix.os }}").click();
    h.run();
    h.run();
    h.get_by_value("Last run");
    h.get_by_value("Build macos");
    h.get_by_value("1m 30s");
}

#[test]
fn regex_lab_tries_explains_and_hands_a_pattern_to_the_search() {
    let dir = temp("regex-lab");
    std::fs::write(
        dir.join("dates.txt"),
        "Released 2024-01-15.\nFixed 2026-12-06.\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let file = std::fs::canonicalize(dir.join("dates.txt")).unwrap();
    h.state_mut().open_path(file);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowRegexLab);
    h.run();
    h.run();
    // The open file is the text to try; the field of the pattern has the
    // keyboard.
    assert!(h.state().everyday.regex_lab.open);
    assert!(
        h.state()
            .everyday
            .regex_lab
            .text
            .starts_with("Released 2024")
    );
    h.event(Event::Text(r"(?P<year>\d{4})-(\d\d)-(\d\d)".into()));
    h.run();
    h.run();
    assert_eq!(
        h.state().everyday.regex_lab.pattern,
        r"(?P<year>\d{4})-(\d\d)-(\d\d)"
    );
    h.get_by_value("2 matches");
    h.get_by_value("2026-12-06");
    assert_eq!(h.get_all_by_value("Group 1 «year»").count(), 2);
    h.get_by_value("line 2, column 7");
    // The replacement, as it would be.
    h.state_mut().everyday.regex_lab.replace = "$3/$2/${year}".into();
    h.run();
    h.get_by_value("After replacement");
    h.get_by_value("Released 15/01/2024.\nFixed 06/12/2026.\n");
    // Piece by piece.
    h.get_by_label("Explanation").click();
    h.run();
    h.get_by_value("capture group 1 “year”:");
    h.get_by_value("exactly 4 times:");
    assert_eq!(h.get_all_by_value("a digit").count(), 5);
    // In code.
    h.get_by_label("Code").click();
    h.run();
    h.get_by_value(r#"re.compile(r"(?P<year>\d{4})-(\d\d)-(\d\d)")"#);
    // Not a pattern: why.
    h.state_mut().everyday.regex_lab.pattern = "(unclosed".into();
    h.run();
    assert!(matches!(h.state().everyday.regex_lab.trial(), Some(Err(_))));
    // To the search of the file, with its flags.
    h.state_mut().everyday.regex_lab.pattern = r"^fixed \d+".into();
    h.state_mut().everyday.regex_lab.flags.multi_line = true;
    h.state_mut().everyday.regex_lab.flags.ignore_case = true;
    h.run();
    h.get_by_value("1 match");
    h.get_by_label("\u{EA6D}  Find in the File").click();
    h.run();
    assert!(!h.state().everyday.regex_lab.open);
    let find = h.state().find_bar().expect("the search bar is open");
    assert_eq!(find.query, r"(?m)^fixed \d+");
    assert!(find.regex && !find.case_sensitive);
}

#[test]
fn http_client_sends_the_request_it_depends_on_first() {
    let (port, seen) = http_server(2, |head, body| {
        if head.starts_with("POST /login") {
            assert_eq!(body, "{\"user\": \"ada\"}");
            r#"{"token":"abc"}"#.into()
        } else {
            let auth = head
                .lines()
                .find(|l| l.to_ascii_lowercase().starts_with("authorization"))
                .unwrap_or("")
                .to_owned();
            format!(r#"{{"name":"Ada","seen":"{}"}}"#, auth.trim())
        }
    });
    let dir = temp("http-client");
    std::fs::write(
        dir.join("http-client.env.json"),
        format!(r#"{{"local": {{"host": "127.0.0.1:{port}"}}}}"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("api.http"),
        "### Log in\n# @name login\nPOST http://{{host}}/login\nContent-Type: application/json\n\n{\"user\": \"ada\"}\n\n### Me\nGET http://{{host}}/me\nAuthorization: Bearer {{login.response.body.$.token}}\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let file = std::fs::canonicalize(dir.join("api.http")).unwrap();
    h.state_mut().open_path(file);
    settle(&mut h);
    h.run();
    // A pill to send each request.
    assert_eq!(h.get_all_by_label("Send").count(), 2);
    // The second one, at the caret: it needs the token of the first.
    {
        let doc = h.state_mut().active_document_mut().unwrap();
        assert_eq!(doc.language, vyron_core::Language::Http);
        let at = doc.buffer.rope().line_to_char(9);
        doc.buffer.set_caret(at, false);
    }
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Enter);
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(10) {
        h.run();
        let http = &h.state().running.http;
        if http.history.len() == 2 && !http.sending() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    let seen = seen.join().unwrap();
    assert!(seen[0].starts_with("POST /login"), "{seen:?}");
    assert!(seen[1].starts_with("GET /me"), "{seen:?}");
    let http = &h.state().running.http;
    assert_eq!(http.env.as_deref(), Some("local"));
    assert_eq!(http.history[0].name.as_deref(), Some("login"));
    let me = http.history[1].result.as_ref().unwrap().as_ref().unwrap();
    let auth = me.json().unwrap()["seen"]
        .as_str()
        .unwrap()
        .to_ascii_lowercase();
    assert_eq!(auth, "authorization: bearer abc");
    // The response, in the bottom panel.
    h.get_by_value("200 OK");
    h.get_by_label("Headers (3)");
    h.get_by_label("Open in a Tab").click();
    h.run();
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.language, vyron_core::Language::Json);
    assert!(doc.buffer.text().starts_with("{\n  \"name\": \"Ada\""));
}

#[test]
fn a_variable_of_the_system_is_shown_before_it_is_sent() {
    let Ok(home) = std::env::var("HOME") else {
        return;
    };
    let (port, seen) = http_server(1, |_, _| r#"{"ok":true}"#.to_owned());
    let dir = temp("http-system");
    std::fs::write(
        dir.join("api.http"),
        format!("GET http://127.0.0.1:{port}/me\nX-Home: {{{{$processEnv HOME}}}}\n"),
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let file = std::fs::canonicalize(dir.join("api.http")).unwrap();
    h.state_mut().open_path(file);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Enter);
    h.run();
    // Nothing went: the request is shown, the variable by its name.
    assert!(h.state().running.http.history.is_empty());
    let asking = h.state().running.http.asking.clone().unwrap();
    assert_eq!(asking.names, ["HOME"]);
    assert_eq!(asking.host, format!("127.0.0.1:{port}"));
    h.get_by_label_contains("variables of your system (HOME)");
    h.get_by_label("X-Home: ⟨HOME⟩");
    h.get_by_label("Send with these variables").click();
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(10) {
        h.run();
        let http = &h.state().running.http;
        if http.history.len() == 1 && !http.sending() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let seen = seen.join().unwrap();
    assert!(
        seen[0]
            .to_ascii_lowercase()
            .contains(&format!("x-home: {}", home.to_ascii_lowercase())),
        "{seen:?}"
    );
    // Allowed for that host until VYRON closes: nothing left to ask.
    assert!(h.state().running.http.asking.is_none());
}

/// A project with `api.http`, open, the caret on its last request, and the
/// environment `local`.
fn http_project(name: &str, port: u16, text: &str) -> (Harness<'static, Workbench>, PathBuf) {
    let dir = temp(name);
    let env = format!(r#"{{"local": {{"host": "127.0.0.1:{port}"}}}}"#);
    std::fs::write(dir.join("http-client.env.json"), env).unwrap();
    std::fs::write(dir.join("api.http"), text).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let file = std::fs::canonicalize(dir.join("api.http")).unwrap();
    h.state_mut().open_path(file);
    settle(&mut h);
    let doc = h.state_mut().active_document_mut().unwrap();
    let at = text.rfind("GET").unwrap();
    doc.buffer.set_caret(at, false);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Enter);
    h.run();
    (h, dir)
}

/// The window at its usual size, both sidebars open: the buttons of a response
/// leave its tabs in sight, and a long address leaves its status there.
#[test]
fn the_buttons_of_a_response_cover_nothing() {
    let (port, seen) = http_server(1, |_, _| r#"{"ok":true}"#.to_owned());
    let long = "shelf=".to_owned() + &"abcdefgh".repeat(30);
    let text = format!("GET http://127.0.0.1:{port}/me?{long}\n");
    let (mut h, dir) = http_project("http-row", port, &text);
    let start = std::time::Instant::now();
    while h.state().running.http.history.is_empty() || h.state().running.http.sending() {
        assert!(start.elapsed().as_secs() < 10, "no answer");
        h.run();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    seen.join().unwrap();
    for locale in [Locale::Fr, Locale::En, Locale::Es] {
        h.state_mut().change_settings(|s| {
            s.appearance.locale = Some(locale);
            s.layout.left_sidebar = true;
            s.layout.right_sidebar = true;
        });
        settle(&mut h);
        let t = locale.strings();
        let copy = format!("  {}", t.hc_copy_body);
        let mut row = vec![("200", h.get_by_value("200 OK").rect())];
        for label in [
            t.hc_body,
            t.hc_request,
            t.hc_open,
            &copy,
            t.hc_copy_curl,
            t.hc_resend,
        ] {
            let of_row = |n: &egui_kittest::Node<'_>| n.rect().top() > row[0].1.top() - 1.0;
            let found = h.get_all_by_label_contains(label);
            let found = found.filter(of_row).map(|n| n.rect()).next();
            row.push((label, found.expect(label)));
        }
        // The panel ends where the right sidebar begins.
        let end = h.get_by_label(t.outline).rect().left();
        for (i, (a, first)) in row.iter().enumerate() {
            assert!(first.right() <= end, "{locale:?}: {a} is out of sight");
            for (b, second) in &row[i + 1..] {
                let apart = !first.shrink(1.0).intersects(second.shrink(1.0));
                assert!(apart, "{locale:?}: {a} and {b}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// What was shown is what goes: neither the request that took its place in the
/// file, nor another address of the environment.
#[test]
fn a_request_that_changed_since_it_was_shown_is_not_sent() {
    let text = "GET http://{{host}}/me\nX-Path: {{$processEnv PATH}}\n";
    // Nothing is sent at all: any port would do.
    let (mut h, dir) = http_project("http-shown", 9, text);
    let said = h.state().strings().ai_edit_changed;
    let refused = |h: &mut Harness<'static, Workbench>| {
        h.get_by_label("Send with these variables").click();
        h.run();
        let http = &h.state().running.http;
        assert!(http.history.is_empty(), "{:?}", http.history);
        assert_eq!(http.note, Some((said.to_owned(), true)));
        // Asked for again, it is shown again: nothing was allowed.
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Enter);
        h.run();
        assert!(h.state().running.http.asking.is_some());
    };
    let doc = h.state_mut().active_document_mut().unwrap();
    let above = "DELETE http://{{host}}/all\nX-Path: {{$processEnv PATH}}\n\n###\n";
    doc.buffer.apply_edits(&[(0..0, above.into())]);
    doc.buffer.set_caret(0, false);
    refused(&mut h);
    let env = r#"{"local": {"host": "127.0.0.1:10"}}"#;
    std::fs::write(dir.join("http-client.env.json"), env).unwrap();
    refused(&mut h);
}

/// The request that waited for the login is no longer at its line.
#[test]
fn a_request_that_waits_is_given_up_when_its_file_changes() {
    let (go, held) = std::sync::mpsc::channel::<()>();
    let held = std::sync::Mutex::new(held);
    let (port, seen) = http_server(1, move |_, _| {
        let _ = held.lock().unwrap().recv();
        r#"{"token":"abc"}"#.into()
    });
    let text = "# @name login\nPOST http://{{host}}/login\n\n###\nGET http://{{host}}/me\nX-Token: {{login.response.body.$.token}}\n";
    let (mut h, _) = http_project("http-waits", port, text);
    assert!(h.state().running.http.sending());
    let doc = h.state_mut().active_document_mut().unwrap();
    let at = text.find("GET").unwrap();
    let above = "DELETE http://{{host}}/all\n\n###\n";
    doc.buffer.apply_edits(&[(at..at, above.into())]);
    go.send(()).unwrap();
    let start = std::time::Instant::now();
    while h.state().running.http.sending() {
        assert!(start.elapsed().as_secs() < 20, "never answered");
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.run();
    }
    h.run();
    let http = &h.state().running.http;
    assert_eq!(http.history.len(), 1, "{:?}", http.history);
    let result = &http.history[0].result;
    assert!(matches!(result, Some(Ok(_))), "{result:?}");
    let said = h.state().strings().ai_edit_changed;
    assert_eq!(http.note, Some((said.to_owned(), true)));
    assert!(seen.join().unwrap()[0].starts_with("POST /login"));
}

/// A private file, or one that is not in the project, goes once the person
/// said yes: for that file and that host, until the project is left. Nothing
/// of it is on the screen before.
#[test]
fn a_file_of_the_person_is_asked_about_before_it_is_sent() {
    let (got, came) = std::sync::mpsc::channel();
    let got = std::sync::Mutex::new(got);
    let (port, seen) = http_server(3, move |_, body| {
        got.lock().unwrap().send(body.to_owned()).unwrap();
        "{}".into()
    });
    let place = temp("http-files");
    let dir = place.join("shop");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(place.join("notes.txt"), "of nora").unwrap();
    std::fs::write(dir.join(".env"), "OWNER=nora").unwrap();
    std::fs::write(dir.join("cart.json"), "[]").unwrap();
    let id = "X-Id: {{$guid}}";
    let send = |file: &str| format!("POST http://127.0.0.1:{port}/x\n{id}\n\n< {file}\n");
    let text = [send("./.env"), send("../notes.txt"), send("./cart.json")].join("\n###\n");
    std::fs::write(dir.join("api.http"), &text).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let file = std::fs::canonicalize(dir.join("api.http")).unwrap();
    h.state_mut().open_path(file);
    settle(&mut h);
    let ask = |h: &mut Harness<'static, Workbench>, file: &str| {
        let doc = h.state_mut().active_document_mut().unwrap();
        doc.buffer.set_caret(text.find(file).unwrap(), false);
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Enter);
        h.run();
    };
    let sent = |h: &mut Harness<'static, Workbench>, body: &str| {
        let wait = std::time::Duration::from_secs(20);
        assert_eq!(came.recv_timeout(wait).as_deref(), Ok(body));
        let start = std::time::Instant::now();
        while h.state().running.http.sending() {
            assert!(start.elapsed() < wait, "never answered");
            h.run();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        h.run();
    };
    let nothing = |h: &Harness<'static, Workbench>| {
        assert!(h.state().running.http.history.is_empty());
        assert!(h.query_by_label_contains("nora").is_none());
    };
    ask(&mut h, "< ./.env");
    nothing(&h);
    h.get_by_label_contains("sends the private file .env to 127.0.0.1");
    // A no sends nothing, and it is asked again the next time.
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().running.http.asking.is_none());
    ask(&mut h, "< ../notes.txt");
    nothing(&h);
    h.get_by_label_contains("This file is not in the project");
    h.get_by_label_contains("notes.txt to 127.0.0.1");
    h.get_by_label("Send with this file").click();
    h.run();
    sent(&mut h, "of nora");
    // The yes was for that file: not for the private one, but still for it.
    ask(&mut h, "< ./.env");
    assert!(h.state().running.http.asking.is_some());
    h.get_by_label("Cancel").click();
    h.run();
    ask(&mut h, "< ../notes.txt");
    assert!(h.state().running.http.asking.is_none());
    sent(&mut h, "of nora");
    // A file of the project goes at once.
    ask(&mut h, "< ./cart.json");
    assert!(h.state().running.http.asking.is_none());
    sent(&mut h, "[]");
    seen.join().unwrap();
    drop(h);
    let _ = std::fs::remove_dir_all(place);
}

/// The login failed: nothing says any more that it goes first.
#[test]
fn a_request_whose_login_fails_is_given_up() {
    let text = "# @name login\nPOST http://{{host}}/login\n\n###\nGET http://{{host}}/me\nX-Token: {{login.response.body.$.token}}\n";
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let (mut h, _) = http_project("http-login-fails", port, text);
    let start = std::time::Instant::now();
    while h.state().running.http.sending() {
        assert!(start.elapsed().as_secs() < 20, "never answered");
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.run();
    }
    h.run();
    let http = &h.state().running.http;
    assert_eq!(http.history.len(), 1, "{:?}", http.history);
    assert!(matches!(http.history[0].result, Some(Err(_))));
    assert_eq!(http.note, None);
}

#[test]
fn code_tours_walk_through_the_code_and_record_new_steps() {
    let dir = temp("code-tours");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join(".tours")).unwrap();
    std::fs::write(
        dir.join(".tours/intro.tour"),
        r#"{"title": "Intro", "steps": [
            {"file": "src/main.rs", "line": 2, "title": "The engine", "description": "The **engine** starts.", "pattern": "^\\s*start\\(\\);"},
            {"directory": "src", "title": "All the code", "description": "Here."},
            {"file": "src/main.rs", "line": 2, "title": "The loop", "description": "Then it runs."}
        ]}"#,
    )
    .unwrap();
    // A line came above the first step since the tour was written.
    std::fs::write(
        dir.join("src/main.rs"),
        "// The program.\nfn main() {\n    start();\n    run();\n}\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowTours);
    h.run();
    h.get_by_value("1 tour · in .tours/");
    h.get_by_value("3 steps");
    h.get_by_label("\u{EB2C}  Start").click();
    h.run();
    settle(&mut h);
    h.run();
    let selected = |h: &Harness<'static, Workbench>| {
        h.state()
            .active_document()
            .map(|d| d.buffer.selected_text())
            .unwrap_or_default()
    };
    // Found again by its text.
    assert_eq!(selected(&h), "    start();");
    h.get_by_value("The engine");
    h.get_by_value("1 / 3");
    h.get_by_label("Next  →").click();
    h.run();
    h.get_by_value("All the code");
    h.get_by_label("Next  →").click();
    h.run();
    settle(&mut h);
    h.run();
    h.get_by_value("3 / 3");
    // No pattern: where it was.
    assert_eq!(selected(&h), "fn main() {");
    h.get_by_label("Finish").click();
    h.run();
    assert!(h.state().project.tours.playing.is_none());

    // A new tour, recorded from the editor.
    h.state_mut().run(CommandId::ShowTours);
    h.run();
    h.state_mut().project.tours.new_title = "Getting started".into();
    h.run();
    h.get_by_label("\u{EA60}  Create and Record").click();
    h.run();
    assert!(dir.join(".tours/getting-started.tour").is_file());
    h.get_by_value("Recording “Getting started” · 0 steps");
    {
        let doc = h.state_mut().active_document_mut().unwrap();
        let at = doc.buffer.rope().line_to_char(3);
        doc.buffer.set_caret(at + 4, false);
    }
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::J);
    h.run();
    h.run();
    h.get_by_value("Getting started · src/main.rs:4");
    h.event(Event::Text("The loop".into()));
    h.run();
    h.get_by_label("Save Step").click();
    h.run();
    let text = std::fs::read_to_string(dir.join(".tours/getting-started.tour")).unwrap();
    assert!(text.contains("\"title\": \"The loop\""), "{text}");
    assert!(text.contains("\"file\": \"src/main.rs\""), "{text}");
    assert!(text.contains("\"line\": 4"), "{text}");
    assert!(text.contains(r#""pattern": "^\\s*run\\(\\);""#), "{text}");
    h.get_by_value("Recording “Getting started” · 1 step");
}

#[test]
fn the_observatory_measures_a_command_and_compares_its_runs() {
    let dir = temp("observatory");
    std::fs::create_dir_all(dir.join(".vyron")).unwrap();
    std::fs::write(
        dir.join(".vyron/tasks.toml"),
        "[[task]]\nname = \"greet\"\ncommand = \"echo observed\"\ngroup = \"build\"\n\n\
         [[task]]\nname = \"fail\"\ncommand = \"echo broken && exit 4\"\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::E);
    h.run();
    // The build task of the project is the command to observe.
    assert!(h.state().understand.observatory.open);
    assert_eq!(h.state().understand.observatory.command, "echo observed");
    h.get_by_value("Project tasks");
    h.get_by_value("greet");
    let wait = |h: &mut Harness<'static, Workbench>, runs: usize| {
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(15) {
            h.run();
            let o = &h.state().understand.observatory;
            if o.runs.len() == runs && !o.running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        h.run();
    };
    h.get_by_label_contains("Observe").click();
    wait(&mut h, 1);
    {
        let o = &h.state().understand.observatory;
        let run = &o.runs[0];
        assert!(run.summary.ok(), "{:?}", run.summary);
        assert_eq!(
            run.output.iter().map(|l| l.trim()).collect::<Vec<_>>(),
            ["observed"]
        );
    }
    h.get_by_value("echo observed · succeeded");
    h.get_by_value("The costliest operations");
    h.get_by_value("Duration");
    h.get_by_value("Memory, peak");
    h.get_by_value("observed");
    // The other task: it fails, and the runs of the session are listed.
    h.get_by_value("fail").click();
    h.run();
    assert_eq!(
        h.state().understand.observatory.command,
        "echo broken && exit 4"
    );
    h.get_by_label_contains("Observe").click();
    wait(&mut h, 2);
    assert_eq!(
        h.state().understand.observatory.runs[1].summary.code,
        Some(4)
    );
    h.get_by_value("echo broken && exit 4 · failed (code 4)");
    h.get_by_value("Runs");
    // Back to the first run.
    h.get_by_label_contains("#1 echo observed").click();
    h.run();
    h.get_by_value("echo observed · succeeded");
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().understand.observatory.open);
    std::fs::remove_dir_all(&dir).ok();
}

/// What a run of the person wrote is shown at once, and its end is said, even
/// with its window closed.
#[test]
fn what_a_run_wrote_is_shown_and_its_end_is_said() {
    let dir = temp("run-over");
    std::fs::write(dir.join("notes.txt"), "a note\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.get_by_label("notes.txt");
    let said = |h: &Harness<'static, Workbench>| h.state().message().map(|m| m.text.clone());
    let over = |h: &mut Harness<'static, Workbench>, going: fn(&Workbench) -> bool| {
        let start = std::time::Instant::now();
        while going(h.state()) {
            assert!(start.elapsed().as_secs() < 30, "it never ended");
            std::thread::sleep(std::time::Duration::from_millis(20));
            h.run();
        }
        settle(h);
    };

    h.state_mut().run(CommandId::ShowObservatory);
    h.run();
    h.state_mut().understand.observatory.command = "echo a> measured.txt".into();
    h.run();
    h.get_by_label_contains("Observe").click();
    h.run();
    h.key_press(Key::Escape);
    h.run();
    over(&mut h, |w| w.understand.observatory.running());
    let text = said(&h).unwrap_or_default();
    assert!(text.starts_with("Done: echo a> measured.txt ("), "{text}");
    h.get_by_label("measured.txt");

    h.state_mut().run(CommandId::ShowTestRadar);
    h.run();
    h.state_mut().understand.test_radar.command = "echo a> tested.txt&& exit 3".into();
    h.run();
    h.get_by_label_contains("Run the tests").click();
    h.run();
    h.key_press(Key::Escape);
    h.run();
    over(&mut h, |w| w.understand.test_radar.running());
    let text = said(&h).unwrap_or_default();
    assert_eq!(
        text,
        "The tests ended in error (code 3): 0 passed, 0 failed."
    );
    h.get_by_label("tested.txt");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn build_flow_draws_the_build_and_its_critical_path() {
    // Not a Rust project: it says so.
    let plain = temp("build-flow-plain");
    let mut h = harness(Options::default(), vec![Some(plain.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::U);
    h.run();
    h.get_by_value("Build Flow reads the builds of Cargo: this folder has no Cargo.toml.");

    // A Rust project, built before: its last report opens.
    let dir = temp("build-flow");
    std::fs::write(dir.join("Cargo.toml"), "[workspace]\n").unwrap();
    let timings = dir.join("target/cargo-timings");
    std::fs::create_dir_all(&timings).unwrap();
    std::fs::write(
        timings.join("cargo-timing-20261206T120000Z.html"),
        r#"<table><tr><td>Profile:</td><td>dev</td></tr>
<tr><td>Max concurrency:</td><td>3 (jobs=4 ncpu=4)</td></tr>
<tr><td>rustc:</td><td>rustc 1.97.0</td></tr></table>
<script>
DURATION = 6;
const UNIT_DATA = [
  {"i": 0, "name": "app", "version": "0.1.0", "mode": "todo", "target": " app \"bin\"", "features": [], "start": 5.0, "duration": 1.0, "unblocked_units": [], "unblocked_rmeta_units": [], "sections": null},
  {"i": 1, "name": "geometry", "version": "0.1.0", "mode": "todo", "target": "", "features": [], "start": 0.1, "duration": 2.0, "unblocked_units": [], "unblocked_rmeta_units": [3], "sections": [["frontend", {"start": 0.0, "end": 0.5}], ["codegen", {"start": 0.5, "end": 2.0}]]},
  {"i": 2, "name": "parser", "version": "0.1.0", "mode": "todo", "target": "", "features": [], "start": 0.1, "duration": 1.0, "unblocked_units": [0], "unblocked_rmeta_units": [], "sections": null},
  {"i": 3, "name": "render", "version": "0.1.0", "mode": "todo", "target": "", "features": ["simd"], "start": 0.6, "duration": 4.4, "unblocked_units": [0], "unblocked_rmeta_units": [], "sections": [["frontend", {"start": 0.0, "end": 1.0}], ["codegen", {"start": 1.0, "end": 4.4}]]},
  {"i": 4, "name": "serde", "version": "1.0.0", "mode": "todo", "target": "", "features": [], "start": 0.0, "duration": 0.0, "unblocked_units": [], "unblocked_rmeta_units": [], "sections": null}
];
const CONCURRENCY_DATA = [{"t": 0.1, "active": 3, "waiting": 0, "inactive": 1}, {"t": 5.0, "active": 1, "waiting": 0, "inactive": 0}];
const CPU_USAGE = [];
</script>"#,
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowBuildFlow);
    h.run();
    let flow = &h.state().understand.build_flow;
    assert!(flow.open);
    let report = flow.report.as_ref().expect("the last report");
    assert_eq!(report.critical_path(), [1, 3, 0]);
    h.get_by_value("dev · rustc 1.97.0");
    h.get_by_value("Critical path");
    h.get_by_value("3 crates");
    // render is most of the build, on the critical path: split it.
    h.get_by_value(
        "render takes 73 % of the build, on the critical path (units depending on it: 1): splitting it into several crates would let its parts compile in parallel.",
    );
    // The slowest, and what one waited for.
    h.get_by_label("render").click();
    h.run();
    assert_eq!(h.state().understand.build_flow.selected, Some(3));
    h.get_by_value("Features: simd");
    h.get_by_value("The chain that leads to it (1):");
    h.get_by_label("↳ geometry").click();
    h.run();
    assert_eq!(h.state().understand.build_flow.selected, Some(1));
    // The up-to-date crates are hidden, unless asked for.
    assert!(!h.state().understand.build_flow.show_fresh);
    h.get_by_label("Up-to-date units").click();
    h.run();
    assert!(h.state().understand.build_flow.show_fresh);
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().understand.build_flow.open);
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&plain).ok();
}

#[test]
fn the_knowledge_map_tells_who_knows_what() {
    let dir = temp("knowledge");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let commit = |who: &str, date: &str, message: &str| {
        let out = std::process::Command::new("git")
            .current_dir(&dir)
            .args(["-c", &format!("user.name={who}")])
            .args([
                "-c",
                &format!("user.email={}@example.com", who.to_lowercase()),
            ])
            .args(["-c", "commit.gpgsign=false"])
            .args(["commit", "-qm", message])
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    };
    let add = || {
        let out = std::process::Command::new("git")
            .current_dir(&dir)
            .args(["add", "-A"])
            .output()
            .unwrap();
        assert!(out.status.success());
    };
    let init = std::process::Command::new("git")
        .current_dir(&dir)
        .args(["init", "-q", "-b", "main"])
        .output()
        .unwrap();
    assert!(init.status.success());
    // Bob wrote old.rs long ago, and left.
    std::fs::write(dir.join("src/old.rs"), "fn old() {}\n".repeat(40)).unwrap();
    add();
    commit("Bob", "2020-01-01T10:00:00", "Old");
    // Ada writes the rest, today.
    std::fs::write(dir.join("src/core.rs"), "fn core() {}\n".repeat(60)).unwrap();
    std::fs::write(dir.join("src/ui.rs"), "fn ui() {}\n".repeat(20)).unwrap();
    add();
    let now = chrono_now();
    commit("Ada", &now, "Core");
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&dir).unwrap();
    h.state_mut().open_path(root.join("src/core.rs"));
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::H);
    h.run();
    let start = std::time::Instant::now();
    while h.state().understand.knowledge.reading()
        && start.elapsed() < std::time::Duration::from_secs(10)
    {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    assert!(h.state().understand.knowledge.open);
    let data = h.state().understand.knowledge.data.clone().unwrap();
    assert!(data.in_git);
    let names: Vec<&str> = data.people.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Ada", "Bob"]);
    // Ada alone knows the most: if she leaves, nobody knows anything.
    assert_eq!(data.bus_factor().0, 1);
    h.get_by_label("Who knows core.rs");
    h.get_by_label("People: 2 · files: 3");
    // Bob is gone, and with him what he knew of old.rs.
    assert!(h.get_all_by_label("gone").next().is_some());
    assert_eq!(h.get_all_by_label("Knowledge gone").count(), 2);
    assert_eq!(data.gone().len(), 1);
    assert_eq!(data.islands().len(), 2);
    assert!(
        h.get_all_by_label("Known by one person alone")
            .next()
            .is_some()
    );
    // Lighting up what Bob knows.
    h.get_all_by_label("Bob").next().unwrap().click();
    h.run();
    assert_eq!(h.state().understand.knowledge.selected, Some(1));
    // The lost file opens from the list.
    h.get_all_by_label("old.rs").last().unwrap().click();
    h.run();
    settle(&mut h);
    assert!(!h.state().understand.knowledge.open);
    assert_eq!(
        h.state().active_document().unwrap().path.as_deref(),
        Some(root.join("src/old.rs").as_path())
    );
}

#[test]
fn log_lens_reads_groups_and_follows_a_log() {
    let dir = temp("log-lens");
    std::fs::create_dir_all(dir.join("logs")).unwrap();
    let log = dir.join("logs/app.log");
    std::fs::write(
        &log,
        "2024-05-01 12:00:00 INFO server started on port 8080\n\
         2024-05-01 12:00:01 ERROR Timeout after 30s on job 1\n\
         java.lang.RuntimeException: timeout\n\
         \tat app.Jobs.run(Jobs.java:12)\n\
         2024-05-01 12:00:02 WARN Timeout after 31s on job 2\n\
         2024-05-01 12:00:03 ERROR Timeout after 9s on job 3\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::L);
    h.run();
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        while (h.state().everyday.log_lens.reading() || h.state().everyday.log_lens.log.is_none())
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    wait(&mut h);
    assert!(h.state().everyday.log_lens.open);
    // Four entries: the stack trace stays with its error.
    h.get_by_label("Entries: 4 · lines: 6");
    h.get_by_label("ERROR 2");
    h.get_by_label("+2");
    // Only the errors.
    h.get_by_label("INFO 1").click();
    h.get_by_label("WARN 1").click();
    h.run();
    assert_eq!(h.state_mut().everyday.log_lens.shown(), [1, 3]);
    // Similar messages: the three timeouts are one.
    h.get_by_label("WARN 1").click();
    h.get_by_label("Similar messages").click();
    h.run();
    h.get_by_label("Timeout after <n>s on job <n>").click();
    h.run();
    assert_eq!(
        h.state().everyday.log_lens.pattern.as_deref(),
        Some("Timeout after <n>s on job <n>")
    );
    assert_eq!(h.state_mut().everyday.log_lens.shown(), [1, 2, 3]);
    // An entry, whole, then in the editor at its line.
    h.state_mut().everyday.log_lens.selected = Some(1);
    h.run();
    h.get_by_label("Open at line 2").click();
    h.run();
    settle(&mut h);
    assert!(!h.state().everyday.log_lens.open);
    let doc = h.state().active_document().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with("logs/app.log"));
    // Followed: what the file gains comes in.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::L);
    h.run();
    wait(&mut h);
    h.state_mut().everyday.log_lens.follow = true;
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
    f.write_all(b"2024-05-01 12:00:04 FATAL out of memory\n")
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(600));
    h.run();
    h.run();
    let entries = h
        .state()
        .everyday
        .log_lens
        .log
        .as_ref()
        .unwrap()
        .entries
        .len();
    assert_eq!(entries, 5);
}

#[test]
fn the_data_viewer_shows_a_csv_as_a_table_and_json_as_a_tree() {
    let dir = temp("data-viewer");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("sales.csv"),
        "city;amount;date\nLyon;1 200,50;2024-05-01\nParis;980;2024-05-02\nNantes;;2024-05-03\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("settings.json"),
        r#"{"server": {"port": 8080, "hosts": ["a", "b"]}, "debug": true}"#,
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&dir).unwrap();
    h.state_mut().open_path(root.join("sales.csv"));
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::D);
    h.run();
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        while h.state().everyday.data_viewer.reading()
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    wait(&mut h);
    assert!(h.state().everyday.data_viewer.open);
    h.get_by_label("Rows: 3 · columns: 3");
    h.get_by_label("Separator: ;");
    h.get_by_label("Rows shown: 3 of 3");
    h.get_by_label("Click the name of a column to sort it and see what it holds.");
    // The amounts, sorted as numbers: the empty one last.
    h.state_mut().everyday.data_viewer.click_column(1);
    h.run();
    assert_eq!(h.state_mut().everyday.data_viewer.rows(), [1, 0, 2]);
    h.get_by_label("numbers");
    h.get_by_label("Cells filled: 67 %");
    h.get_by_label("From 980 to 1200.5");
    // Filtered.
    h.state_mut().everyday.data_viewer.filter = "paris".into();
    h.run();
    h.get_by_label("Rows shown: 1 of 3");
    // JSON that is not a table: a tree.
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().open_path(root.join("settings.json"));
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::D);
    h.run();
    wait(&mut h);
    h.get_by_label_contains("server  {2}");
    h.get_by_label_contains("hosts  [2]");
    h.get_by_label("true");
}

#[test]
fn the_env_inspector_compares_env_files_with_the_code() {
    let dir = temp("env-inspector");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(&dir)
        .args(["init", "-q"])
        .output();
    if !out.is_ok_and(|o| o.status.success()) {
        return;
    }
    std::fs::write(
        dir.join(".env"),
        "API_KEY=s3cr3t\nDB_URL=postgres://${DB_HOST}/app\n",
    )
    .unwrap();
    std::fs::write(
        dir.join(".env.example"),
        "API_KEY=\nDB_URL=\nLOG_LEVEL=info\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\n    let key = std::env::var(\"API_KEY\");\n    let level = std::env::var(\"LOG_LEVEL\");\n    let x = std::env::var(\"MISSING_ONE\");\n}\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&dir).unwrap();
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        h.run_steps(2);
        while h.state().everyday.env_inspector.reading()
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::V);
    wait(&mut h);
    assert!(h.state().everyday.env_inspector.open);
    h.get_by_label("Files: 2 · variables: 4");
    h.get_by_label(".env is not ignored by Git: its secrets would leave with the next commit.");
    h.get_by_label(".env lacks these keys of the example: LOG_LEVEL");
    h.get_by_label("Read by the code, defined in no file: MISSING_ONE");
    h.get_by_label(".env: DB_URL refers to DB_HOST, defined nowhere.");
    h.get_by_label("Defined, but read by no code: DB_URL");
    // The secret is masked, until asked.
    assert!(h.query_by_label("s3cr3t").is_none());
    h.get_all_by_label("••••••").next().unwrap();
    h.state_mut().everyday.env_inspector.reveal = true;
    h.run();
    h.get_by_label("s3cr3t");
    // Where the code reads a key.
    h.get_by_label("API_KEY").click();
    h.run();
    h.get_by_label(&native("src/main.rs:2"));
    // Fixed from the window.
    h.get_by_label("Add it to .gitignore").click();
    wait(&mut h);
    wait(&mut h);
    assert_eq!(
        std::fs::read_to_string(root.join(".gitignore")).unwrap(),
        "/.env\n"
    );
    assert!(
        h.query_by_label(
            ".env is not ignored by Git: its secrets would leave with the next commit."
        )
        .is_none()
    );
    h.get_by_label("Add them").click();
    wait(&mut h);
    wait(&mut h);
    assert!(
        std::fs::read_to_string(root.join(".env"))
            .unwrap()
            .contains("LOG_LEVEL=info")
    );
    assert!(h.query_by_label_contains("lacks these keys").is_none());
}

#[test]
fn the_work_journal_writes_down_the_day_and_makes_the_standup() {
    let dir = temp("work-journal");
    let app = dir.join("app");
    std::fs::create_dir_all(app.join("src")).unwrap();
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&app)
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !git(&["init", "-q"]) {
        return;
    }
    git(&["config", "user.name", "Dev"]);
    git(&["config", "user.email", "dev@example.com"]);
    // Plain text: no language server starts, whose notices (a server that
    // stops and starts again) would take the place of the messages read here.
    std::fs::write(app.join("src/app.txt"), "The first notes\n").unwrap();
    git(&["add", "."]);
    assert!(git(&["commit", "-qm", "Start the app"]));
    let config = dir.join("config");
    let paths = Paths::under(&config, &config);
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            ..Options::default()
        },
        vec![Some(app.clone())],
    );
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&app).unwrap();
    h.state_mut().open_path(root.join("src/app.txt"));
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.event(Event::Text("// more".into()));
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    settle(&mut h);
    let journal = config.join("journal");
    let written: String = std::fs::read_dir(&journal)
        .unwrap()
        .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
        .collect();
    assert!(written.contains(r#""kind":"edit""#), "{written}");
    assert!(written.contains(r#""kind":"save""#), "{written}");
    assert!(written.contains(r#""file":"src/app.txt""#), "{written}");
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        h.run_steps(2);
        while h.state().everyday.work_journal.reading()
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::A);
    wait(&mut h);
    assert!(h.state().everyday.work_journal.open);
    h.get_by_label("Files changed");
    h.get_by_label("src/app.txt");
    h.get_by_label("Start the app");
    h.get_by_label("Stand-up");
    h.get_by_label_contains("**Today**\n- Start the app\n- Worked on: app.txt (1 min)");
    // A note for today, in the day and in the stand-up.
    h.state_mut().everyday.work_journal.note = "Ask about the API".into();
    h.get_by_label("Add the note").click();
    wait(&mut h);
    wait(&mut h);
    h.get_by_label("Ask about the API");
    h.get_by_label_contains("- Ask about the API\n");
    // Paused: nothing more is written down.
    h.get_by_label("Record my activity (it stays on this computer)")
        .click();
    h.run();
    assert!(h.state().remembered().journal_paused);
    h.get_by_label("Activity is no longer recorded; commits still show.");
    // Forgotten, after a second click.
    h.get_by_label("Forget everything").click();
    h.run();
    assert!(journal.exists());
    h.get_by_label("Click again to erase it all").click();
    h.run();
    // Said at once: the message goes away after 8 s, and reading the
    // journal again can take that many frames on a slow machine.
    assert!(!journal.exists());
    h.get_by_label("The journal is erased.");
    wait(&mut h);
    wait(&mut h);
    // The commits still show: they come from Git.
    h.get_by_label("Start the app");
    assert!(h.query_by_label("src/app.txt").is_none());
}

#[test]
fn the_code_playground_runs_a_snippet_and_takes_the_selection() {
    let shell = vyron_tools::playground::runner(vyron_core::Language::Shell).unwrap();
    if vyron_tools::playground::available(shell).is_none() {
        return;
    }
    let dir = temp("playground");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("hello.sh"),
        "echo \"hello $(cat)\"\necho oops >&2\nexit 2\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&dir).unwrap();
    h.state_mut().open_path(root.join("hello.sh"));
    settle(&mut h);
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        h.run_steps(2);
        while h.state().everyday.playground.running()
            && start.elapsed() < std::time::Duration::from_secs(20)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    // Nothing selected: the language of the file, and its example.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::X);
    h.run();
    assert!(h.state().everyday.playground.open);
    assert_eq!(
        h.state().everyday.playground.language,
        vyron_core::Language::Shell
    );
    assert_eq!(h.state().everyday.playground.code, shell.example);
    h.get_by_label(if cfg!(target_os = "macos") {
        "⌘+Enter runs the code."
    } else {
        "Ctrl+Enter runs the code."
    });
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    wait(&mut h);
    h.get_by_label("rope 4\ncaret 5\ncursor 6");
    h.get_by_label_contains("Exit code 0 · ");
    // Closed, then opened again with the whole file selected.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::X);
    h.run();
    assert!(!h.state().everyday.playground.open);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::X);
    h.run();
    assert!(
        h.state()
            .everyday
            .playground
            .code
            .starts_with("echo \"hello $(cat)\"")
    );
    h.get_by_label("Taken from the selection in hello.sh.");
    h.state_mut().everyday.playground.input = "Ada".into();
    h.get_by_label("Run").click();
    wait(&mut h);
    h.get_by_label("hello Ada");
    h.get_by_label("oops");
    h.get_all_by_label_contains("Exit code 2 · ")
        .next()
        .unwrap();
    h.get_by_label("Last runs");
    // Opened in a tab, in its language.
    h.get_by_label("Open in a tab").click();
    h.run();
    assert!(!h.state().everyday.playground.open);
    let doc = h.state().active_document().unwrap();
    assert!(doc.buffer.text().starts_with("echo \"hello $(cat)\""));
    assert_eq!(doc.language, vyron_core::Language::Shell);
}

#[test]
fn unicode_guard_finds_and_fixes_odd_characters() {
    let dir = temp("unicode-guard");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/a.js"),
        "/* \u{202E} } if (isAdmin) { */\nlet ok = 1;\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/b.py"), "pаssword = 1\nx\u{200B} = 2\n").unwrap();
    std::fs::write(dir.join("notes.md"), "a\u{00A0}b\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&dir).unwrap();
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        h.run_steps(2);
        while h.state().everyday.unicode_guard.reading()
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::I);
    wait(&mut h);
    assert!(h.state().everyday.unicode_guard.open);
    h.get_by_label("4 odd characters in 3 files · 3 files read");
    h.get_by_label("U+202E RIGHT-TO-LEFT OVERRIDE");
    h.get_by_label("U+0430 CYRILLIC LETTER");
    h.get_by_label("Looks like the Latin letter “a”, but is not");
    h.get_by_label("U+200B ZERO WIDTH SPACE");
    h.get_by_label("U+00A0 NO-BREAK SPACE");
    // The place opens the file there.
    h.get_by_label("1:4").click();
    settle(&mut h);
    assert!(!h.state().everyday.unicode_guard.open);
    assert_eq!(
        h.state().active_document().unwrap().path.as_deref(),
        Some(root.join("src/a.js").as_path())
    );
    // Only the critical ones, put right.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::I);
    wait(&mut h);
    h.get_all_by_label("Critical").last().unwrap().click();
    h.run();
    assert!(h.query_by_label("U+0430 CYRILLIC LETTER").is_none());
    h.get_by_label("Fix all").click();
    wait(&mut h);
    wait(&mut h);
    assert_eq!(
        std::fs::read_to_string(root.join("src/a.js")).unwrap(),
        "/*  } if (isAdmin) { */\nlet ok = 1;\n"
    );
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "/*  } if (isAdmin) { */\nlet ok = 1;\n"
    );
    // A file at once, then the last one.
    h.get_by_label("All").click();
    h.run();
    h.get_by_label("3 odd characters in 2 files · 3 files read");
    h.get_all_by_label("Fix this file").next().unwrap().click();
    wait(&mut h);
    wait(&mut h);
    assert_eq!(
        std::fs::read_to_string(root.join("src/b.py")).unwrap(),
        "password = 1\nx = 2\n"
    );
    h.get_by_label("Fix").click();
    wait(&mut h);
    wait(&mut h);
    assert_eq!(
        std::fs::read_to_string(root.join("notes.md")).unwrap(),
        "a b\n"
    );
    h.get_by_label("No odd character: the code is what it looks like.");
}

/// The lines the tests run, asked of the tool of a project in Java, which is
/// here a script that writes the same report.
#[test]
fn a_line_that_no_test_runs_is_shown_in_the_margin() {
    use vyron_understand::covered::Mark::{Never, Tried};
    let dir = temp("tried-lines");
    let app = dir.join("app");
    let write = |name: &str, text: &str| {
        let file = app.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        file
    };
    write("build.gradle", "");
    write(
        "tests.xml",
        "<testsuite><testcase name=\"adds()\" classname=\"shop.CartTest\"/></testsuite>\n",
    );
    write(
        "lines.xml",
        "<report name=\"app\"><package name=\"shop\"><sourcefile name=\"Cart.java\">\
         <line nr=\"5\" mi=\"0\" ci=\"2\"/><line nr=\"9\" mi=\"2\" ci=\"0\"/>\
         </sourcefile></package></report>\n",
    );
    write(
        "gradlew",
        "echo \"$@\" > asked\nmkdir -p build/test-results/test build/reports/jacoco\n\
         cat tests.xml > build/test-results/test/a.xml\n\
         cat lines.xml > build/reports/jacoco/jacocoTestReport.xml\n",
    );
    write(
        "gradlew.bat",
        "@echo %*> asked\r\n@mkdir build\\test-results\\test\r\n@mkdir build\\reports\\jacoco\r\n\
         @type tests.xml > build\\test-results\\test\\a.xml\r\n\
         @type lines.xml > build\\reports\\jacoco\\jacocoTestReport.xml\r\n",
    );
    write(
        "src/test/java/shop/CartTest.java",
        "package shop;\n\nclass CartTest {\n    @Test\n    void adds() {\n    }\n}\n",
    );
    let file = write(
        "src/main/java/shop/Cart.java",
        "package shop;\n\nclass Cart {\n    int adds() {\n        return 1;\n    }\n\n    \
         int takes() {\n        return 2;\n    }\n}\n",
    );
    let config = dir.join("config");
    let paths = Paths::under(&config, &config);
    let opened = || {
        let options = Options {
            paths: Some(paths.clone()),
            ..Options::default()
        };
        let mut h = harness(options, vec![Some(app.clone())]);
        h.state_mut().run(CommandId::OpenFolder);
        settle(&mut h);
        h.state_mut().open_path(file.clone());
        settle(&mut h);
        h
    };
    let marks = |h: &Harness<'static, Workbench>| {
        let doc = h.state().active_document().unwrap();
        let marks = doc.lines.marks.iter().enumerate();
        marks
            .filter_map(|(line, mark)| mark.map(|mark| (line + 1, mark)))
            .collect::<Vec<_>>()
    };
    let mut h = opened();
    assert_eq!(marks(&h), []);
    h.state_mut().run(CommandId::MeasureTriedLines);
    let start = std::time::Instant::now();
    while h.state().understand.test_radar.covered().is_none() {
        assert!(start.elapsed().as_secs() < 60, "nothing measured");
        wait(&mut h, 20);
    }
    settle(&mut h);
    let asked = std::fs::read_to_string(app.join("asked")).unwrap();
    assert!(asked.contains("--init-script"), "{asked}");
    h.get_by_label("50 % of the lines are tried (1 of 2)");
    h.get_by_label("Lines never tried").click();
    settle(&mut h);
    h.get_by_label("Never tried: 1 (lines 9)");
    h.get_by_label("src/main/java/shop/Cart.java").click();
    settle(&mut h);
    assert!(!h.state().understand.test_radar.open);
    assert_eq!(marks(&h), [(5, Tried), (9, Never)]);
    let doc = h.state_mut().active_document_mut().unwrap();
    assert_eq!(doc.buffer.caret_position().0, 8, "on the line itself");
    // A line written again says nothing any more; the others follow.
    doc.buffer.set_caret(0, false);
    h.event(Event::Text("// a\n".into()));
    settle(&mut h);
    let moved = marks(&h);
    assert_eq!(
        moved.last().map(|(_, mark)| *mark),
        Some(Never),
        "{moved:?}"
    );
    drop(h);
    // Kept from one time to the next, without Test Radar.
    let mut h = opened();
    let start = std::time::Instant::now();
    while marks(&h).is_empty() {
        assert!(start.elapsed().as_secs() < 20, "not kept");
        wait(&mut h, 20);
    }
    assert_eq!(marks(&h), [(5, Tried), (9, Never)]);
    // Hidden by a setting, forgotten with the history.
    let hide = |s: &mut vyron_settings::Settings| s.editor.tried_lines = false;
    h.state_mut().change_settings(hide);
    settle(&mut h);
    assert_eq!(marks(&h), []);
    h.state_mut()
        .change_settings(|s| s.editor.tried_lines = true);
    h.state_mut().run(CommandId::ShowTestRadar);
    settle(&mut h);
    assert_eq!(marks(&h).len(), 2);
    h.get_by_label("Forget the history").click();
    settle(&mut h);
    h.get_by_label("Sure? Click again").click();
    settle(&mut h);
    h.get_by_label("Lines tried: not measured yet.");
    assert_eq!(marks(&h), []);
    drop(h);
    let kept = std::fs::read_dir(paths.state.with_file_name("tried-lines")).unwrap();
    assert_eq!(kept.count(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn test_radar_runs_the_tests_and_keeps_their_history() {
    if cfg!(windows) {
        return;
    }
    let dir = temp("test-radar");
    let app = dir.join("app");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("calc_test.go"), "package calc\n\n// TestB\n").unwrap();
    let config = dir.join("config");
    let paths = Paths::under(&config, &config);
    let options = || Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    let mut h = harness(options(), vec![Some(app.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&app).unwrap();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Q);
    h.run();
    assert!(h.state().understand.test_radar.open);
    h.get_by_label("No run yet: run the tests.");
    h.get_by_label("No test command found in this project: write yours above.");
    // A test that fails one run in two.
    h.state_mut().understand.test_radar.command = "n=$(cat n 2>/dev/null || echo 0); echo $((n+1)) > n; \
        echo '--- PASS: TestA (0.10s)'; \
        if [ $((n % 2)) -eq 1 ]; then echo '--- FAIL: TestB (0.20s)'; echo '    calc_test.go:3: wrong'; \
        else echo '--- PASS: TestB (0.20s)'; fi; echo 'ok    calc    0.3s'"
        .into();
    let run = |h: &mut Harness<'static, Workbench>| {
        h.get_by_label_contains("Run the tests").click();
        h.run_steps(2);
        let start = std::time::Instant::now();
        while h.state().understand.test_radar.running()
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    run(&mut h);
    h.get_by_label("Tests: 2 · runs kept: 1");
    assert!(h.query_by_label("just broke").is_none());
    run(&mut h);
    h.get_by_label("Tests: 2 · runs kept: 2");
    h.get_by_label("just broke");
    // The test chosen: its history and its failure.
    h.get_by_label("TestB").click();
    h.run();
    h.get_by_label("Failed 1 time in 2 runs");
    h.get_by_label("    calc_test.go:3: wrong");
    run(&mut h);
    run(&mut h);
    h.get_by_label("Tests: 2 · runs kept: 4");
    h.get_all_by_label("flaky").next().unwrap();
    h.get_by_label("Failed 2 times in 4 runs");
    // Kept from one time to the next.
    drop(h);
    let mut h = harness(options(), vec![Some(app.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowTestRadar);
    h.run();
    h.get_by_label("Tests: 2 · runs kept: 4");
    assert!(h.state().understand.test_radar.command.contains("TestA"));
    h.get_all_by_label("Flaky").last().unwrap().click();
    h.run();
    assert!(h.query_by_label("TestA").is_none());
    h.get_by_label("TestB").click();
    h.run();
    h.get_by_label("calc_test.go:3").click();
    settle(&mut h);
    assert!(!h.state().understand.test_radar.open);
    assert_eq!(
        h.state().active_document().unwrap().path.as_deref(),
        Some(root.join("calc_test.go").as_path())
    );
    // Forgotten in two clicks.
    h.state_mut().run(CommandId::ShowTestRadar);
    h.run();
    h.get_by_label("Forget the history").click();
    h.run();
    h.get_by_label("Sure? Click again").click();
    h.run();
    h.run();
    h.get_by_label("No run yet: run the tests.");
}

#[test]
fn color_studio_gathers_the_palette_and_merges_colours() {
    let dir = temp("color-studio");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/app.css"),
        ":root {\n  --brand: #1e90ff;\n}\n.title {\n  color: #1e90ff;\n}\n.muted {\n  color: #aaaaaa;\n  background: #ffffff;\n}\n.link { color: #1f8fff; }\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&dir).unwrap();
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        h.run_steps(2);
        while h.state().everyday.color_studio.reading()
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::C);
    wait(&mut h);
    assert!(h.state().everyday.color_studio.open);
    h.get_by_label("4 colours · 5 uses · 1 file read");
    h.get_by_label("Pick a colour to see where it is written.");
    h.get_by_label("#1e90ff").click();
    h.run();
    h.get_by_label("Written 2 times in 1 file");
    h.get_by_label("Named --brand");
    h.get_by_label("1 use in style sheets could go through var(--brand)");
    h.get_by_label("Almost the same: the eye cannot tell them apart");
    h.get_by_label("On white");
    // The colour almost the same, merged into this one.
    h.get_by_label("Merge here").click();
    wait(&mut h);
    wait(&mut h);
    let css = || std::fs::read_to_string(root.join("src/app.css")).unwrap();
    assert!(css().contains(".link { color: #1e90ff; }"));
    h.get_by_label("3 colours · 5 uses · 1 file read");
    // The literals written through the variable.
    h.get_by_label("2 uses in style sheets could go through var(--brand)");
    h.get_by_label("Write var(--brand)").click();
    wait(&mut h);
    wait(&mut h);
    assert!(css().contains(".title {\n  color: var(--brand);\n}"));
    assert!(css().contains(".link { color: var(--brand); }"));
    assert!(css().contains("--brand: #1e90ff;"));
    // The text hard to read on its background.
    h.get_by_label("Contrast").click();
    h.run();
    h.get_by_label(".muted");
    h.get_by_label("2.32:1");
    h.get_all_by_label("Fail").next().unwrap();
    h.get_by_label(&native("src/app.css:7")).click();
    settle(&mut h);
    assert!(!h.state().everyday.color_studio.open);
    assert_eq!(
        h.state().active_document().unwrap().path.as_deref(),
        Some(root.join("src/app.css").as_path())
    );
}

#[test]
fn changelog_writer_writes_the_notes_of_the_next_release() {
    let dir = temp("changelog-writer");
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !git(&["init", "-q"]) {
        return;
    }
    git(&["config", "user.name", "Nora Petit"]);
    git(&["config", "user.email", "nora@example.com"]);
    git(&["config", "commit.gpgsign", "false"]);
    git(&["config", "tag.gpgsign", "false"]);
    git(&["remote", "add", "origin", "git@github.com:shop/app.git"]);
    let commit = |message: &str| {
        std::fs::write(dir.join("log.txt"), message).unwrap();
        git(&["add", "."]);
        assert!(git(&["commit", "-qm", message]));
    };
    commit("Start the shop");
    assert!(git(&["tag", "v1.2.0"]));
    commit("feat(ui): dark theme (#4)");
    commit("fix: crash on start");
    commit("ci: cache the builds");
    commit("Corrige le calcul de la TVA");
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let root = std::fs::canonicalize(&dir).unwrap();
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        h.run_steps(2);
        while h.state().understand.changelog.reading()
            && start.elapsed() < std::time::Duration::from_secs(10)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run();
    };
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Y);
    wait(&mut h);
    assert!(h.state().understand.changelog.open);
    h.get_by_label("4 commits since v1.2.0 · next version v1.3.0");
    h.get_by_label("minor: new features");
    h.get_by_label("ui: Dark theme");
    h.get_by_label("Crash on start");
    h.get_by_label("Corrige le calcul de la TVA");
    // Maintenance is left out until ticked.
    assert!(
        !h.state()
            .understand
            .changelog
            .markdown(h.state().strings())
            .contains("Cache the builds")
    );
    h.get_by_label("Crash on start").click();
    h.run();
    let md = h.state().understand.changelog.markdown(h.state().strings());
    assert!(md.starts_with("## [v1.3.0] - "));
    assert!(md.contains(
        "### Added\n\n- **ui:** Dark theme ([#4](https://github.com/shop/app/issues/4)) (["
    ));
    assert!(md.contains("### Fixed\n\n- Corrige le calcul de la TVA"));
    assert!(!md.contains("Crash on start"));
    assert!(md.ends_with("### Contributors\n\nNora Petit\n"));
    h.get_by_label_contains("Add to CHANGELOG.md").click();
    h.run();
    let written = std::fs::read_to_string(root.join("CHANGELOG.md")).unwrap();
    assert_eq!(written, format!("# Changelog\n\n{md}"));
    // From the first commit, there is no version to start from.
    h.state_mut()
        .understand
        .changelog
        .data
        .as_mut()
        .unwrap()
        .since = None;
    h.get_by_label("Since").click();
    h.run();
    h.get_by_label("the first commit").click();
    wait(&mut h);
    h.get_by_label("5 commits since the first commit · next version 0.1.0");
}

#[test]
fn repo_weight_finds_what_makes_the_repository_heavy() {
    let dir = temp("repo-weight");
    std::fs::create_dir_all(dir.join("node_modules/lib")).unwrap();
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !git(&["init", "-q"]) {
        return;
    }
    git(&["config", "user.name", "Nora Petit"]);
    git(&["config", "user.email", "nora@example.com"]);
    git(&["config", "commit.gpgsign", "false"]);
    // Bytes that do not compress.
    let mut seed = 11u32;
    let noise: Vec<u8> = (0..400_000)
        .map(|_| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as u8
        })
        .collect();
    std::fs::write(dir.join("dump.sql.gz"), &noise).unwrap();
    std::fs::write(
        dir.join("node_modules/lib/index.js"),
        "module.exports = 1;\n",
    )
    .unwrap();
    std::fs::write(dir.join("main.py"), "print('hi')\n").unwrap();
    git(&["add", "-A"]);
    assert!(git(&["commit", "-qm", "Start"]));
    assert!(git(&["rm", "-q", "dump.sql.gz"]));
    assert!(git(&["commit", "-qm", "Remove the dump"]));
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowRepoWeight);
    let start = std::time::Instant::now();
    h.run_steps(2);
    while h.state().understand.repo_weight.reading()
        && start.elapsed() < std::time::Duration::from_secs(20)
    {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    assert!(h.state().understand.repo_weight.open);
    let data = h
        .state()
        .understand
        .repo_weight
        .data
        .clone()
        .expect("the repository read");
    assert_eq!(data.commits, 2);
    assert_eq!(data.files[0].path, "dump.sql.gz");
    h.get_by_label_contains("in .git · 2 commits");
    // The heaviest file, deleted, with its story.
    h.get_by_role_and_label(Role::Button, "dump.sql.gz").click();
    h.run();
    h.get_by_label_contains("Added in ");
    h.get_by_label_contains("Deleted in ");
    h.get_by_label("“Remove the dump”");
    let before = h.query_all_by_label("main.py").count();
    h.get_by_label("Deleted").click();
    h.run();
    assert_eq!(
        h.state().understand.repo_weight.only,
        vyron_ui::repo_weight::Only::Gone
    );
    // Its row (a button and its text) is gone; the explorer keeps it.
    assert_eq!(h.query_all_by_label("main.py").count(), before - 2);
    // What to do.
    h.get_by_label_contains("Advice (").click();
    h.run();
    h.get_by_label("Files deleted but still in the history (1)");
    h.get_by_label("node_modules/ was committed");
    h.get_by_label("git filter-repo --invert-paths --path dump.sql.gz");
    h.get_by_label("git rm -r --cached -- node_modules");
}

#[test]
fn port_monitor_shows_the_ports_and_who_holds_them() {
    use std::io::{Read, Write};
    let dir = temp("port-monitor");
    std::fs::create_dir_all(&dir).unwrap();
    // A small web server of the project, on a port of its own.
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let held = server.local_addr().unwrap().port();
    // A title of its own: the tests of another copy may run at the same time,
    // and Port Monitor shows every server of the machine.
    let title = format!("The Shop {held}");
    let page = format!("HTTP/1.1 200 OK\r\nServer: shop-dev\r\n\r\n<title>{title}</title>");
    std::thread::spawn(move || {
        for s in server.incoming().flatten() {
            let mut s = s;
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf);
            let _ = s.write_all(page.as_bytes());
        }
    });
    let taken = vyron_tools::ports::free_port(45_000).unwrap();
    std::fs::write(dir.join(".env"), format!("PORT={held}\nDB_PORT={taken}\n")).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowPortMonitor);
    let start = std::time::Instant::now();
    // The scan repaints until it is read: step rather than run.
    h.step();
    while !h.state().everyday.port_monitor.read
        && start.elapsed() < std::time::Duration::from_secs(20)
    {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run_steps(4);
    let state = &h.state().everyday.port_monitor;
    assert!(state.open && state.read);
    assert_eq!(state.wanted.len(), 2);
    assert_eq!(state.wanted[0].file, std::path::PathBuf::from(".env"));
    if cfg!(target_os = "linux") {
        let port = state
            .ports
            .iter()
            .find(|p| p.port == held)
            .expect("the project's port is seen");
        assert!(port.mine, "started from VYRON");
        assert_eq!(
            port.answer.as_ref().and_then(|a| a.title.as_deref()),
            Some(title.as_str())
        );
        h.get_by_label_contains(&format!("HTTP 200 · shop-dev · “{title}”"));
        h.get_by_label("held by the project");
    }
    // Something else holds the port the database asks for.
    h.state_mut().everyday.port_monitor.live = false;
    h.state_mut()
        .everyday
        .port_monitor
        .ports
        .push(vyron_tools::ports::Port {
            port: taken,
            addresses: vec!["0.0.0.0".into()],
            process: Some(vyron_tools::ports::Process {
                pid: 4_000_000,
                name: "postgres".into(),
                command: "postgres -D /srv/vyron-test-data".into(),
                ..Default::default()
            }),
            mine: false,
            open: true,
            usual: None,
            answer: None,
        });
    h.run_steps(6);
    h.get_by_label(&format!(
        "Port {taken} asked for by .env:2 is already taken by postgres (pid 4000000)."
    ));
    h.get_by_label("taken by postgres (pid 4000000)");
    assert_eq!(h.state().everyday.port_monitor.clashes().len(), 1);
    // Stopping asks first.
    // (Found by what only this one has: a real PostgreSQL may well be
    // running on the machine of the tests.)
    h.state_mut().everyday.port_monitor.find = "vyron-test-data".into();
    h.run_steps(6);
    h.get_by_label("Stop").click();
    h.run_steps(6);
    h.get_by_label("Stop postgres?");
    // The line that asks for the port.
    h.get_by_role_and_label(Role::Button, ".env:2").click();
    settle(&mut h);
    assert!(!h.state().everyday.port_monitor.open);
    let doc = h.state().active_document().expect("the .env opened");
    assert!(doc.path.as_ref().unwrap().ends_with(".env"));
    assert_eq!(doc.buffer.position_of(doc.buffer.selection().head).0, 1);
}

#[test]
fn database_studio_looks_for_the_databases_without_waiting() {
    use vyron_db::{Conn, Source};
    let dir = temp("database-finding");
    for d in ["data", "out/cache", "src"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    for f in ["data/app.db", "out/cache/old.db"] {
        let mut c = Conn::open(&Source::Sqlite(dir.join(f)), false).unwrap();
        assert_eq!(
            c.run("CREATE TABLE notes (id INTEGER PRIMARY KEY);", 10).1,
            None
        );
    }
    // The databases themselves are often ignored: they are still found.
    std::fs::write(dir.join(".gitignore"), "out/\n*.db\n").unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&dir)
        .status()
        .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    // The window opens at once; the search runs on its own thread.
    h.state_mut().run(CommandId::ShowDatabaseStudio);
    assert!(h.state().studios.database.open);
    assert!(h.state().studios.database.finding.is_some());
    databases_found(&mut h);
    // The folder Git ignores is left out, not the one whose files it ignores.
    let found: Vec<String> = h
        .state()
        .studios
        .database
        .found
        .iter()
        .map(|(_, from)| from.to_string_lossy().replace('\\', "/"))
        .collect();
    assert_eq!(found, ["data/app.db"]);
    assert_eq!(h.state().studios.database.cut, None);
    assert!(
        h.state().studios.database.address.ends_with("app.db"),
        "proposed"
    );
    h.get_by_label("Databases found in the project");
    // Another folder: the search starts again, the older one stops.
    h.state_mut().studios.database.root = None;
    h.state_mut().run(CommandId::ShowDatabaseStudio);
    databases_found(&mut h);
    assert_eq!(h.state().studios.database.found.len(), 1);
}

#[test]
fn database_studio_compares_two_schemas_and_audits_the_data() {
    use vyron_db::{Conn, Source};
    use vyron_ui::database_studio::Tab;
    let dir = temp("database-compare");
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let file = dir.join("data/app.db");
    let next = dir.join("data/next.db");
    {
        let mut c = Conn::open(&Source::Sqlite(file.clone()), false).unwrap();
        let (_, error) = c.run(
            "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT, password TEXT);
             CREATE TABLE visits (user INTEGER REFERENCES users(id), seen TEXT);
             INSERT INTO users (email, password) VALUES
               ('nora@example.com', 'soleil2024'), ('lino@example.com', 'motdepasse');
             INSERT INTO visits VALUES (1, 'hier'), (2, 'demain');",
            10,
        );
        assert_eq!(error, None);
        let mut c = Conn::open(&Source::Sqlite(next.clone()), false).unwrap();
        let (_, error) = c.run(
            "CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT, password TEXT, city TEXT);
             CREATE TABLE visits (user INTEGER REFERENCES users(id), seen TEXT);
             CREATE INDEX visits_user ON visits(user);",
            10,
        );
        assert_eq!(error, None);
    }
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowDatabaseStudio);
    databases_found(&mut h);
    assert_eq!(h.state().studios.database.found.len(), 2);
    h.get_by_role_and_label(Role::Button, "app.db").click();
    database_answers(&mut h);
    assert_eq!(h.state().studios.database.error, None);
    // The audit: the passwords in clear, the e-mails, the foreign key
    // without an index and the table without a primary key.
    h.state_mut().studios.database.tab = Tab::Audit;
    h.run_steps(4);
    h.get_by_label_contains("Audit the database").click();
    database_answers(&mut h);
    {
        let audit = h
            .state()
            .studios
            .database
            .audit
            .result
            .as_ref()
            .expect("audited");
        let kinds: Vec<_> = audit.issues.iter().map(|i| i.kind).collect();
        use vyron_db::audit::Kind;
        for k in [
            Kind::PlainPassword,
            Kind::Email,
            Kind::NoPrimaryKey,
            Kind::UnindexedForeignKey,
        ] {
            assert!(kinds.contains(&k), "{k:?} in {kinds:?}");
        }
        // No value is shown whole.
        let report = audit.markdown("app.db");
        assert!(!report.contains("soleil2024") && !report.contains("nora@example.com"));
    }
    h.get_by_label("Passwords in clear");
    h.get_by_label("users.password");
    h.get_by_label("Foreign key without an index");
    // A file has no connection to encrypt; every row can be read.
    assert_eq!(h.state().studios.database.security, None);
    h.get_by_label("Rows read per table:");
    h.state_mut().studios.database.audit.sample = vyron_ui::database_tools::AUDIT_ALL;
    h.run_steps(2);
    h.get_by_label_contains("reads all the rows of each table");
    h.get_by_label_contains("Audit the database").click();
    database_answers(&mut h);
    assert_eq!(
        h.state()
            .studios
            .database
            .audit
            .result
            .as_ref()
            .unwrap()
            .rows,
        4
    );
    // Compare with the other database of the project.
    h.state_mut().studios.database.tab = Tab::Compare;
    h.run_steps(4);
    h.get_by_label("In the project:");
    h.get_by_role_and_label(Role::Button, "next.db").click();
    let start = std::time::Instant::now();
    while h.state().studios.database.compare.tables.is_none()
        && start.elapsed() < std::time::Duration::from_secs(20)
    {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.run_steps(4);
    // By default the other one is brought up to this one: its column and
    // its index go, and the column loses data.
    h.get_by_label("0 added · 2 removed · 0 changed · 1 losing data");
    h.get_by_label_contains("Bring this one up to next.db")
        .click();
    h.run_steps(4);
    h.get_by_label("2 added · 0 removed · 0 changed · 0 losing data");
    h.get_by_label_contains("Into the SQL editor").click();
    h.run_steps(4);
    assert_eq!(h.state().studios.database.tab, Tab::Sql);
    let sql = h.state().studios.database.sql.clone();
    assert!(
        sql.contains("ALTER TABLE \"users\" ADD COLUMN \"city\""),
        "{sql}"
    );
    assert!(sql.contains("CREATE INDEX \"visits_user\""), "{sql}");
    // Run as is, it brings this database up to the other.
    h.state_mut().studios.database.read_only = false;
    h.get_by_label("Open").click();
    database_answers(&mut h);
    h.state_mut().studios.database.sql = sql;
    h.state_mut().studios.database.tab = Tab::Sql;
    h.run_steps(4);
    h.get_by_label_contains("Run").click();
    database_answers(&mut h);
    assert_eq!(h.state().studios.database.error, None);
    let mut c = Conn::open(&Source::Sqlite(file), true).unwrap();
    let other = Conn::open(&Source::Sqlite(next), true)
        .unwrap()
        .tables()
        .unwrap();
    assert!(vyron_db::diff::diff(&c.tables().unwrap(), &other).is_empty());
}

#[test]
fn database_studio_reads_changes_and_guards_a_database() {
    use vyron_db::{Conn, Source};
    let dir = temp("database-studio");
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let file = dir.join("data/shop.db");
    {
        let mut c = Conn::open(&Source::Sqlite(file.clone()), false).unwrap();
        let (_, error) = c.run(
            "CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT NOT NULL, city TEXT);
             CREATE TABLE orders (id INTEGER PRIMARY KEY, customer INTEGER REFERENCES customers(id), total REAL);
             CREATE INDEX orders_customer ON orders(customer);
             INSERT INTO customers (name, city) VALUES ('Nora', 'Lyon'), ('Lino', 'Nantes'), ('Ada', 'Lyon');
             INSERT INTO orders (customer, total) VALUES (1, 12.5), (1, 40), (3, 7);
             CREATE VIEW big AS SELECT * FROM orders WHERE total > 10;",
            10,
        );
        assert_eq!(error, None);
    }
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowDatabaseStudio);
    databases_found(&mut h);
    // The file of the project is found and proposed.
    assert_eq!(h.state().studios.database.found.len(), 1);
    h.get_by_label("Databases found in the project");
    h.get_by_role_and_label(Role::Button, "shop.db").click();
    database_answers(&mut h);
    {
        let state = &h.state().studios.database;
        assert_eq!(state.error, None);
        let names: Vec<&str> = state.tables.iter().map(|t| t.name.as_str()).collect();
        // The tables first, then the views.
        assert_eq!(names, ["customers", "orders", "big"]);
        assert!(state.tables[2].view);
        let orders = &state.tables[1];
        assert_eq!(orders.rows, Some(3));
        assert_eq!(
            orders.columns[1].refers,
            Some(("customers".to_owned(), "id".to_owned()))
        );
        assert_eq!(orders.indexes.len(), 1);
    }
    h.get_by_label("shop.db · 2 tables");
    // Read only to start with: the rows cannot be changed.
    h.state_mut().studios.database.pick("customers");
    database_answers(&mut h);
    assert_eq!(
        h.state().studios.database.page.as_ref().unwrap().rows.len(),
        3
    );
    assert!(!h.state().studios.database.editable());
    h.get_by_label("rows 1–3 of 3");
    h.state_mut().studios.database.sql = "UPDATE customers SET city = 'Paris' WHERE id = 1".into();
    h.get_by_label("SQL").click();
    h.run_steps(4);
    h.get_by_label("changes data");
    h.get_by_label_contains("Run").click();
    h.run_steps(4);
    assert!(
        h.state()
            .studios
            .database
            .error
            .as_deref()
            .unwrap()
            .contains("open read only")
    );
    // Open it again to change it.
    h.state_mut().studios.database.read_only = false;
    h.get_by_label("Open").click();
    database_answers(&mut h);
    h.state_mut().studios.database.pick("customers");
    database_answers(&mut h);
    assert!(h.state().studios.database.editable());
    // A cell changed and a row deleted, applied in one transaction.
    {
        let state = &mut h.state_mut().studios.database;
        let page = state.page.as_ref().unwrap();
        let city = page.columns.iter().position(|c| c == "city").unwrap();
        let lino = page
            .rows
            .iter()
            .position(|r| r[1] == vyron_db::Value::Text("Lino".into()))
            .unwrap();
        state.edits.insert((0, city), "Marseille".into());
        state.deletes.insert(lino);
        let changes = state.changes();
        assert_eq!(changes.len(), 2);
        assert!(changes[0].starts_with("UPDATE \"customers\" SET \"city\" = 'Marseille'"));
    }
    h.get_by_label("Data").click();
    h.run_steps(4);
    h.get_by_label("2 changes waiting");
    h.get_by_label("Apply (in one transaction)").click();
    database_answers(&mut h);
    database_answers(&mut h);
    {
        let state = &h.state().studios.database;
        assert_eq!(state.error, None);
        let page = state.page.as_ref().unwrap();
        assert_eq!(page.rows.len(), 2);
        assert!(page.rows[0].contains(&vyron_db::Value::Text("Marseille".into())));
        assert!(state.edits.is_empty() && state.deletes.is_empty());
    }
    // SQL: a query, then one that would empty a table asks first.
    h.get_by_label("SQL").click();
    h.state_mut().studios.database.sql =
        "SELECT name, count(o.id) AS n FROM customers c LEFT JOIN orders o ON o.customer = c.id GROUP BY name ORDER BY n DESC".into();
    h.run_steps(4);
    h.get_by_label_contains("Run").click();
    database_answers(&mut h);
    {
        let state = &h.state().studios.database;
        assert_eq!(state.results.len(), 1);
        assert_eq!(state.results[0].columns, ["name", "n"]);
        assert_eq!(
            state.results[0].rows[0][0],
            vyron_db::Value::Text("Nora".into())
        );
        assert_eq!(state.history.len(), 1);
    }
    h.get_by_label_contains("2 rows ·");
    h.get_by_label("Query plan").click();
    database_answers(&mut h);
    assert!(!h.state().studios.database.plan.as_ref().unwrap().is_empty());
    h.state_mut().studios.database.sql = "DELETE FROM orders".into();
    h.run_steps(4);
    h.get_by_label("DELETE without WHERE: every row");
    h.get_by_label_contains("Run").click();
    h.run_steps(4);
    assert!(h.state().studios.database.confirm.is_some());
    h.get_by_label("This statement touches every row or deletes data for good.");
    h.get_by_label("Cancel").click();
    h.run_steps(4);
    assert!(h.state().studios.database.confirm.is_none());
    assert_eq!(
        h.state().studios.database.table().map(|t| t.name.as_str()),
        Some("customers")
    );
    let orders = h
        .state()
        .studios
        .database
        .tables
        .iter()
        .find(|t| t.name == "orders")
        .unwrap();
    assert_eq!(orders.rows, Some(3));
    // The relations are drawn: one box a table.
    h.get_by_label("Relations").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "orders");
    h.get_by_role_and_label(Role::Button, "customers");
}

#[test]
fn security_scanner_finds_explains_and_fixes_weaknesses() {
    let dir = temp("security-scanner");
    std::fs::create_dir_all(dir.join("tests")).unwrap();
    std::fs::write(
        dir.join("app.py"),
        "import sqlite3\n\ndef find(db, name):\n    return db.execute(f\"SELECT * FROM users WHERE name = '{name}'\").fetchall()\n\ndef ping(host):\n    import os\n    os.system(\"ping -c 1 \" + host)\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("web.js"),
        "el.innerHTML = comment.body;\napp.use(cors());\n",
    )
    .unwrap();
    std::fs::write(dir.join("tests/test_app.py"), "eval(source)\n").unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowSecurityScanner);
    let start = std::time::Instant::now();
    h.run_steps(2);
    while h.state().security.scanner.data.is_none()
        && start.elapsed() < std::time::Duration::from_secs(20)
    {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    {
        let data = h.state().security.scanner.data.as_ref().unwrap();
        let ids: Vec<&str> = data.findings.iter().map(|f| f.rule.id).collect();
        assert_eq!(
            ids,
            [
                "sql_injection",
                "command_injection",
                "xss",
                "cors_any",
                "code_eval"
            ]
        );
        assert!(data.findings[4].in_tests);
    }
    h.get_by_label("5 findings in 3 files · 3 files read");
    h.get_by_label("A03 Injection · 4");
    // Only the misconfigurations.
    h.get_by_label("A05 Security Misconfiguration · 1").click();
    h.run();
    assert_eq!(
        h.state().security.scanner.shown(h.state().strings()).len(),
        1
    );
    h.get_by_label("A05 Security Misconfiguration · 1").click();
    h.run();
    // Tests left out.
    h.get_by_label("Hide tests and examples").click();
    h.run();
    assert_eq!(
        h.state().security.scanner.shown(h.state().strings()).len(),
        4
    );
    // A finding picked: why and how.
    h.get_by_label("SQL built from strings").click();
    h.run();
    assert_eq!(h.state().security.scanner.selected, Some(0));
    h.get_by_label("CWE-89");
    h.get_by_label("OWASP A03 Injection");
    h.get_by_label_contains("Pass values as parameters");
    // SARIF for code scanning.
    h.get_by_label("Save as SARIF").click();
    h.run();
    let sarif: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("security.sarif")).unwrap())
            .unwrap();
    assert_eq!(sarif["runs"][0]["results"].as_array().unwrap().len(), 5);
    assert_eq!(sarif["runs"][0]["results"][0]["ruleId"], "sql_injection");
    // A fix proposed by the model, read, then applied.
    let fixed = "def find(db, name):\n    return db.execute(\"SELECT * FROM users WHERE name = ?\", (name,)).fetchall()";
    {
        let text = std::fs::read_to_string(dir.join("app.py")).unwrap();
        let lines: Vec<String> = text.lines().skip(2).take(2).map(str::to_owned).collect();
        h.state_mut().security.scanner.ai = Some(vyron_ui::security_scanner::AiTask {
            finding: 0,
            fix: true,
            excerpt: vyron_ui::security_scanner::Excerpt {
                file: "app.py".into(),
                start: 2,
                lines,
            },
            job: vyron_ui::ai_job::AiJob::answered(&format!("Here:\n```python\n{fixed}\n```")),
        });
    }
    h.run();
    h.get_by_label("Proposed fix (lines 3–4)");
    h.get_by_label_contains("Apply the fix").click();
    h.run();
    let text = std::fs::read_to_string(dir.join("app.py")).unwrap();
    assert!(text.contains("name = ?\", (name,)"), "{text}");
    assert!(text.ends_with("+ host)\n"));
    let start = std::time::Instant::now();
    while h.state().security.scanner.reading()
        && start.elapsed() < std::time::Duration::from_secs(20)
    {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    let data = h.state().security.scanner.data.as_ref().unwrap();
    assert!(data.findings.iter().all(|f| f.rule.id != "sql_injection"));
    // The place opens in the editor.
    h.get_by_label("Command run through a shell").click();
    h.run();
    h.get_by_label("app.py:8:5").click();
    settle(&mut h);
    assert!(!h.state().security.scanner.open);
    let doc = h.state().active_document().expect("app.py opened");
    assert_eq!(doc.buffer.position_of(doc.buffer.selection().head).0, 7);
}

#[test]
fn decoder_takes_off_layers_and_reads_tokens_and_hashes() {
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut().run(CommandId::ShowDecoder);
    h.run();
    assert!(h.state().security.decoder.open);
    h.get_by_label("Decoder");
    // A token without a signature, expired, sent in a URL.
    // {"alg":"none","typ":"JWT"} and {"sub":"nora","exp":1000000000}.
    let token = "eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJzdWIiOiJub3JhIiwiZXhwIjoxMDAwMDAwMDAwfQ.";
    h.state_mut().security.decoder.input = format!("Bearer {token}");
    h.run();
    h.get_by_label("JSON Web Token");
    h.get_by_label_contains("No signature (alg none)");
    h.get_by_label("Expired since 2001-09-09 01:46 (UTC).");
    h.get_by_label_contains("\u{a0}\u{a0}\"sub\": \"nora\"");
    // Encoded, then read back layer by layer.
    h.state_mut().security.decoder.input = "hello".into();
    h.run();
    h.get_by_label("No encoding recognised: the text reads as it is.");
    h.get_by_label("Base64").click();
    h.run();
    h.get_by_label("Encoded as Base64");
    h.get_by_label("aGVsbG8=");
    h.get_by_label("Use as input").click();
    h.run();
    assert_eq!(h.state().security.decoder.input, "aGVsbG8=");
    h.get_by_label("1. Base64");
    h.get_by_label("Layers taken off: 1");
    // The hashes of the input.
    h.get_by_label("333d6b3a3c1f5db6c9bdda5939b136986d170f4649172a68368d54ecb44c2ff2");
    // A hash, and a date.
    h.get_by_label("Clear").click();
    h.run();
    assert!(h.state().security.decoder.input.is_empty());
    h.state_mut().security.decoder.input = "5f4dcc3b5aa765d61d8327deb882cf99".into();
    h.run();
    h.get_by_label("Looks like a hash:");
    h.get_by_label("NTLM");
    h.get_by_label("too fast for passwords: use Argon2id or bcrypt");
    h.state_mut().security.decoder.input = "1700000000".into();
    h.run();
    h.get_by_label("This number is a date: 2023-11-14 22:13:20 (UTC)");
    // What the model says about it.
    h.state_mut().security.decoder.ai = Some(vyron_ui::ai_job::AiJob::answered(
        "A Unix time, **not sensitive**.",
    ));
    h.run();
    h.get_by_label_contains("not sensitive");
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().security.decoder.open);
}

#[test]
fn web_security_check_reads_a_site_and_writes_its_fix() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in visitors(listener).take(2) {
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf).unwrap();
            s.write_all(
                b"HTTP/1.1 200 OK\r\nServer: nginx/1.18.0\r\nX-Content-Type-Options: nosniff\r\nSet-Cookie: session=1; Path=/\r\nContent-Length: 2\r\n\r\nok",
            )
            .unwrap();
        }
    });
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut().run(CommandId::ShowWebSecurity);
    h.run();
    h.get_by_label("Web Security Check");
    h.state_mut().security.web.url = format!("http://127.0.0.1:{port}/");
    h.run();
    h.get_by_label(&format!("{}  Check", vyron_ui::icons::SHIELD))
        .click();
    let start = std::time::Instant::now();
    h.run_steps(2);
    while h.state().security.web.data.is_none()
        && start.elapsed() < std::time::Duration::from_secs(20)
    {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    {
        let report = h
            .state()
            .security
            .web
            .data
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap();
        assert_eq!(report.page.status, 200);
    }
    h.get_by_label("Content-Security-Policy");
    h.get_by_label("Cookie “session”");
    h.get_by_label("without HttpOnly, SameSite");
    h.get_by_label("gives away Server: nginx/1.18.0");
    h.get_by_label_contains("add_header X-Frame-Options \"SAMEORIGIN\" always;");
    // The configuration for another server.
    h.get_by_label("Caddy").click();
    h.run();
    h.get_by_label_contains("X-Frame-Options \"SAMEORIGIN\"\n");
    h.get_by_label_contains("-Server");
    // What the model says.
    h.state_mut().security.web.ai =
        Some(vyron_ui::ai_job::AiJob::answered("Start with the **CSP**."));
    h.run();
    h.get_by_label_contains("Start with the");
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().security.web.open);
}

#[test]
fn game_studio_makes_a_game_shows_its_assets_and_saves_a_mechanic() {
    let base = temp("game-studio");
    let empty = base.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let mut h = harness(Options::default(), vec![Some(empty.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowGameStudio);
    let wait = |h: &mut Harness<'static, Workbench>| {
        let start = std::time::Instant::now();
        h.run_steps(2);
        while h.state().studios.game.reading()
            && start.elapsed() < std::time::Duration::from_secs(20)
        {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run_steps(2);
    };
    wait(&mut h);
    assert!(h.state().studios.game.open);
    h.get_by_label("Game Studio");
    h.get_by_label_contains("No game engine found in this folder");
    // A new game, from the Pygame template.
    h.get_by_label("New game").click();
    h.run_steps(2);
    h.get_by_label("Pygame").click();
    h.run_steps(2);
    h.state_mut().studios.game.name = "Sky Fox".into();
    h.state_mut().studios.game.folder = base.display().to_string();
    h.run_steps(2);
    h.get_by_label_contains("sky-fox");
    h.get_by_label(&format!(
        "{}  Create and open the game",
        vyron_ui::icons::ROCKET
    ))
    .click();
    h.run_steps(2);
    let game = base.join("sky-fox");
    assert!(game.join("main.py").is_file());
    assert!(
        std::fs::read_to_string(game.join("main.py"))
            .unwrap()
            .contains("pygame.display.set_caption(\"Sky Fox\")")
    );
    wait(&mut h);
    settle(&mut h);
    let data = h.state().studios.game.data.clone().expect("the game read");
    assert_eq!(
        data.engine,
        Some(vyron_ui::game_studio::game::Engine::Pygame)
    );
    // On Windows, `python3` is often the stub that opens the Store.
    let python = if cfg!(windows) { "python" } else { "python3" };
    assert_eq!(data.run, Some(format!("{python} main.py")));
    h.get_by_label("Pygame");
    // A sprite sheet nothing uses yet: four frames of one pixel.
    std::fs::create_dir_all(game.join("art")).unwrap();
    let png: [u8; 77] = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 249, 60, 15, 205, 0, 0, 0, 20, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240,
        31, 12, 25, 254, 3, 1, 195, 127, 0, 67, 205, 8, 248, 104, 90, 59, 110, 0, 0, 0, 0, 73, 69,
        78, 68, 174, 66, 96, 130,
    ];
    std::fs::write(game.join("art/fox.png"), png).unwrap();
    h.state_mut().run(CommandId::ShowGameStudio);
    wait(&mut h);
    h.get_by_label("Assets (1)").click();
    h.run_steps(2);
    h.get_by_label(&native("art/fox.png")).click();
    h.run_steps(2);
    h.get_by_label("Sprite sheet animator");
    h.state_mut().studios.game.grid = (4, 1);
    h.run_steps(2);
    h.get_by_label("Frame of 1 × 1 px · 4 frames");
    h.get_by_label_contains("1 unused");
    // The model writes a mechanic, saved as a file of the game.
    h.get_by_label("AI game designer").click();
    h.run_steps(2);
    h.get_by_label_contains("Describe a mechanic");
    h.state_mut().studios.game.ai = Some((
        vyron_ui::game_studio::Ask::Mechanic,
        vyron_ui::ai_job::AiJob::answered(
            "File: dash.py\n```python\ndef dash(player):\n    player.x += 40\n```\nCall it on Shift.",
        ),
    ));
    h.run_steps(2);
    h.get_by_label_contains("Call it on Shift");
    h.get_by_label(&format!("{}  Save as dash.py", vyron_ui::icons::SAVE))
        .click();
    h.run_steps(2);
    assert_eq!(
        std::fs::read_to_string(game.join("dash.py")).unwrap(),
        "def dash(player):\n    player.x += 40\n"
    );
    assert!(!h.state().studios.game.open);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn secret_history_finds_the_keys_deleted_from_the_code() {
    let dir = temp("secret-history");
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args([
                "-c",
                "user.name=Nora Petit",
                "-c",
                "user.email=nora@example.com",
            ])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
    };
    if git(&["init", "-q"]).is_none() {
        return;
    }
    let key = format!("{}{}", "AKIA", "Q3EGRTZKXMPN7W2B");
    std::fs::write(dir.join("settings.py"), format!("AWS_KEY = \"{key}\"\n")).unwrap();
    git(&["add", "-A"]).unwrap();
    git(&["commit", "-q", "-m", "Add the settings"]).unwrap();
    std::fs::write(
        dir.join("settings.py"),
        "AWS_KEY = os.environ[\"AWS_KEY\"]\n",
    )
    .unwrap();
    git(&["commit", "-q", "-am", "Read the key from the environment"]).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowSecretHistory);
    settle(&mut h);
    h.get_by_label("Secret History");
    h.get_by_label("Secrets: 1 in 2 commits");
    h.get_by_label("deleted, but in the history");
    h.get_by_label("settings.py:1");
    h.get_by_label_contains("Add the settings");
    // Never the whole key.
    assert!(h.query_by_label_contains(&key).is_none());
    h.get_by_label(&format!("{}  Copy the cleanup plan", vyron_ui::icons::COPY))
        .click();
    h.run_steps(2);
    h.get_by_label_contains("Copied to the clipboard");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().security.secret_history.open);
}

#[test]
fn threat_model_sorts_the_threats_into_stride_and_saves_them() {
    let dir = temp("threat-model");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/server.js"),
        "app.post('/login', (req, res) => {\n  check(req.body.password)\n})\n",
    )
    .unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowThreatModel);
    h.run_steps(2);
    h.get_by_label("Threat Model");
    h.get_by_label(&format!(
        "{}  Build the threat model",
        vyron_ui::icons::SPARKLE
    ));
    h.state_mut().security.threat_model.ai = Some(vyron_ui::ai_job::AiJob::answered(
        "The API is the only door.\n\
         - [S] [high] Login — passwords can be tried without limit — limit the attempts per account and per address (src/server.js:1)\n\
         - [I] [medium] Errors — stack traces reach the client — answer with a generic message\n\
         - [D] [low] API — large bodies fill the memory — cap the body size\n",
    ));
    h.run_steps(3);
    assert_eq!(h.state().security.threat_model.threats.len(), 3);
    h.get_by_label("Spoofing");
    h.get_by_label("passwords can be tried without limit");
    h.get_by_label("limit the attempts per account and per address");
    // A family alone.
    h.get_by_label("Denial of service").click();
    h.run_steps(2);
    assert!(
        h.query_by_label("passwords can be tried without limit")
            .is_none()
    );
    h.get_by_label("large bodies fill the memory");
    h.get_by_label("Denial of service").click();
    h.run_steps(2);
    h.get_by_label(&format!("{}  Save THREAT_MODEL.md", vyron_ui::icons::SAVE))
        .click();
    settle(&mut h);
    let saved = std::fs::read_to_string(dir.join("THREAT_MODEL.md")).unwrap();
    assert!(saved.contains("| S | Spoofing | 1 | 0 | 0 |"));
    assert!(saved.contains("Defence: cap the body size"));
    assert!(!h.state().security.threat_model.open);
    let doc = h.state().active_document().expect("the model opened");
    assert!(doc.path.as_ref().unwrap().ends_with("THREAT_MODEL.md"));
}

#[test]
fn security_lab_audits_a_site_of_ones_own() {
    let home = r#"<!doctype html><html><head><title>Shop</title></head><body>
        <a href="/about">About</a> <a href="/account/logout">Log out</a>
        <form method="get" action="/login"><input type="password" name="p"></form>
        </body></html>"#;
    let env = format!("APP_ENV=local\nSECRET_KEY={}\n", "z".repeat(12));
    let base = small_site(vec![
        ("/", home.to_owned(), "text/html"),
        (
            "/about",
            "<html><body><h1>About us</h1></body></html>".to_owned(),
            "text/html",
        ),
        ("/.env", env, "text/plain"),
    ]);
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut().run(CommandId::ShowSecurityLab);
    h.run();
    h.get_by_label("Security Lab");
    // A site elsewhere waits for the user to say it is theirs.
    h.state_mut().security.lab.url = "https://shop.example".into();
    h.run();
    h.get_by_label_contains("This site is mine");
    assert!(!h.state().security.lab.may_start());
    h.state_mut().security.lab.allowed = true;
    assert!(h.state().security.lab.may_start());
    h.state_mut().security.lab.allowed = false;
    // One's own, on this computer.
    h.state_mut().security.lab.url = format!("{base}/");
    h.run();
    assert!(h.state().security.lab.may_start());
    h.get_by_label(&format!("{}  Start", vyron_ui::icons::SHIELD))
        .click();
    let start = std::time::Instant::now();
    h.run_steps(2);
    while h.state().security.lab.running() && start.elapsed() < std::time::Duration::from_secs(30) {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run_steps(2);
    let lab = &h.state().security.lab;
    assert!(lab.exchanges.iter().all(|e| e.method == "GET"));
    assert!(
        lab.exchanges.iter().all(|e| !e.url.contains("logout")),
        "never logs out"
    );
    let ids: Vec<&str> = lab.issues.iter().map(|i| i.id).collect();
    for id in [
        "exposed_env",
        "password_get",
        "missing_csp",
        "version",
        "cookie",
    ] {
        assert!(ids.contains(&id), "{id} in {ids:?}");
    }
    h.get_by_label("Public .env file").click();
    h.run_steps(2);
    h.get_by_label_contains("change every secret it holds");
    h.get_by_label("CWE-538");
    // Every request, and its answer.
    h.get_by_label_contains("History (").click();
    h.run_steps(2);
    h.get_by_label_contains("/about").click();
    h.run_steps(2);
    h.get_by_label_contains("About us");
    // Tokens that follow each other are guessed.
    h.get_by_label("Tokens").click();
    h.run_steps(2);
    h.state_mut().security.lab.tokens_text = (1..=20)
        .map(|n| format!("sess{n:04}"))
        .collect::<Vec<_>>()
        .join("\n");
    h.run_steps(2);
    h.get_by_label("Measure").click();
    h.run_steps(2);
    h.get_by_label_contains("Guessable");
    // The report, in an editor.
    h.get_by_label(&format!("{}  Report", vyron_ui::icons::SAVE))
        .click();
    h.run_steps(2);
    assert!(!h.state().security.lab.open);
    let text = h.state().active_document().unwrap().buffer.text();
    assert!(text.starts_with("# Security report"), "{text}");
    assert!(text.contains("Public .env file") && text.contains("CWE-538"));
    // The tools can be turned off.
    h.state_mut()
        .change_settings(|s| s.layout.security_tools = false);
    h.state_mut().run(CommandId::ShowSecurityLab);
    h.run_steps(2);
    assert!(!h.state().security.lab.open);
}

#[test]
fn security_lab_has_a_title_and_advice_for_every_issue() {
    for strings in [
        &vyron_core::i18n::FR,
        &vyron_core::i18n::EN,
        &vyron_core::i18n::ES,
    ] {
        for id in vyron_security::seclab::IDS {
            let (title, advice) = vyron_ui::security_lab::texts(strings, id);
            assert!(!title.is_empty() && advice.len() > 40, "{id}");
        }
    }
}

#[test]
fn model_studio_reads_a_model_its_data_and_its_training() {
    let base = temp("model-studio");
    std::fs::create_dir_all(base.join("data")).unwrap();
    // A small safetensors file: two layers of 8 × 8 in F16.
    let mut tensors = Vec::new();
    for (i, name) in ["model.layers.0.mlp.weight", "model.layers.1.mlp.weight"]
        .iter()
        .enumerate()
    {
        tensors.push(format!(
            "\"{name}\":{{\"dtype\":\"F16\",\"shape\":[8,8],\"data_offsets\":[{},{}]}}",
            i * 128,
            (i + 1) * 128
        ));
    }
    let header = format!(
        "{{{},\"__metadata__\":{{\"format\":\"pt\"}}}}",
        tensors.join(",")
    );
    let mut bytes = (header.len() as u64).to_le_bytes().to_vec();
    bytes.extend(header.as_bytes());
    bytes.extend(vec![0u8; 256]);
    std::fs::write(base.join("model.safetensors"), bytes).unwrap();
    // A dataset with a duplicate, an email, and a line shared with validation.
    let line = |q: &str, a: &str| {
        format!(
            "{{\"messages\":[{{\"role\":\"user\",\"content\":\"{q}\"}},{{\"role\":\"assistant\",\"content\":\"{a}\"}}]}}"
        )
    };
    let train = [
        line("Hello", "Hi there"),
        line("Hello", "Hi there"),
        line("Write to me", "At nora@example.com"),
        line("Shared", "Line"),
    ]
    .join("\n");
    std::fs::write(base.join("data/train.jsonl"), train).unwrap();
    std::fs::write(base.join("data/valid.jsonl"), line("Shared", "Line")).unwrap();
    // A run whose evaluation loss rises again.
    let mut history = Vec::new();
    for step in 1..=12 {
        history.push(format!(
            "{{\"step\":{step},\"loss\":{}}}",
            2.0 - step as f64 * 0.15
        ));
        history.push(format!(
            "{{\"step\":{step},\"eval_loss\":{}}}",
            if step <= 6 {
                2.0 - step as f64 * 0.2
            } else {
                0.8 + (step - 6) as f64 * 0.1
            }
        ));
    }
    std::fs::write(
        base.join("trainer_state.json"),
        format!("{{\"log_history\":[{}]}}", history.join(",")),
    )
    .unwrap();

    let mut h = harness(Options::default(), vec![Some(base.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().run(CommandId::ShowModelStudio);
    h.run_steps(2);
    h.get_by_label("Model Studio");
    let found = h.state().studios.model.found.clone();
    let base = base.canonicalize().unwrap();
    assert_eq!(found.0, [base.join("model.safetensors")]);
    assert!(
        found.1.contains(&base.join("data/train.jsonl")),
        "{found:?}"
    );
    assert_eq!(found.2, [base.join("trainer_state.json")]);
    // The model.
    h.get_by_label("Read the model").click();
    let start = std::time::Instant::now();
    h.run_steps(2);
    while h.state().studios.model.reading() && start.elapsed() < std::time::Duration::from_secs(20)
    {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run_steps(2);
    let model = h.state().studios.model.model.clone().unwrap().unwrap();
    assert_eq!(model.parameters(), 128);
    h.get_by_label("safetensors");
    h.get_by_label_contains("Data only");
    // The memory it needs.
    h.get_by_label("Memory").click();
    h.run_steps(2);
    h.get_by_label("To answer (inference)");
    h.get_by_label("To train");
    // The data.
    h.get_by_label("Data").click();
    h.run_steps(2);
    h.state_mut().studios.model.data_path = base.join("data/train.jsonl").display().to_string();
    h.get_by_label("Check").click();
    h.run_steps(2);
    {
        let (report, shared) = h.state().studios.model.data.clone().unwrap().unwrap();
        assert_eq!(report.examples, 4);
        assert!(
            report
                .faults
                .contains_key(&vyron_ui::model_studio::ml_data::Fault::Duplicate)
        );
        assert_eq!(shared.unwrap().1.len(), 1);
    }
    h.get_by_label("Duplicate · 1");
    h.get_by_label("Email addresses · 1");
    h.get_by_label("Leak between training and evaluation");
    // The training run.
    h.get_by_label("Training").click();
    h.run_steps(2);
    h.get_by_label("Read").click();
    h.run_steps(2);
    h.get_by_label_contains("Overfitting");
    // A new project.
    h.get_by_label("New project").click();
    h.run_steps(2);
    h.state_mut().studios.model.name = "Tiny Helper".into();
    h.run_steps(2);
    h.get_by_label_contains("tiny-helper/");
    h.get_by_label(&format!("{}  Create", vyron_ui::icons::ADD))
        .click();
    h.run_steps(2);
    assert!(base.join("tiny-helper/Modelfile").is_file());
    h.key_press(Key::Escape);
    h.run();
}

#[test]
fn security_toolkit_has_a_title_for_every_finding() {
    for strings in [
        &vyron_core::i18n::FR,
        &vyron_core::i18n::EN,
        &vyron_core::i18n::ES,
    ] {
        for id in vyron_ui::security_toolkit::toolkit::IDS {
            let (title, advice) = vyron_ui::security_toolkit::texts(strings, id);
            assert!(!title.is_empty(), "{id}");
            let good = id.ends_with("_ok") || ["tls_trusted", "tls_valid"].contains(&id);
            assert!(good || advice.len() > 40, "{id}");
        }
        for w in vyron_ui::security_toolkit::toolkit::PASSWORD_WARNINGS {
            assert!(
                !vyron_ui::security_toolkit::warning_text(strings, w).is_empty(),
                "{w}"
            );
        }
    }
    let t = &vyron_core::i18n::EN;
    assert_eq!(
        vyron_ui::security_toolkit::duration_text(t, 0.2),
        "instantly"
    );
    assert_eq!(
        vyron_ui::security_toolkit::duration_text(t, 7200.0),
        "2 hours"
    );
    assert_eq!(
        vyron_ui::security_toolkit::duration_text(t, 1e30),
        "centuries"
    );
}

#[test]
fn security_toolkit_scans_measures_and_recognises() {
    // A service of this computer, that says what it is.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            use std::io::Write;
            let _ = s.write_all(b"220 demo-ftpd ready\r\n");
        }
    });
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut().run(CommandId::ShowSecurityToolkit);
    h.run();
    h.get_by_label("Security Toolkit");
    // A machine elsewhere waits for the user to say it is theirs.
    h.state_mut().security.toolkit.target = "server.example.com".into();
    h.run();
    h.get_by_label_contains("This site is mine");
    assert!(!h.state().security.toolkit.may_scan());
    h.state_mut().security.toolkit.allowed = true;
    assert!(h.state().security.toolkit.may_scan());
    h.state_mut().security.toolkit.allowed = false;
    // This computer: no question asked.
    h.state_mut().security.toolkit.target = "127.0.0.1".into();
    h.state_mut().security.toolkit.ports = format!("{port},1");
    h.run();
    assert!(h.state().security.toolkit.may_scan());
    h.get_by_label(&format!("{}  Scan", vyron_ui::icons::SHIELD))
        .click();
    let start = std::time::Instant::now();
    h.run_steps(2);
    while h.state().security.toolkit.scanning()
        && start.elapsed() < std::time::Duration::from_secs(20)
    {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run_steps(2);
    let open = &h.state().security.toolkit.open_ports;
    assert_eq!(open.len(), 1, "{open:?}");
    assert_eq!(open[0].port, port);
    h.get_by_label("220 demo-ftpd ready");
    h.get_by_label_contains("1 open port out of 2 tried");

    // A password measured, never kept.
    h.get_by_label("Passwords").click();
    h.run();
    h.state_mut().security.toolkit.password = "Soleil2024".into();
    h.run();
    h.get_by_label("Very weak");
    h.get_by_label_contains("Contains a year");
    h.get_by_label("Password").click();
    h.run();
    let made = h.state().security.toolkit.generated.clone();
    assert_eq!(made.chars().count(), 20);
    h.get_by_label("Measure").click();
    h.run();
    h.get_by_label("Very strong");

    // Hashes recognised, checksums compared.
    h.get_by_label("Hashes").click();
    h.run();
    h.state_mut().security.toolkit.hash = "5f4dcc3b5aa765d61d8327deb882cf99".into();
    h.run();
    h.get_by_label("MD5");
    h.get_by_label_contains("never for passwords");
    h.state_mut().security.toolkit.sums =
        Some(vyron_ui::security_toolkit::toolkit::hashes::sums(b"abc"));
    h.state_mut().security.toolkit.expected =
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into();
    h.run();
    h.get_by_label_contains("Matches (SHA-256)");

    // The tools can be turned off.
    h.state_mut()
        .change_settings(|s| s.layout.security_tools = false);
    h.state_mut().security.toolkit.open = false;
    h.state_mut().run(CommandId::ShowSecurityToolkit);
    h.run_steps(2);
    assert!(!h.state().security.toolkit.open);
}

#[test]
fn security_toolkit_reads_mail_headers_and_keys() {
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut().run(CommandId::ShowSecurityToolkit);
    h.run();
    // A doubtful e-mail, pasted as the mail app shows it.
    h.get_by_label("E-mail headers").click();
    h.run();
    h.event(Event::Paste(
        "Received: from mx.bank-secure.example (mx.bank-secure.example [203.0.113.9])\n\
         \tby mx.example.org; Tue, 3 Nov 2026 10:00:40 +0100\n\
         Authentication-Results: mx.example.org; spf=softfail; dkim=none; dmarc=fail\n\
         From: \"support@bank.example\" <alert@bank-secure.example>\n\
         Reply-To: pay@other.example\n\
         Subject: Urgent\n\
         Date: Tue, 3 Nov 2026 10:00:30 +0100\n"
            .into(),
    ));
    h.run();
    let headers = h.state().security.toolkit.headers.clone().expect("read");
    assert_eq!(headers.from, "alert@bank-secure.example");
    assert_eq!(headers.hops.len(), 1);
    h.get_by_label("The route of the message");
    h.get_by_label("The name shown imitates another address");
    h.get_by_label("Replies go to another domain");
    h.get_by_label("DMARC did not pass: the sender shown is not proven");
    h.get_by_label("DMARC: fail");
    h.get_by_label("+10 s");
    let report =
        vyron_ui::security_toolkit::report(&h.state().security.toolkit, &vyron_core::i18n::EN);
    assert!(report.contains("pay@other.example"), "{report}");

    // A key without a passphrase: flagged, and forgotten on closing.
    h.get_by_label("Keys & certificates").click();
    h.run();
    let label = ["OPENSSH", "PRIVATE", "KEY"].join(" ");
    // "openssh-key-v1", then the cipher: "none".
    let body = "b3BlbnNzaC1rZXktdjEAAAAABG5vbmU=";
    h.event(Event::Paste(format!(
        "-----BEGIN {label}-----\n{body}\n-----END {label}-----\n"
    )));
    h.run();
    assert_eq!(h.state().security.toolkit.key_items.len(), 1);
    h.get_by_label("A private key without a passphrase");
    let report =
        vyron_ui::security_toolkit::report(&h.state().security.toolkit, &vyron_core::i18n::EN);
    assert!(!report.contains(body), "the key itself is never sent");
    h.state_mut().run(CommandId::ShowSecurityToolkit);
    h.run();
    h.get_by_label("Close").click();
    h.run();
    assert!(h.state().security.toolkit.keys.is_empty());
    assert!(h.state().security.toolkit.key_items.is_empty());
}

#[test]
fn security_toolkit_finds_attack_traces_in_logs() {
    let mut log = String::new();
    for i in 0..15 {
        log.push_str(&format!(
            "Dec  7 03:12:{i:02} vps sshd[811]: Failed password for invalid user admin{i} from 203.0.113.50 port 4122 ssh2\n"
        ));
    }
    for _ in 0..6 {
        log.push_str("Dec  7 04:00:01 vps sshd[900]: Failed password for root from 198.51.100.9 port 5000 ssh2\n");
    }
    log.push_str("Dec  7 04:00:09 vps sshd[900]: Accepted password for root from 198.51.100.9 port 5001 ssh2\n");
    log.push_str("203.0.113.7 - - [07/Dec/2026:10:00:00 +0000] \"GET /.env HTTP/1.1\" 200 512 \"-\" \"Mozilla/5.0\"\n");
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut().run(CommandId::ShowSecurityToolkit);
    h.run();
    h.get_by_label("Attack traces").click();
    h.run();
    h.event(Event::Paste(log));
    h.run();
    let (_, report) = h
        .state()
        .security
        .toolkit
        .traces_report
        .clone()
        .expect("read");
    assert_eq!(report.auth_lines, 22);
    assert_eq!(report.web_lines, 1);
    h.get_by_label("A login succeeded after many failures");
    h.get_by_label("Passwords tried in bursts on SSH");
    h.get_by_label("The server served a file that should have stayed secret");
    // In the list of addresses, and in the finding of the root login.
    assert_eq!(h.get_all_by_label("198.51.100.9").count(), 2);
    h.get_by_label("Block these addresses");
    let rules = vyron_ui::security_toolkit::toolkit::traces::block_rules(&report);
    assert!(rules.contains("deny from 203.0.113.50"), "{rules}");
    let text =
        vyron_ui::security_toolkit::report(&h.state().security.toolkit, &vyron_core::i18n::EN);
    assert!(text.contains("198.51.100.9"), "{text}");
    // The rules, in the editor, to read before running them.
    h.get_by_label("Open in the editor").scroll_to_me();
    h.run();
    h.get_by_label("Open in the editor").click();
    h.run();
    assert!(!h.state().security.toolkit.open);
}

#[test]
fn a_notebook_shows_its_cells_runs_them_and_saves() {
    let dir = temp("notebook");
    let path = dir.join("sales.ipynb");
    std::fs::write(
        &path,
        r##"{
 "cells": [
  {"cell_type": "markdown", "id": "a", "metadata": {}, "source": ["# Sales of Nora"]},
  {"cell_type": "code", "id": "b", "metadata": {}, "execution_count": null,
   "outputs": [], "source": ["print(6 * 7)"]}
 ],
 "metadata": {"kernelspec": {"name": "python3", "display_name": "Python 3", "language": "python"}},
 "nbformat": 4,
 "nbformat_minor": 5
}
"##,
    )
    .unwrap();
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut()
        .open_path(std::fs::canonicalize(&path).unwrap());
    settle(&mut h);
    // The cells, not the JSON: the title is drawn, the toolbar is there.
    assert!(h.query_by_label_contains("Sales of Nora").is_some());
    assert!(h.query_by_label_contains("Run All").is_some());
    // A text cell more, after the selected one, then saved: the file is
    // still a notebook.
    h.get_by_label(&format!("{}  Text", vyron_ui::icons::ADD))
        .click();
    settle(&mut h);
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let cells = saved["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 3);
    assert_eq!(cells[1]["cell_type"], "markdown");
    assert_eq!(cells[2]["source"][0], "print(6 * 7)");
    assert_eq!(saved["nbformat"], 4);
    assert_eq!(saved["metadata"]["kernelspec"]["name"], "python3");

    // With a Python on this machine, the code runs and its output is kept.
    let python = ["python3", "python"].into_iter().any(|p| {
        std::process::Command::new(p)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    });
    if !python {
        return;
    }
    // "42" may already be on screen elsewhere (a path, a time): the output
    // is one more.
    let fours =
        |h: &egui_kittest::Harness<'_, Workbench>| h.query_all_by_label_contains("42").count();
    let before = fours(&h);
    h.get_by_label_contains("Run All").click();
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(30)
        && (fours(&h) <= before || h.query_by_label("[1]").is_none())
    {
        std::thread::sleep(std::time::Duration::from_millis(50));
        // A step, not a run: the spinner turns while Python works.
        h.step();
    }
    assert!(fours(&h) > before, "the cell ran");
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let code = &saved["cells"][2];
    assert_eq!(code["execution_count"], 1);
    assert_eq!(code["outputs"][0]["output_type"], "stream");
    assert_eq!(code["outputs"][0]["text"][0], "42\n");
}

#[test]
fn the_cells_of_a_folder_not_trusted_do_not_run() {
    let dir = temp("notebook-held");
    let path = dir.join("sales.ipynb");
    let cell = r#"{"cell_type": "code", "metadata": {}, "execution_count": null,
        "outputs": [], "source": ["print(6 * 7)"]}"#;
    let text = format!(
        r#"{{"cells": [{cell}], "metadata": {{"kernelspec": {{"name": "python3",
        "display_name": "Python 3", "language": "python"}}}}, "nbformat": 4, "nbformat_minor": 5}}"#
    );
    std::fs::write(&path, text).unwrap();
    let options = Options {
        trust_folders: true,
        folder: Some(dir.clone()),
        files: vec![path],
        ..Options::default()
    };
    let mut h = harness(options, Vec::new());
    settle(&mut h);
    assert!(h.state().is_restricted());
    h.get_by_label_contains("Run All").click();
    settle(&mut h);
    let said = h.state().message().map(|m| m.text.clone());
    assert_eq!(said.as_deref(), Some(Locale::En.strings().trust_first));
    // No Python was started for it: not even looked for.
    h.get_by_label(Locale::En.strings().nb_not_started);
    assert!(h.query_by_label("[*]").is_none());
}

#[test]
fn the_live_preview_serves_the_page_as_it_is_typed() {
    let dir = temp("live-preview");
    let page = dir.join("index.html");
    std::fs::write(&page, "<html><body><h1>Nora</h1>\n</body></html>\n").unwrap();
    let mut h = harness(Options::default(), Vec::new());
    h.state_mut()
        .open_path(std::fs::canonicalize(&page).unwrap());
    settle(&mut h);
    h.state_mut().run(CommandId::LivePreview);
    settle(&mut h);
    let said = h.state().message().unwrap().text.clone();
    let url = said
        .split_whitespace()
        .find(|w| w.starts_with("http://127.0.0.1:"))
        .unwrap_or_else(|| panic!("{said}"))
        .to_owned();
    let get = |url: &str| -> String {
        use std::io::{Read, Write};
        let rest = url.trim_start_matches("http://");
        let (host, path) = rest.split_once('/').unwrap();
        let mut s = std::net::TcpStream::connect(host).unwrap();
        write!(
            s,
            "GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut text = String::new();
        s.read_to_string(&mut text).unwrap();
        text
    };
    let first = get(&url);
    assert!(first.contains("<h1>Nora</h1>"), "{first}");
    assert!(
        first.contains("/__vyron/live"),
        "the page listens for changes"
    );
    // Typed, not saved: the page has it.
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.event(Event::Text("<p>Petit</p>".into()));
    let start = std::time::Instant::now();
    while !get(&url).contains("<p>Petit</p>") {
        assert!(start.elapsed().as_secs() < 10, "the page follows the text");
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.step();
    }
    assert!(!std::fs::read_to_string(&page).unwrap().contains("Petit"));
    h.state_mut().run(CommandId::StopLivePreview);
    settle(&mut h);
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("stopped"), "{said}");
}

#[test]
fn a_picture_opens_in_the_image_viewer() {
    let dir = temp("image");
    let mut picture = image::RgbaImage::new(4, 3);
    picture.put_pixel(1, 1, image::Rgba([200, 10, 10, 255]));
    picture.save(dir.join("a.png")).unwrap();
    image::RgbaImage::new(7, 5).save(dir.join("b.png")).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("a.png"));
    settle(&mut h);

    // Not a tab: the viewer, with what the picture is.
    assert!(h.state().active_document().is_none());
    assert!(h.state().files.image.is_open());
    h.get_by_label("4 × 3");
    h.get_by_label_contains("a.png  ·  1 / 2");
    let d = h.state().files.image.image.as_ref().unwrap();
    assert_eq!(d.pixel(1, 1), Some([200, 10, 10, 255]));

    // The next picture of the folder, and back with the arrow.
    h.get_by_label("Next Picture (→)").click();
    settle(&mut h);
    h.get_by_label("7 × 5");
    h.key_press(Key::ArrowLeft);
    settle(&mut h);
    h.get_by_label("4 × 3");

    // At actual size, then fitted again.
    h.get_by_role_and_label(Role::Button, "1:1").click();
    h.run();
    assert_eq!(h.state().files.image.zoom, Some(1.0));
    h.get_by_role_and_label(Role::Button, "Fit").click();
    h.run();
    assert_eq!(h.state().files.image.zoom, None);

    h.get_by_role_and_label(Role::Button, "Close").click();
    h.run();
    assert!(!h.state().files.image.is_open());
}

#[test]
fn a_binary_file_is_shown_byte_by_byte() {
    let dir = temp("hex");
    let mut data = vec![0u8; 4096];
    data[..4].copy_from_slice(b"\x7fELF");
    data[0x1F0..0x1F4].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    data[0x300..0x305].copy_from_slice(b"hello");
    std::fs::write(dir.join("program.bin"), &data).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    h.state_mut().open_path(dir.join("program.bin"));
    settle(&mut h);
    assert!(h.state().everyday.hex.is_open());
    h.get_by_label_contains("4096 bytes");
    h.get_by_label_contains("00000000  7F 45 4C 46");
    h.get_by_label_contains("Click a byte");

    // To an offset typed in hex.
    h.state_mut().everyday.hex.goto = "0x1F0".into();
    h.get_all_by_role(Role::TextInput).next().unwrap().click();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().everyday.hex.selected, Some(0x1F0));
    h.get_by_label("0x1F0  (496)");
    h.get_by_label("3735928559");

    // Bytes then text are found after the byte chosen.
    h.state_mut().everyday.hex.selected = Some(0);
    h.state_mut().everyday.hex.query = "DE AD BE EF".into();
    h.get_by_role_and_label(Role::Button, "Next").click();
    settle(&mut h);
    assert_eq!(h.state().everyday.hex.selected, Some(0x1F0));
    h.get_by_label("Found at 0x1F0");
    h.state_mut().everyday.hex.query = "hello".into();
    h.get_by_role_and_label(Role::Button, "Next").click();
    settle(&mut h);
    assert_eq!(h.state().everyday.hex.selected, Some(0x300));
    h.state_mut().everyday.hex.query = "nowhere".into();
    h.get_by_role_and_label(Role::Button, "Next").click();
    settle(&mut h);
    h.get_by_label("Not found in the file.");
    // The arrows move the byte chosen.
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(h.state().everyday.hex.selected, Some(0x310));

    // A text file can be opened in it too.
    std::fs::write(dir.join("notes.txt"), "abc").unwrap();
    h.get_by_role_and_label(Role::Button, "Close").click();
    h.run();
    h.state_mut().open_path(dir.join("notes.txt"));
    settle(&mut h);
    h.state_mut().run(CommandId::OpenInHexViewer);
    h.run();
    h.get_by_label_contains("3 bytes");
}

#[test]
fn what_an_extension_logs_shows_in_its_card_even_when_it_fails() {
    let config = temp("extension-log");
    let paths = Paths::under(&config, &config);
    let folder = logging_extension(&config);
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            ..Options::default()
        },
        vec![Some(folder)],
    );
    h.state_mut().run(CommandId::InstallExtension);
    settle(&mut h);
    h.get_by_label("Allow and install").click();
    h.run();
    h.get_by_label("INSTALLED · 1");
    assert!(h.query_by_label_contains("Log · ").is_none());

    // It fails: what it logged before is kept, in its card. The message
    // of the install starts with its name too (“Logger” 1.0 installed.):
    // the wait is for the error itself, or it could end before the run.
    let failed = |wb: &Workbench| {
        wb.message()
            .is_some_and(|m| m.text.starts_with("“Logger”:"))
    };
    assert!(
        h.state()
            .message()
            .is_some_and(|m| m.text.starts_with("“Logger”"))
    );
    assert!(!failed(h.state()));
    palette_run(&mut h, "log and fail");
    wait_for_extension(&mut h, failed);
    h.get_by_label("Log · 1 line").click();
    h.run();
    h.get_by_label("Nora Petit was here");

    // It answers: one more line.
    palette_run(&mut h, "log and answer");
    wait_for_extension(&mut h, |wb| {
        wb.message().is_some_and(|m| m.text == "Logger · Done")
    });
    h.get_by_label("Log · 2 lines");
    assert_eq!(h.get_all_by_label("Nora Petit was here").count(), 2);

    // Cleared, it is gone.
    h.get_by_label("Clear the log").click();
    h.run();
    assert!(h.query_by_label_contains("Log · ").is_none());
}

#[test]
fn an_extension_in_rythme_is_installed_run_and_refused_with_its_line() {
    let config = temp("extensions-rythme");
    let paths = Paths::under(&config, &config);
    // The one of the catalog, with a mistake in its program.
    let wrong = temp("extension-wrong");
    let lists = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/lists");
    std::fs::copy(lists.join("extension.toml"), wrong.join("extension.toml")).unwrap();
    std::fs::write(
        wrong.join("main.ry"),
        "fn run(cx) =\n  cx.command + nowhere\n",
    )
    .unwrap();
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            ..Options::default()
        },
        vec![Some(wrong), Some(lists)],
    );
    h.state_mut().run(CommandId::ShowExtensions);
    h.step();
    settle(&mut h);

    // In the language of the interface, whole.
    h.state_mut()
        .change_settings(|s| s.appearance.locale = Some(Locale::Fr));
    h.state_mut().run(CommandId::InstallExtension);
    settle(&mut h);
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("main.ry:2:16: nom inconnu"), "{said}");
    h.state_mut()
        .change_settings(|s| s.appearance.locale = Some(Locale::En));
    h.run();
    h.get_by_label("INSTALLED · 0");

    h.state_mut().run(CommandId::InstallExtension);
    settle(&mut h);
    h.get_by_label("Install “Lists”?");
    h.get_by_label("Allow and install").click();
    h.run();
    h.get_by_label("INSTALLED · 1");
    assert!(paths.extensions.join("vyron.lists/main.ry").is_file());

    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Paste("red\nblue\n".into()));
    h.run();
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.select(0, 9);
    palette_run(&mut h, "lines to a list for sql");
    wait_for_extension(&mut h, |wb| {
        wb.active_document().unwrap().buffer.text() == "'red', 'blue'\n"
    });
}

/// An extension that counts its commands, in all and in this project.
const COUNTER: [(&str, &str); 2] = [
    (
        "extension.toml",
        "id = \"nora.counter\"\nname = \"Counter\"\nversion = \"1.0.0\"\napi = \"1.2\"\n\
         main = \"main.ry\"\npermissions = [\"notify\", \"storage\"]\n\n\
         [[commands]]\nid = \"count\"\ntitle = \"Count once more\"\n",
    ),
    (
        "main.ry",
        r#"
fn more(kept) = match kept
  Some(n) -> unwrap(parse_int(n)) + 1
  None -> 1
end

fn run(cx)
  all = more(cx.kept("count"))
  here = more(cx.kept_here("count"))
  unwrap(cx.keep("count" "{all}"))
  unwrap(cx.keep_here("count" "{here}"))
  {notify: "{all} in all, {here} here"}
end
"#,
    ),
];

#[test]
fn what_an_extension_keeps_is_told_kept_apart_and_erased_when_asked() {
    let config = temp("extension-keeps");
    let paths = Paths::under(&config, &config);
    let source = temp("extension-counter");
    for (name, text) in COUNTER {
        std::fs::write(source.join(name), text).unwrap();
    }
    let options = || Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    let mut h = harness(options(), vec![Some(source)]);
    let projects = ["one", "two"].map(|name| temp(&format!("extension-in-{name}")));
    let count = |h: &mut Harness<Workbench>, says: &str| {
        palette_run(h, "count once more");
        let says = format!("Counter · {says}");
        wait_for_extension(h, |wb| wb.message().is_some_and(|m| m.text == says));
    };
    h.state_mut().open_path(projects[0].clone());
    settle(&mut h);
    h.state_mut().run(CommandId::InstallExtension);
    settle(&mut h);
    // It is asked for, in plain words.
    h.get_by_label_contains("Keep data on this computer, apart from that of the others");
    h.get_by_label("Allow and install").click();
    settle(&mut h);
    assert!(h.query_by_label_contains("Keeps ").is_none());
    count(&mut h, "1 in all, 1 here");
    count(&mut h, "2 in all, 2 here");

    // Another project has its own; after a restart, all is found again.
    h.state_mut().open_path(projects[1].clone());
    settle(&mut h);
    count(&mut h, "3 in all, 1 here");
    drop(h);
    let mut h = harness(options(), Vec::new());
    h.state_mut().open_path(projects[0].clone());
    settle(&mut h);
    count(&mut h, "4 in all, 3 here");

    // Its card says how much; it is erased once agreed to.
    h.state_mut().run(CommandId::ShowExtensions);
    settle(&mut h);
    h.get_by_label_contains("Keeps ");
    h.get_by_label("Erase its data…").click();
    h.run();
    h.get_by_label("Erase what “Counter” keeps?");
    h.get_by_label("Cancel").click();
    h.run();
    count(&mut h, "5 in all, 4 here");
    settle(&mut h);
    h.get_by_label("Erase its data…").click();
    h.run();
    h.get_by_label("Erase").click();
    h.run();
    assert!(h.query_by_label_contains("Keeps ").is_none());
    count(&mut h, "1 in all, 1 here");
    settle(&mut h);

    // Uninstalled, it takes all with it, and says so before.
    let kept = paths.extensions.with_file_name("extensions-kept");
    assert!(kept.join("nora.counter/everywhere.toml").is_file());
    h.get_by_label("Uninstall").click();
    h.run();
    h.get_by_label("Uninstall “Counter”?");
    assert!(paths.extensions.join("nora.counter").is_dir());
    let question = h.get_all_by_label("Uninstall").last().unwrap();
    question.click();
    h.run();
    assert!(!paths.extensions.join("nora.counter").exists());
    assert!(!kept.join("nora.counter").exists());
}

#[test]
fn an_extension_tidies_what_the_person_saves_once_they_agreed() {
    let config = temp("extension-tidies");
    let paths = Paths::under(&config, &config);
    let source = temp("extension-tidy");
    let manifest = "id = \"nora.tidy\"\nname = \"Tidy\"\nversion = \"1.0.0\"\n\
         api = \"1.3\"\nmain = \"main.ry\"\n\
         permissions = [\"editor.read\", \"editor.write\", \"notify\", \"on.save\"]\n\n\
         [[commands]]\nid = \"tidy\"\ntitle = \"Tidy the shopping list\"\n\
         on = [\"save\"]\nlanguages = [\"text\"]\n";
    std::fs::write(source.join("extension.toml"), manifest).unwrap();
    let program = "fn run(cx)\n  if contains(cx.selection \"?\") then return Err(\"what is ?\")\n  \
         {replace: replace(cx.selection \"- \" \"* \") notify: \"tidied\"}\nend\n";
    std::fs::write(source.join("main.ry"), program).unwrap();
    let project = temp("extension-tidied");
    let list = project.join("list.txt");
    std::fs::write(&list, "- milk\n").unwrap();

    let mut h = harness(
        Options {
            paths: Some(paths),
            folder: Some(project),
            ..Options::default()
        },
        vec![Some(source)],
    );
    settle(&mut h);
    h.state_mut().run(CommandId::InstallExtension);
    settle(&mut h);
    h.get_by_label("Install “Tidy”?");
    h.get_by_label_contains("Run by itself when you save a file");
    h.get_by_label_contains("is saved at once. Undo takes it back.");
    h.get_by_label("Allow and install").click();
    settle(&mut h);

    h.state_mut().open_path(list.clone());
    settle(&mut h);
    h.event(Event::Paste("- tea\n".into()));
    h.run();
    h.state_mut().run(CommandId::Save);
    let on_disk = || std::fs::read_to_string(&list).unwrap();
    wait_for_extension(&mut h, |_| on_disk() == "* tea\n* milk\n");
    settle(&mut h);
    assert_eq!(h.state().message().unwrap().text, "Tidy · tidied");
    let document = h.state().active_document().unwrap();
    assert!(!document.is_dirty());
    // Between two lines that changed, the caret did not move.
    assert_eq!(document.buffer.caret_position(), (1, 0));

    // It fails: the file is saved, and the third time it is put aside.
    for times in 1..=3 {
        h.event(Event::Paste("?".into()));
        h.run();
        h.state_mut().run(CommandId::Save);
        wait_for_extension(&mut h, |wb| {
            wb.message().is_some_and(|m| m.text.contains("what is ?"))
        });
        settle(&mut h);
        assert_eq!(on_disk().matches('?').count(), times);
        let aside = h.query_by_label_contains("No longer runs by itself:");
        assert_eq!(aside.is_some(), times == 3);
    }
    h.get_by_label("Take it back").click();
    settle(&mut h);
    let aside = h.query_by_label_contains("No longer runs by itself:");
    assert!(aside.is_none());
}

/// What an extension finds is underlined in the text and listed among the
/// problems, under its name, beside what the language servers say. It follows
/// what it says next, and goes with the document, the project and itself.
#[test]
fn what_an_extension_finds_is_shown_where_it_is() {
    let config = temp("extension-finds");
    let source = temp("extension-watch");
    let manifest = "id = \"nora.watch\"\nname = \"Watch\"\nversion = \"1.0.0\"\n\
         api = \"1.5\"\nmain = \"main.ry\"\n\
         permissions = [\"editor.read\", \"on.save\", \"project.read\"]\n\n\
         [[commands]]\nid = \"check\"\ntitle = \"Look for what is left\"\non = [\"save\"]\n";
    std::fs::write(source.join("extension.toml"), manifest).unwrap();
    // One in the document, one in another file, one outside of the project.
    let program = "fn run(cx)\n  numbered = enumerate(lines(cx.text))\n  \
         left = filter(numbered fn(one) = contains(one[1] \"LEFT\"))\n  \
         here = map(left fn(one) = {line: one[0] + 1 text: \"This is left\"})\n  \
         there = map(left fn(one) = {file: \"other.txt\" line: 2 text: \"Left because of it\"})\n  \
         out = map(left fn(one) = {file: \"../out.txt\" line: 1 text: \"Outside\"})\n  \
         {problems: here + there + out}\nend\n";
    std::fs::write(source.join("main.ry"), program).unwrap();
    let project = temp("extension-finds-in");
    let first = project.join("first.json");
    std::fs::write(&first, "{\n  \"é\": \"LEFT\",\n  \"b\": 1\n}\n").unwrap();
    std::fs::write(project.join("other.txt"), "one\n    two\n").unwrap();

    let mut h = harness(
        Options {
            paths: Some(Paths::under(&config, &config)),
            folder: Some(project.clone()),
            ..Options::default()
        },
        vec![Some(source)],
    );
    settle(&mut h);
    h.state_mut().run(CommandId::InstallExtension);
    settle(&mut h);
    h.get_by_label("Allow and install").click();
    settle(&mut h);
    h.state_mut().open_path(first.clone());
    settle(&mut h);

    // Its line without the blanks before it, counted as the text is.
    palette_run(&mut h, "look for what is left");
    wait_for_extension(&mut h, |wb| wb.problem_counts() == (0, 2));
    let marked = |h: &Harness<'static, Workbench>| -> Vec<(String, String)> {
        let doc = h.state().active_document().unwrap();
        (doc.view.marks.iter())
            .map(|m| {
                let text = doc.buffer.rope().slice(m.range.start, m.range.end);
                (text, m.message.clone())
            })
            .collect()
    };
    let here = ("\"é\": \"LEFT\",".to_owned(), "This is left".to_owned());
    assert_eq!(marked(&h), [here]);
    // Said, all three of them, in the status bar.
    let said = h.state().message().unwrap().text.clone();
    assert!(said.starts_with("Watch · 3 "), "{said}");

    // In the list, under its name; a click leads there.
    h.state_mut().run(CommandId::ShowProblems);
    settle(&mut h);
    h.get_by_label_contains("This is left   Watch  [2:3]");
    h.get_by_label_contains("Left because of it   Watch  [2:1]")
        .click();
    settle(&mut h);
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.title(), "other.txt");
    assert_eq!(doc.buffer.caret_position().0, 1);
    h.state_mut().open_path(first.clone());
    settle(&mut h);

    // What is found without it comes and goes beside.
    h.state_mut().run(CommandId::SelectAll);
    h.event(Event::Paste("{\n  \"LEFT\": True\n}\n".into()));
    h.run_steps(3);
    assert_eq!(h.state().problem_counts(), (1, 2));

    // Saved: what it says now takes the place of what it said.
    h.state_mut().run(CommandId::Save);
    let line = ("\"LEFT\": True".to_owned(), "This is left".to_owned());
    let start = Instant::now();
    while !marked(&h).contains(&line) {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "{:?}",
            marked(&h)
        );
        wait(&mut h, 10);
    }
    assert_eq!(h.state().problem_counts(), (1, 2));
    h.state_mut().run(CommandId::SelectAll);
    h.event(Event::Paste("{\n  \"a\": 1\n}\n".into()));
    h.run();
    h.state_mut().run(CommandId::Save);
    wait_for_extension(&mut h, |wb| wb.problem_counts() == (0, 0));
    assert_eq!(marked(&h), []);

    // Closed, turned off, or in another project: nothing more of it.
    let again = |h: &mut Harness<'static, Workbench>| {
        h.state_mut().open_path(first.clone());
        settle(h);
        h.state_mut().run(CommandId::SelectAll);
        h.event(Event::Paste("{\"LEFT\": 1}\n".into()));
        h.run();
        h.state_mut().run(CommandId::Save);
        wait_for_extension(h, |wb| wb.problem_counts() == (0, 2));
    };
    again(&mut h);
    h.state_mut().run(CommandId::CloseTab);
    h.run_steps(3);
    assert_eq!(h.state().problem_counts(), (0, 0));
    again(&mut h);
    h.state_mut().run(CommandId::ShowExtensions);
    settle(&mut h);
    h.get_by_label("Enabled Watch").click();
    h.run_steps(3);
    assert_eq!(h.state().problem_counts(), (0, 0));
    h.get_by_label("Enabled Watch").click();
    h.run_steps(3);
    again(&mut h);
    h.state_mut().open_path(temp("extension-finds-elsewhere"));
    settle(&mut h);
    assert_eq!(h.state().problem_counts(), (0, 0));
}

/// What says its exact place is underlined there and nowhere else, whatever
/// the characters before it, and with how serious it is.
#[test]
fn an_extension_says_the_exact_place_and_how_serious() {
    let config = temp("extension-exact");
    let source = temp("extension-exact-from");
    let manifest = "id = \"nora.exact\"\nname = \"Exact\"\nversion = \"1.0.0\"\n\
         api = \"1.9\"\nmain = \"main.ry\"\npermissions = [\"editor.read\"]\n\n\
         [[commands]]\nid = \"check\"\ntitle = \"Look exactly\"\n";
    std::fs::write(source.join("extension.toml"), manifest).unwrap();
    let program = "fn run(cx) = {problems: [\n  \
         {line: 1 from: 4 to: 8 kind: \"error\" text: \"A word\"}\n  \
         {line: 2 from: 3 kind: \"info\" text: \"To the end\"}\n  \
         {line: 2 from: 90 to: 95 text: \"Further than the line\"}\n]}\n";
    std::fs::write(source.join("main.ry"), program).unwrap();
    let project = temp("extension-exact-in");
    let file = project.join("notes.txt");
    std::fs::write(&file, "😀é milk\n  bread\n").unwrap();
    let mut h = harness(
        Options {
            paths: Some(Paths::under(&config, &config)),
            folder: Some(project),
            ..Options::default()
        },
        vec![Some(source)],
    );
    settle(&mut h);
    h.state_mut().run(CommandId::InstallExtension);
    settle(&mut h);
    h.get_by_label("Allow and install").click();
    settle(&mut h);
    h.state_mut().open_path(file);
    settle(&mut h);
    palette_run(&mut h, "look exactly");
    // An information is neither an error nor a warning.
    wait_for_extension(&mut h, |wb| wb.problem_counts() == (1, 1));
    let doc = h.state().active_document().unwrap();
    let mut marks: Vec<(String, String)> = (doc.view.marks.iter())
        .map(|m| {
            let text = doc.buffer.rope().slice(m.range.start, m.range.end);
            (m.message.clone(), text)
        })
        .collect();
    marks.sort();
    let expected = [
        ("A word", "milk"),
        ("Further than the line", "bread"),
        ("To the end", "bread"),
    ];
    assert_eq!(marks, expected.map(|(m, t)| (m.to_owned(), t.to_owned())));
}

/// The themes of an extension are chosen as the others are, leave with it, and
/// come back with it.
#[test]
fn the_themes_of_an_extension_come_and_go_with_it() {
    let config = temp("extension-themes");
    let source = temp("extension-themes-from");
    let guide = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/guides/en");
    let guide = std::fs::read_to_string(guide.join("extension-themes.md")).unwrap();
    let manifest = guide.split("```toml\n").nth(1).unwrap();
    let manifest = manifest.split("```").next().unwrap();
    std::fs::write(source.join("extension.toml"), manifest).unwrap();
    let paths = Paths::under(&config, &config);
    let options = |paths: &Paths| Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    let mut h = harness(options(&paths), vec![Some(source)]);
    settle(&mut h);
    let before = h.state().theme().name.clone();
    h.state_mut().run(CommandId::InstallExtension);
    settle(&mut h);
    // The question says what comes, and that nothing runs.
    h.get_by_label_contains("no program runs");
    h.get_by_label_contains("2 themes, to choose in the settings: Evening, Late evening");
    h.get_by_label("Allow and install").click();
    settle(&mut h);
    assert_eq!(h.state().theme().name, before);
    h.state_mut()
        .change_settings(|s| s.appearance.theme = "Late evening".into());
    settle(&mut h);
    let theme = h.state().theme();
    assert_eq!(theme.name, "Late evening");
    // It takes from the one it extends, that is brought too.
    let color = |c: vyron_settings::Color| (c.r, c.g, c.b);
    assert_eq!(color(theme.colors.background), (0, 0, 0));
    assert_eq!(color(theme.colors.accent), (0xff, 0xb4, 0x54));

    // The next day, it is there from the first frame.
    drop(h);
    let mut h = harness(options(&paths), vec![]);
    assert_eq!(h.state().theme().name, "Late evening");
    settle(&mut h);
    h.state_mut().run(CommandId::ReloadSettings);
    settle(&mut h);
    assert_eq!(h.state().theme().name, "Late evening");

    // Turned off, it leaves; turned on, the choice is still there.
    h.state_mut().run(CommandId::ShowExtensions);
    settle(&mut h);
    h.get_by_label("Enabled Two evenings").click();
    settle(&mut h);
    assert_eq!(h.state().theme().name, "VYRON Dark");
    h.get_by_label("Enabled Two evenings").click();
    settle(&mut h);
    assert_eq!(h.state().theme().name, "Late evening");
    h.get_by_label("Uninstall").click();
    settle(&mut h);
    assert_eq!(h.state().theme().name, "VYRON Dark");
}

/// The extension of the guide « Show a panel from an extension », in a folder.
fn todo_of_the_guide(name: &str) -> PathBuf {
    extension_of("extension-panels.md", name)
}

/// The extension written in a guide, in a folder.
pub(crate) fn extension_of(guide: &str, name: &str) -> PathBuf {
    let guides = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/guides/en");
    let guide = std::fs::read_to_string(guides.join(guide)).unwrap();
    let block = |kind: &str| {
        let start = format!("```{kind}\n");
        let block = guide.split(&start).nth(1).unwrap();
        block.split("```").next().unwrap().to_owned()
    };
    let folder = temp(name);
    std::fs::write(folder.join("extension.toml"), block("toml")).unwrap();
    std::fs::write(folder.join("main.ry"), block("rythme")).unwrap();
    folder
}

/// Until the panel of an extension says this.
pub(crate) fn until_shown(h: &mut Harness<Workbench>, says: &str) {
    let start = Instant::now();
    while h.query_by_label(says).is_none() {
        assert!(start.elapsed() < Duration::from_secs(30), "no {says:?}");
        wait(h, 10);
    }
    // A slow computer still draws that it waits for the extension.
    while h.run_ok().is_none() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "it draws for ever"
        );
        wait(h, 10);
    }
}

#[test]
fn the_panel_of_an_extension_comes_when_asked_and_is_used_from_the_keyboard() {
    let config = temp("extension-panel");
    let project = temp("extension-panel-in");
    std::fs::write(project.join("a.txt"), "one\n").unwrap();
    let mut h = harness(
        Options {
            paths: Some(Paths::under(&config, &config)),
            folder: Some(project),
            ..Options::default()
        },
        vec![Some(todo_of_the_guide("extension-todo"))],
    );
    settle(&mut h);
    h.state_mut().run(CommandId::InstallExtension);
    settle(&mut h);
    h.get_by_label_contains("Show a panel beside the code, under its name");
    h.get_by_label("Allow and install").click();
    settle(&mut h);
    // Nothing comes by itself.
    assert!(h.query_by_label("Extension “To do”").is_none());

    // What is only for the panel is not in the palette.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    h.event(Event::Text("to do: ".into()));
    h.run();
    h.get_by_label_contains("Show what is to be done");
    assert!(h.query_by_label("Add").is_none() && h.query_by_label("Done").is_none());
    h.key_press(Key::Escape);
    h.run();

    // From its card.
    h.get_by_label("See its panel").click();
    until_shown(&mut h, "0 to do");
    h.get_by_label_contains("Extension “To do”");
    // Typed and sent from the keyboard, one after the other.
    h.get_by_label("What is to be done").focus();
    h.run();
    for (i, what) in ["milk", "tea"].iter().enumerate() {
        h.event(Event::Text((*what).into()));
        h.run();
        h.key_press(Key::Enter);
        // It draws that it waits for the extension: not until it is still.
        h.step();
        until_shown(&mut h, &format!("{} to do", i + 1));
    }
    h.get_by_label("milk").click();
    until_shown(&mut h, "1 to do");
    assert!(h.query_by_label("milk").is_none());

    // Another project has its own list, and the panel of this one is closed.
    h.state_mut().open_path(temp("extension-panel-other"));
    settle(&mut h);
    assert!(h.query_by_label("1 to do").is_none());
    palette_run(&mut h, "show what is to be done");
    until_shown(&mut h, "0 to do");
    // Turned off, it shows nothing more.
    h.state_mut().run(CommandId::ShowExtensions);
    settle(&mut h);
    h.get_by_label("Enabled To do").click();
    settle(&mut h);
    assert!(h.query_by_label_contains("Extension “To do”").is_none());
}

#[test]
fn a_panel_opens_only_a_file_of_the_project_and_follows_the_language() {
    let config = temp("extension-panel-files");
    let project = temp("extension-panel-files-in");
    std::fs::write(project.join("till.py"), "one\ntwo\nthree\n").unwrap();
    std::fs::write(project.with_file_name("outside.txt"), "no\n").unwrap();
    let folder = temp("extension-finder");
    let manifest = "id = \"nora.finder\"\nname = \"Finder\"\nversion = \"1.0.0\"\napi = \"1.4\"\n\
         main = \"main.ry\"\npermissions = [\"panel\"]\npanel = \"show\"\n\n[[commands]]\n\
         id = \"show\"\ntitle = \"Show what it found\"\n";
    std::fs::write(folder.join("extension.toml"), manifest).unwrap();
    let main = "fn run(cx)\n  {panel: {title: \"In {cx.locale}\" items: [\n    \
         {row: \"There\" opens: \"till.py\" line: 2}\n    \
         {row: \"Outside\" opens: \"../outside.txt\"}\n  ]}}\nend\n";
    std::fs::write(folder.join("main.ry"), main).unwrap();
    let mut h = harness(
        Options {
            paths: Some(Paths::under(&config, &config)),
            folder: Some(project),
            ..Options::default()
        },
        vec![Some(folder)],
    );
    settle(&mut h);
    h.state_mut().run(CommandId::InstallExtension);
    settle(&mut h);
    h.get_by_label("Allow and install").click();
    settle(&mut h);
    h.get_by_label("See its panel").click();
    until_shown(&mut h, "In en");
    h.get_by_label("Outside").click();
    h.run();
    h.get_by_label_contains("is not in this project");
    assert!(h.state().active_document().is_none());
    h.get_by_label("There").click();
    settle(&mut h);
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.title(), "till.py");
    assert_eq!(doc.buffer.caret_position().0, 1);
    // Told again in the language chosen, and in that one only.
    h.state_mut()
        .change_settings(|s| s.appearance.locale = Some(Locale::Fr));
    until_shown(&mut h, "In fr");
    h.get_by_label_contains("Extension « Finder »");
}

#[test]
fn an_extension_of_the_catalog_online_is_read_on_a_click_checked_and_installed() {
    let config = temp("extensions-online");
    let paths = Paths::under(&config, &config);
    let site = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../site/public");
    let (address, asked) = file_server(site);
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            catalog: Some(format!("{address}/catalog/index.json")),
            ..Options::default()
        },
        vec![],
    );
    h.state_mut().run(CommandId::ShowExtensions);
    h.step();
    settle(&mut h);
    h.get_by_label("ONLINE");
    h.get_by_label_contains("More extensions, at 127.0.0.1:");
    // Nothing is asked for before the click.
    assert!(asked.lock().unwrap().is_empty());

    // Below the catalog: scrolled to, as one would.
    h.get_by_label("Look online").scroll_to_me();
    h.run();
    h.get_by_label("Look online").click();
    h.step();
    wait_for_extension(&mut h, |wb| !wb.is_busy());
    assert_eq!(
        *asked.lock().unwrap(),
        ["/catalog/index.json", "/catalog/index.json.sig"]
    );
    // What comes with VYRON is offered in its catalog, not twice: what is
    // only online is offered here.
    h.get_by_label("Lorem ipsum");
    // The three modules that come with VYRON, and this one; the fourth
    // there is written in Rythme, for the version that added it.
    assert_eq!(h.get_all_by_label("1.0.0 · API 1.0").count(), 4);
    assert_eq!(h.get_all_by_label("1.0.0 · API 1.1").count(), 1);
    h.get_by_label_contains("Writes placeholder text at the caret");

    // The catalog that comes with VYRON first, then the one online.
    h.get_all_by_label("Install").last().unwrap().scroll_to_me();
    h.run();
    h.get_all_by_label("Install").last().unwrap().click();
    // Downloaded beside the interface, with a spinner.
    h.step();
    wait_for_extension(&mut h, |wb| !wb.is_busy());
    // Its permission is asked for, as for any other.
    h.get_by_label("Install “Lorem ipsum”?");
    h.get_by_label("Allow and install").click();
    h.run();
    assert_eq!(
        h.state().message().unwrap().text,
        "“Lorem ipsum” 1.0.0 installed."
    );
    assert!(
        paths
            .extensions
            .join("vyron.lorem/extension.wasm")
            .is_file()
    );
    assert_eq!(
        *asked.lock().unwrap(),
        [
            "/catalog/index.json",
            "/catalog/index.json.sig",
            "/catalog/vyron.lorem/1.0.0/extension.toml",
            "/catalog/vyron.lorem/1.0.0/extension.wasm",
        ]
    );
    h.get_by_label("Nothing more online for now.");

    // It runs from the palette, at the caret.
    h.state_mut().run(CommandId::NewFile);
    h.run();
    palette_run(&mut h, "Lorem ipsum: a sentence");
    wait_for_extension(&mut h, |wb| {
        wb.active_document()
            .is_some_and(|d| d.buffer.text().starts_with("Lorem ipsum dolor sit amet"))
    });
}

#[test]
fn a_catalog_online_that_cannot_be_read_says_why_and_can_be_asked_again() {
    let config = temp("extensions-offline");
    let paths = Paths::under(&config, &config);
    let (address, asked) = file_server(config.join("nothing-here"));
    let mut h = harness(
        Options {
            paths: Some(paths),
            catalog: Some(format!("{address}/catalog/index.json")),
            ..Options::default()
        },
        vec![],
    );
    h.state_mut().run(CommandId::ShowExtensions);
    h.step();
    settle(&mut h);
    // Below the catalog: scrolled to, as one would.
    h.get_by_label("Look online").scroll_to_me();
    h.run();
    h.get_by_label("Look online").click();
    h.step();
    wait_for_extension(&mut h, |wb| !wb.is_busy());
    h.get_by_label_contains("The catalog online could not be read:");
    h.get_by_label_contains("HTTP 404");
    // Below the catalog: scrolled to, as one would.
    h.get_by_label("Look online").scroll_to_me();
    h.run();
    h.get_by_label("Look online").click();
    h.step();
    wait_for_extension(&mut h, |wb| !wb.is_busy());
    assert_eq!(asked.lock().unwrap().len(), 2);
}

#[test]
fn a_request_is_sent_from_a_file_of_requests_only_and_its_failure_is_said_plainly() {
    let dir = temp("http-other");
    std::fs::write(dir.join("main.rs"), "use std::sync::Arc;\nfn main() {}\n").unwrap();
    std::fs::write(dir.join("api.http"), "GET http://nora petit/\n").unwrap();
    let mut h = harness(Options::default(), vec![]);
    let open = |h: &mut Harness<'static, Workbench>, name: &str| {
        let file = std::fs::canonicalize(dir.join(name)).unwrap();
        h.state_mut().open_path(file);
        settle(h);
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::Enter);
        settle(h);
        h.run();
    };
    // The first line of a program was sent as an address.
    open(&mut h, "main.rs");
    assert!(h.state().running.http.history.is_empty());
    let said = h.state().message().unwrap().text.clone();
    assert!(said.contains("holds no HTTP request"), "{said}");

    // An address that is not one: no words of the library, and only the
    // request to read.
    open(&mut h, "api.http");
    let start = std::time::Instant::now();
    while h.state().running.http.history.is_empty() || h.state().running.http.sending() {
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        h.run();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    h.get_by_label_contains("The request could not be sent: the address");
    assert!(h.query_by_label("Headers (0)").is_none());
    assert!(h.query_by_label("Body").is_none());
    h.get_by_label("Request");
    h.state_mut()
        .change_settings(|s| s.appearance.locale = Some(vyron_core::Locale::Fr));
    h.run();
    h.get_by_label_contains("La requête n'a pas pu partir : l'adresse");
}

#[test]
fn a_tool_that_refuses_says_why_over_its_window() {
    let dir = temp("refusal-seen");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    let mut h = harness(
        Options {
            paths: Some(Paths::under(&dir.join("cfg"), &dir.join("cfg"))),
            trust_folders: true,
            folder: Some(dir.clone()),
            ..Options::default()
        },
        Vec::new(),
    );
    settle(&mut h);
    h.state_mut().run(CommandId::ShowTestRadar);
    settle(&mut h);
    let said = |h: &Harness<'static, Workbench>| {
        h.query_all_by_label_contains("not trusted yet")
            .map(|n| n.rect())
            .collect::<Vec<_>>()
    };
    let before = said(&h).len();
    h.get_by_label_contains("Run the tests").click();
    h.step();
    h.step();
    let text = h.state().message().expect("it says why").text.clone();
    assert!(text.contains("not trusted yet"), "{text}");
    // The status bar is under the window of the tool: once more, above it.
    let shown = said(&h);
    assert_eq!(shown.len(), before + 2, "{shown:?}");
    let bar = shown.iter().map(|r| r.top()).fold(0.0, f32::max);
    assert!(shown.iter().any(|r| r.bottom() < bar), "{shown:?}");
    // Not over the editor, where the status bar is seen.
    h.key_press(Key::Escape);
    h.step();
    h.step();
    assert_eq!(said(&h).len(), before + 1);
}

#[test]
fn what_may_break_is_asked_from_the_function_being_written() {
    let dir = temp("what-may-break");
    let cart = "def taxed(price):\n    return price * 2\n\n\ndef total(prices):\n    return sum(taxed(p) for p in prices)\n";
    std::fs::write(dir.join("cart.py"), cart).unwrap();
    let test = "from cart import total\n\n\ndef test_total():\n    assert total([1]) == 2\n";
    std::fs::write(dir.join("test_cart.py"), test).unwrap();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let run = |h: &mut Harness<'static, Workbench>, line: usize| {
        let doc = h.state_mut().active_document_mut().unwrap();
        let at = doc.buffer.position_at(line, 0);
        doc.buffer.set_caret(at, false);
        h.state_mut().run(CommandId::WhatMayBreak);
        h.run_steps(2);
        settle(h);
        h.run_steps(2);
    };
    h.state_mut().open_path_kept(dir.join("cart.py"));
    settle(&mut h);
    let shows = |h: &Harness<'static, Workbench>, said: &str| {
        let said = said.to_owned();
        let by = egui_kittest::kittest::by()
            .predicate(move |n| n.value().is_some_and(|v| v.contains(&said)));
        h.query(by).is_some()
    };
    // Two lines above it that are not on the disk.
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .insert("# One\n# Two\n");
    run(&mut h, 3);
    for said in [
        "If you change it",
        "Tests that go through it: 1.",
        "Code that depends on it, near or far: 1 (files: 1).",
    ] {
        assert!(shows(&h, said), "{said}");
    }
    h.get_by_label_contains("test_total · test_cart.py, in 2 steps");
    // Outside any function, nothing is read: it is said.
    h.state_mut().understand.project_graph.open = false;
    run(&mut h, 0);
    assert!(!h.state().understand.project_graph.open);
    assert!(shows(&h, "Put the caret in a function"));
    let _ = std::fs::remove_dir_all(dir);
}
