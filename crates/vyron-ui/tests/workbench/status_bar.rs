//! The status bar tells what is true, and its two sides keep out of each
//! other in a small window.

use crate::common::*;
use egui::{Rect, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use std::path::Path;
use vyron_core::{CommandId, Locale};
use vyron_settings::settings::ExternalAgent;
use vyron_ui::{Options, Workbench};

type Window = Harness<'static, Workbench>;

/// What the status bar shows, each text with its place.
fn bar(h: &Window) -> Vec<(String, Rect)> {
    let bottom = h.ctx.content_rect().bottom();
    // All on one line; what the panels scroll under it is lower.
    let in_it = move |r: Rect| (r.center().y - (bottom - 22.5)).abs() < 4.0 && r.width() > 0.0;
    h.query_all_by_role(Role::Label)
        .chain(h.query_all_by_role(Role::Button))
        .filter(|n| in_it(n.rect()))
        .filter_map(|n| {
            let node = n.accesskit_node();
            let text = node.label().or_else(|| node.value())?;
            Some((text, n.rect()))
        })
        .collect()
}

fn says(h: &Window, text: &str) -> bool {
    bar(h).iter().any(|(said, _)| said.contains(text))
}

fn git_in(dir: &Path, args: &[&str]) -> bool {
    let git = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output();
    git.is_ok_and(|o| o.status.success())
}

fn not_trusted(dir: &Path) -> Window {
    let options = Options {
        trust_folders: true,
        ..Options::default()
    };
    let mut h = harness(options, vec![Some(dir.to_path_buf())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    assert!(h.state().is_restricted());
    h
}

#[test]
fn a_repository_not_trusted_yet_is_not_said_to_be_missing() {
    let dir = std::fs::canonicalize(project()).unwrap();
    // In no repository, it is true, trusted or not.
    let h = not_trusted(&dir);
    assert!(says(&h, "No Git repository"), "{:?}", bar(&h));
    if !git_in(&dir, &["init", "-q", "-b", "main"]) {
        return;
    }
    let mut h = not_trusted(&dir);
    assert!(!says(&h, "No Git repository"), "{:?}", bar(&h));
    let waits = "Git waits for your trust";
    assert!(says(&h, waits), "{:?}", bar(&h));
    // The Git view does not offer to make one either.
    h.state_mut().run(CommandId::ShowGit);
    settle(&mut h);
    let init = Locale::En.strings().git_init;
    assert_eq!(h.query_all_by_label_contains(init).count(), 0);
    // A click leads to the banner that trusts the folder.
    let trust = Locale::En.strings().command(CommandId::TrustFolder);
    h.get(by().role(Role::Button).label_contains(waits)).click();
    settle(&mut h);
    h.get_by_label(trust).click();
    settle(&mut h);
    assert!(!h.state().is_restricted());
    assert!(!says(&h, waits) && says(&h, "main"), "{:?}", bar(&h));
}

#[test]
fn a_size_is_written_as_in_the_language_of_the_person() {
    let dir = project();
    let file = dir.join("notes.txt");
    std::fs::write(&file, "n".repeat(2253)).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().open_path(file);
    h.state_mut().run(CommandId::ToggleRightSidebar);
    settle(&mut h);
    h.get_by_role_and_label(Role::Tab, "Inspector").click();
    settle(&mut h);
    for (locale, size) in [
        (Locale::En, "2.2 KB"),
        (Locale::Fr, "2,2 Ko"),
        (Locale::Es, "2,2 KB"),
    ] {
        h.state_mut()
            .change_settings(|s| s.appearance.locale = Some(locale));
        settle(&mut h);
        let shown = h.query_all_by_label(size).count();
        assert_eq!(shown, 1, "{locale:?}: {size}");
    }
}

fn agent(name: &str) -> ExternalAgent {
    ExternalAgent {
        name: name.into(),
        program: "an-agent-that-is-not-here".into(),
        args: Vec::new(),
        keep: Vec::new(),
        asks: Vec::new(),
        lends: true,
    }
}

#[test]
fn the_agent_chosen_is_named_and_not_the_provider_it_does_not_ask() {
    let mut h = harness(Options::default(), vec![Some(project())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "ollama".into();
        s.ai.external = vec![agent("Agent of Nora")];
        s.ai.agent = "Agent of Nora".into();
    });
    settle(&mut h);
    // For questions, it is the provider that answers.
    assert!(says(&h, "Ollama"), "{:?}", bar(&h));
    h.state_mut().run(CommandId::AskAgent);
    settle(&mut h);
    assert!(says(&h, "Agent of Nora"), "{:?}", bar(&h));
    assert!(!says(&h, "Ollama"), "{:?}", bar(&h));
    // That of VYRON asks the provider.
    h.state_mut()
        .change_settings(|s| s.ai.agent = String::new());
    settle(&mut h);
    assert!(says(&h, "Ollama"), "{:?}", bar(&h));
}

/// Nothing over anything, and nothing out of the window.
#[track_caller]
fn each_has_its_place(h: &Window, when: &str) {
    let bar = bar(h);
    let width = h.ctx.content_rect().width();
    for (i, (name, a)) in bar.iter().enumerate() {
        assert!(
            a.left() >= 0.0 && a.right() <= width,
            "{when}: {name:?} is out of the window, {a:?}"
        );
        for (other, b) in &bar[i + 1..] {
            assert!(
                !a.shrink(1.0).intersects(b.shrink(1.0)),
                "{when}: {name:?} {a:?} and {other:?} {b:?} overlap\n{bar:#?}"
            );
        }
    }
}

#[test]
fn the_two_sides_of_the_bar_never_overlap() {
    let dir = std::fs::canonicalize(project()).unwrap();
    let text = "Un mot, puis un autre.\n".repeat(400);
    std::fs::write(dir.join("notes.md"), text).unwrap();
    git_in(&dir, &["init", "-q", "-b", "a-rather-long-name-of-branch"]);
    for restricted in [false, true] {
        let mut h = if restricted {
            not_trusted(&dir)
        } else {
            harness(Options::default(), vec![])
        };
        h.state_mut().open_folder(dir.clone());
        settle(&mut h);
        let long = "An agent with a name that is rather long".to_owned();
        h.state_mut().change_settings(|s| {
            s.ai.external = vec![agent(&long)];
            s.ai.agent = long;
        });
        for locale in Locale::ALL {
            h.state_mut()
                .change_settings(|s| s.appearance.locale = Some(locale));
            for file in ["src/main.rs", "notes.md"] {
                h.state_mut().open_path(dir.join(file));
                settle(&mut h);
                for width in [1280.0, 900.0, 760.0, 700.0, 640.0] {
                    h.set_size(vec2(width, 600.0));
                    h.run_steps(6);
                    let when = format!("{file} in {locale:?} at {width}, {restricted}");
                    each_has_its_place(&h, &when);
                    let doc = h.state_mut().active_document_mut().unwrap();
                    doc.buffer.select_all();
                    h.run_steps(6);
                    each_has_its_place(&h, &format!("{when}, all selected"));
                    // Where the cursor is stays, whatever else goes.
                    let doc = h.state_mut().active_document_mut().unwrap();
                    let (line, _) = doc.buffer.caret_position();
                    let line = (line + 1).to_string();
                    assert!(says(&h, &line), "{when}: {:?}", bar(&h));
                }
            }
        }
        // A message, a macro and the assistant's agent, all at once.
        h.state_mut().run(CommandId::ToggleMacroRecording);
        h.state_mut().run(CommandId::AskAgent);
        h.state_mut().say(
            vyron_core::log::Level::Warn,
            "A long message of several words. ".repeat(6),
        );
        for width in [1280.0, 700.0, 640.0] {
            h.set_size(vec2(width, 600.0));
            h.run_steps(6);
            each_has_its_place(&h, &format!("a message at {width}, {restricted}"));
        }
    }
}
