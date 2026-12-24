//! A file VYRON keeps, damaged by a computer that stopped: the work comes
//! back, and the person is told, whole, for as long as they need.

use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use vyron_core::CommandId;
use vyron_core::i18n::EN;
use vyron_panel::host::Host;
use vyron_settings::{Paths, State};
use vyron_ui::{Options, Workbench};

pub(crate) type Window = Harness<'static, Workbench>;

/// VYRON started on what it kept, where a folder must be trusted.
pub(crate) fn launched(paths: &Paths) -> Window {
    let options = Options {
        paths: Some(paths.clone()),
        trust_folders: true,
        ..Options::default()
    };
    let mut h = harness(options, vec![]);
    settle(&mut h);
    h
}

/// Cuts a file in the middle, in place.
fn cut(file: &Path) {
    let bytes = std::fs::read(file).unwrap();
    std::fs::write(file, &bytes[..bytes.len() / 2]).unwrap();
}

/// The sentence of a text that ends with the place of a file.
pub(crate) fn sentence(text: &str) -> &str {
    text.trim_end_matches("{}").trim_end()
}

/// The files set aside beside `file`.
pub(crate) fn aside(file: &Path) -> Vec<PathBuf> {
    let name = file.file_name().unwrap().to_string_lossy();
    let start = format!("{name}.damaged-");
    let mut found: Vec<PathBuf> = std::fs::read_dir(file.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let name = p.file_name().unwrap().to_string_lossy();
            name.starts_with(&start)
        })
        .collect();
    found.sort();
    found
}

/// The files open, by name.
pub(crate) fn tabs(h: &Window) -> Vec<String> {
    let mut names: Vec<String> = h.state().documents().iter().map(|d| d.title()).collect();
    names.sort();
    names
}

/// A project trusted with two files open, VYRON closed, and a copy before
/// the state that has them all.
fn worked(paths: &Paths) -> PathBuf {
    let project = std::fs::canonicalize(project()).unwrap();
    let mut h = launched(paths);
    h.state_mut().open_folder(project.clone());
    settle(&mut h);
    h.state_mut().trust_folder();
    h.state_mut().open_path_kept(project.join("Cargo.toml"));
    h.state_mut().open_path_kept(project.join("src/main.rs"));
    settle(&mut h);
    h.state_mut().quit();
    h.step();
    drop(h);
    // Once more, with something new to remember.
    let mut h = launched(paths);
    assert_eq!(tabs(&h), ["Cargo.toml", "main.rs"]);
    std::fs::write(project.join("notes.txt"), "notes").unwrap();
    h.state_mut().open_path_kept(project.join("notes.txt"));
    settle(&mut h);
    h.state_mut().quit();
    h.step();
    project
}

#[test]
fn a_state_cut_in_two_comes_back_and_says_so() {
    let data = temp("kept-state");
    let paths = Paths::under(&data, &data);
    let project = worked(&paths);

    cut(&paths.state);
    let mut h = launched(&paths);
    assert_eq!(h.state().recent_folders(), std::slice::from_ref(&project));
    assert!(!h.state().is_restricted(), "still trusted");
    let there = tabs(&h);
    for name in ["Cargo.toml", "main.rs"] {
        assert!(there.contains(&name.to_owned()), "{there:?}");
    }
    h.get_by_label(EN.sf_state_previous);
    // Long after a message of the status bar has gone.
    h.run_steps(40);
    h.get_by_label(EN.sf_state_previous);
    h.get_by_label(EN.sf_got_it).click();
    h.run();
    assert!(h.query_by_label(EN.sf_state_previous).is_none());
    assert!(h.query_by_label(EN.sf_got_it).is_none());
    h.state_mut().quit();
    h.step();
    drop(h);
    // Told once: what was written since is good.
    let h = launched(&paths);
    assert!(h.query_by_label(EN.sf_got_it).is_none());
    drop(h);

    // Both damaged: VYRON starts, trusts nothing, and says where the file is.
    let before = aside(&paths.state).len();
    cut(&paths.state);
    let previous = vyron_core::safe_file::previous_of(&paths.state);
    std::fs::write(previous, "").unwrap();
    let bytes = std::fs::read(&paths.state).unwrap();
    let mut h = launched(&paths);
    let kept = aside(&paths.state);
    assert_eq!(kept.len(), before + 1);
    let kept = kept.last().unwrap();
    assert_eq!(std::fs::read(kept).unwrap(), bytes);
    h.get_by_label(sentence(EN.sf_state_lost));
    h.get_by_label(&kept.display().to_string());
    assert!(h.state().recent_folders().is_empty());
    assert!(h.state().documents().is_empty());
    h.state_mut().open_folder(project);
    settle(&mut h);
    assert!(h.state().is_restricted(), "nothing is trusted by itself");
    h.state_mut().quit();
    h.step();
    assert_eq!(std::fs::read(kept).unwrap(), bytes, "still there");
}

#[test]
fn the_band_leaves_the_status_bar_to_the_others_and_is_there_in_focus() {
    let data = temp("kept-crash");
    let paths = Paths::under(&data, &data);
    let project = worked(&paths);
    // Text not saved, and a stop on an error.
    let mut h = launched(&paths);
    let i = h
        .state()
        .documents()
        .iter()
        .position(|d| d.title() == "notes.txt");
    h.state_mut().activate(i.unwrap());
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .insert("more ");
    h.state_mut().quit();
    h.step();
    drop(h);
    let crash = vyron_core::crash::report("nothing", "src/x.rs:1:1", "main", "0: main");
    vyron_core::crash::write(&paths.logs, &crash).unwrap();
    cut(&paths.state);

    let mut h = launched(&paths);
    h.get_by_label(EN.sf_state_previous);
    let said = h.state().message().expect("a message").text.clone();
    assert!(said.starts_with(EN.crash_reported), "{said}");
    let texts: Vec<String> = h
        .state()
        .documents()
        .iter()
        .map(|d| d.buffer.text())
        .collect();
    assert!(texts.iter().any(|t| t.contains("more")), "{texts:?}");
    h.state_mut().run(CommandId::ToggleFocus);
    h.run();
    h.get_by_label(EN.sf_state_previous);
    h.get_by_label(EN.sf_got_it).click();
    h.run();
    assert!(h.query_by_label(EN.sf_got_it).is_none());
    let _ = std::fs::remove_dir_all(project);
}

#[test]
fn a_state_that_cannot_be_kept_is_said_once() {
    let data = temp("kept-newer");
    let paths = Paths::under(&data, &data);
    // Something stands where the file is to be written.
    let mut h = launched(&paths);
    std::fs::create_dir(vyron_core::safe_file::beside(&paths.state, "new")).unwrap();
    let project = std::fs::canonicalize(project()).unwrap();
    h.state_mut().open_folder(project);
    settle(&mut h);
    h.get_by_label(sentence(EN.sf_state_not_saved));
    h.get_by_label(&paths.state.display().to_string());
    h.get_by_label(EN.sf_got_it).click();
    h.run();
    h.state_mut().trust_folder();
    settle(&mut h);
    assert!(h.query_by_label(EN.sf_got_it).is_none(), "said once");
    drop(h);
    std::fs::remove_dir(vyron_core::safe_file::beside(&paths.state, "new")).unwrap();

    // Written by a newer VYRON: read by none but it, and not written over.
    let newer = "version = 2\n";
    std::fs::write(&paths.state, newer).unwrap();
    let mut h = launched(&paths);
    h.get_by_label(EN.sf_state_newer);
    h.state_mut().quit();
    h.step();
    assert_eq!(std::fs::read_to_string(&paths.state).unwrap(), newer);
}

#[test]
fn settings_cut_in_place_stay_and_a_change_says_it_is_not_kept() {
    let data = temp("kept-settings");
    let paths = Paths::under(&data, &data);
    let mut h = launched(&paths);
    let theme = h.state().settings().appearance.light_theme.clone();
    h.state_mut()
        .change_settings(|s| s.appearance.theme = theme.clone());
    // Changed by hand while VYRON is open: the next change keeps it.
    let mut text = std::fs::read_to_string(&paths.settings).unwrap();
    text.push_str("\n[comfort]\nbreak_every = 33\n");
    std::fs::write(&paths.settings, &text).unwrap();
    h.state_mut().change_settings(|s| s.editor.tab_size = 3);
    assert_eq!(h.state().settings().comfort.break_every, 33);
    drop(h);
    // Written in place by an editor that stops in the middle.
    let text = std::fs::read_to_string(&paths.settings).unwrap();
    let cut = &text[..text.find("theme = ").unwrap() + 12];
    std::fs::write(&paths.settings, cut).unwrap();
    // The harness changes a setting as it starts.
    let mut h = launched(&paths);
    assert_eq!(h.state().settings().appearance.theme, theme);
    assert_eq!(h.state().settings().editor.tab_size, 3);
    assert!(!h.state().problems().is_empty(), "still said");
    h.get_by_label(EN.sf_settings_not_saved);
    h.get_by_label(EN.sf_got_it).click();
    h.run();
    h.state_mut().change_settings(|s| s.editor.tab_size = 5);
    h.run();
    assert_eq!(h.state().settings().editor.tab_size, 5);
    assert!(h.query_by_label(EN.sf_got_it).is_none(), "said once");
    assert_eq!(std::fs::read_to_string(&paths.settings).unwrap(), cut);
}

#[test]
fn keys_and_folders_refused_that_are_lost_are_said() {
    let data = temp("kept-others");
    let paths = Paths::under(&data, &data);
    drop(launched(&paths));
    std::fs::write(&paths.keys, "words that are no key").unwrap();
    std::fs::write(paths.state.with_file_name("refused.json"), "[\"/home").unwrap();
    std::fs::create_dir_all(&paths.extensions).unwrap();
    let extensions = paths.extensions.join("state.toml");
    std::fs::write(&extensions, "disabled = [").unwrap();
    let previous = vyron_core::safe_file::previous_of(&extensions);
    std::fs::write(previous, "disabled = []\n[installed]\n").unwrap();
    let h = launched(&paths);
    h.get_by_label(sentence(EN.sf_keys_lost));
    let kept = aside(&paths.keys);
    h.get_by_label(&kept[0].display().to_string());
    h.get_by_label(EN.sf_refused_lost);
    h.get_by_label(EN.sf_extensions_previous);
    // One button for them all.
    h.get_by_label(EN.sf_got_it);
}

/// The files where the windows keep what is not saved.
fn unsaved(paths: &Paths) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(paths.state.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let name = p.file_name().unwrap().to_string_lossy();
            name.starts_with("unsaved") && name.ends_with(".json")
        })
        .collect();
    found.sort();
    found
}

/// The texts not saved of a window.
pub(crate) fn drafts(h: &Window) -> Vec<String> {
    let docs = h.state().documents().iter();
    let mut texts: Vec<String> = docs
        .filter(|d| d.is_dirty())
        .map(|d| d.buffer.text())
        .collect();
    texts.sort();
    texts
}

/// Types in a new document of a window.
pub(crate) fn types(h: &mut Window, text: &str) {
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(egui::Event::Text(text.into()));
    h.run();
}

pub(crate) fn closes(mut h: Window) {
    h.state_mut().quit();
    h.step();
    assert!(h.state().is_closing());
}

#[test]
fn each_window_keeps_its_own_unsaved_text() {
    let data = temp("kept-windows");
    let paths = Paths::under(&data, &data);
    let mut one = launched(&paths);
    let mut two = launched(&paths);
    types(&mut one, "first");
    types(&mut two, "second");
    closes(one);
    // The text of a window still open is its own.
    let start = std::time::Instant::now();
    while unsaved(&paths).len() < 2 && start.elapsed() < std::time::Duration::from_secs(10) {
        two.run_steps(10);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let three = launched(&paths);
    assert_eq!(drafts(&three), ["first"]);
    closes(three);
    closes(two);
    assert_eq!(unsaved(&paths).len(), 2);
    // Two windows that start together: one has them all.
    let three = launched(&paths);
    let four = launched(&paths);
    assert_eq!(drafts(&three), ["first", "second"]);
    assert!(drafts(&four).is_empty());
    assert_eq!(unsaved(&paths).len(), 1);
    // Stopped, not closed: they come back all the same.
    drop(three);
    drop(four);
    let mut h = launched(&paths);
    assert_eq!(drafts(&h), ["first", "second"]);
    // Thrown away: nothing is left, not even a lock.
    h.state_mut().change_settings(|s| s.files.hot_exit = false);
    h.state_mut().quit();
    h.run();
    h.state_mut().answer(vyron_ui::Answer::DontSave);
    h.step();
    drop(h);
    assert!(unsaved(&paths).is_empty());
    let left = std::fs::read_dir(&data).unwrap().flatten();
    let left = left.filter(|e| e.file_name().to_string_lossy().starts_with("unsaved-"));
    assert_eq!(left.count(), 0);
}

/// Asked about at the end instead of kept: a text that came back and was
/// saved since is not to come back again over newer work.
#[test]
fn turned_off_a_text_saved_does_not_come_back_with_the_others() {
    let data = temp("kept-off");
    let paths = Paths::under(&data, &data);
    let work = temp("kept-off-work");
    let files = ["a.md", "b.md", "c.md"].map(|name| work.join(name));
    let mut h = launched(&paths);
    for file in &files {
        std::fs::write(file, "notes").unwrap();
        h.state_mut().open_path_kept(file.clone());
        settle(&mut h);
        h.event(egui::Event::Text("draft ".into()));
        h.run();
    }
    closes(h);
    // Turned off while no window is open.
    let text = std::fs::read_to_string(&paths.settings).unwrap_or_default();
    std::fs::write(
        &paths.settings,
        format!("{text}\n[files]\nhot_exit = false\n"),
    )
    .unwrap();
    let mut h = launched(&paths);
    assert!(!h.state().settings().files.hot_exit);
    assert_eq!(drafts(&h), ["draft notes"; 3]);
    let kept = || {
        let files = unsaved(&paths);
        assert_eq!(files.len(), 1);
        std::fs::read_to_string(&files[0]).unwrap()
    };
    let until = |h: &mut Window, done: &dyn Fn(&str) -> bool| {
        let start = std::time::Instant::now();
        while !done(&kept()) {
            assert!(start.elapsed() < std::time::Duration::from_secs(10));
            h.run_steps(5);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    // One is saved, one is closed without saving, the third stays; and
    // something new is not kept, as the person asked.
    let shown = |h: &mut Window, name: &str| {
        let mut docs = h.state().documents().iter();
        let i = docs.position(|d| d.title() == name).unwrap();
        h.state_mut().activate(i);
        h.run();
    };
    shown(&mut h, "a.md");
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    until(&mut h, &|text| !text.contains("a.md"));
    shown(&mut h, "b.md");
    h.state_mut().run(CommandId::CloseTab);
    h.run();
    h.state_mut().answer(vyron_ui::Answer::DontSave);
    settle(&mut h);
    until(&mut h, &|text| !text.contains("b.md"));
    types(&mut h, "asked about");
    // What came back is kept as it is now, not as it was.
    shown(&mut h, "c.md");
    h.event(egui::Event::Text("more ".into()));
    h.run();
    until(&mut h, &|text| text.contains("more"));
    std::fs::write(&files[0], "newer work").unwrap();
    // Stopped, not closed.
    drop(h);
    let h = launched(&paths);
    let texts = drafts(&h);
    assert_eq!(texts.len(), 1, "{texts:?}");
    assert!(texts[0].contains("more"), "{texts:?}");
    assert_eq!(std::fs::read_to_string(&files[0]).unwrap(), "newer work");
}

/// Its folder is reached by a link, or named as Windows does: the file open in
/// a tab has the path of the disk, and is the settings all the same.
#[cfg(unix)]
#[test]
fn settings_saved_in_a_tab_are_read_whatever_way_leads_there() {
    let data = other_way(&temp("kept-way"));
    let paths = Paths::under(&data, &data);
    let mut h = launched(&paths);
    h.state_mut().change_settings(|s| s.editor.tab_size = 3);
    h.state_mut().open_path_kept(paths.settings.clone());
    settle(&mut h);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.set_text("[editor]\ntab_size = 7\n");
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    assert_eq!(h.state().settings().editor.tab_size, 7);
}

/// Emptied to go back to the defaults, or by a full disk: the last settings
/// come back, and the person is told where the file is.
#[test]
fn settings_emptied_are_said_to_be_the_last_ones() {
    let data = temp("kept-emptied");
    let paths = Paths::under(&data, &data);
    let mut h = launched(&paths);
    h.state_mut().change_settings(|s| s.editor.tab_size = 3);
    assert!(h.query_by_label(sentence(EN.sf_settings_empty)).is_none());
    // Saved empty from a tab.
    h.state_mut().open_path_kept(paths.settings.clone());
    settle(&mut h);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.set_text("");
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    assert_eq!(std::fs::read_to_string(&paths.settings).unwrap(), "");
    assert_eq!(h.state().settings().editor.tab_size, 3);
    h.get_by_label(sentence(EN.sf_settings_empty));
    h.get_by_label(&paths.settings.display().to_string());
    let said = h.state().message().map(|m| m.text.clone());
    assert_ne!(said.as_deref(), Some(EN.settings_reloaded));
    // Still said once the next change has written them again.
    h.state_mut().change_settings(|s| s.editor.rulers.clear());
    h.run();
    h.get_by_label(sentence(EN.sf_settings_empty));
    h.get_by_label(EN.sf_got_it).click();
    h.run();
    // As it says: the file taken away, the defaults are back.
    std::fs::remove_file(&paths.settings).unwrap();
    h.state_mut().run(CommandId::ReloadSettings);
    h.run();
    let first = vyron_settings::Settings::default();
    assert_eq!(h.state().settings().editor.tab_size, first.editor.tab_size);
    assert!(h.query_by_label(EN.sf_got_it).is_none());
    // Emptied by something else, and a change of the settings meets it.
    h.state_mut().change_settings(|s| s.editor.tab_size = 3);
    std::fs::write(&paths.settings, "").unwrap();
    h.state_mut().change_settings(|s| s.editor.tab_size = 5);
    h.run();
    h.get_by_label(sentence(EN.sf_settings_empty));
}

#[test]
fn two_texts_of_the_same_file_both_come_back() {
    let data = temp("kept-same-file");
    let paths = Paths::under(&data, &data);
    let notes = temp("kept-same-file-work").join("notes.md");
    std::fs::write(&notes, "notes").unwrap();
    let mut windows: Vec<Window> = (0..2).map(|_| launched(&paths)).collect();
    for (h, text) in windows.iter_mut().zip(["one ", "two "]) {
        h.state_mut().open_path_kept(notes.clone());
        settle(h);
        h.event(egui::Event::Text(text.into()));
        h.run();
    }
    windows.into_iter().for_each(closes);
    let h = launched(&paths);
    assert_eq!(drafts(&h), ["one notes", "two notes"]);
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "notes");
}

#[test]
fn unsaved_text_that_is_damaged_is_set_aside_and_said() {
    let data = temp("kept-damaged");
    let paths = Paths::under(&data, &data);
    std::fs::create_dir_all(paths.state.parent().unwrap()).unwrap();
    // An older VYRON stopped in the middle; and one document of two is not
    // understood.
    let old = paths.state.with_file_name("unsaved.json");
    std::fs::write(&old, r#"[{"text":"lost in the mid"#).unwrap();
    let other = paths.state.with_file_name("unsaved-1-0.json");
    let half = r#"[{"text":"whole","name":"a"},{"name":"no text"}]"#;
    std::fs::write(&other, half).unwrap();
    let h = launched(&paths);
    assert_eq!(drafts(&h), ["whole"]);
    assert_eq!(
        h.query_all_by_label(sentence(EN.sf_unsaved_lost)).count(),
        2
    );
    for (file, bytes) in [(&old, r#"[{"text":"lost in the mid"#), (&other, half)] {
        assert!(!file.exists());
        let kept = aside(file);
        assert_eq!(std::fs::read_to_string(&kept[0]).unwrap(), bytes);
        h.get_by_label(&kept[0].display().to_string());
    }
}

/// The texts of a window closed come back in the next one, those of a window
/// still open do not; and one whose file another program wrote meanwhile is
/// only written there by the person, however many times VYRON is closed.
#[test]
fn a_text_that_comes_back_is_not_saved_over_what_another_program_wrote() {
    let data = temp("kept-both");
    let paths = Paths::under(&data, &data);
    let work = temp("kept-both-work");
    let [ours, theirs, open] = ["ours.md", "theirs.md", "open.md"].map(|name| {
        let file = work.join(name);
        std::fs::write(&file, "notes").unwrap();
        file
    });
    let read = |file: &Path| std::fs::read_to_string(file).unwrap();
    let draft = |h: &mut Window, file: &Path, text: &str| {
        h.state_mut().open_path_kept(file.to_path_buf());
        settle(h);
        h.event(egui::Event::Text(text.into()));
        h.run();
    };
    let mut one = launched(&paths);
    let mut two = launched(&paths);
    draft(&mut two, &open, "draft ");
    let start = std::time::Instant::now();
    while unsaved(&paths).is_empty() {
        assert!(start.elapsed().as_secs() < 20, "not kept aside");
        two.run_steps(10);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    draft(&mut one, &ours, "draft ");
    draft(&mut one, &theirs, "draft ");
    closes(one);
    std::fs::write(&theirs, "of another program").unwrap();

    for (came_back, text) in [(2, "draft notes"), (1, "draft again notes")] {
        let mut h = launched(&paths);
        assert_eq!(unsaved(&paths).len(), 2, "one file for each window");
        assert_eq!(drafts(&h), vec!["draft notes"; came_back]);
        h.state_mut().change_settings(|s| {
            s.files.auto_save = vyron_settings::AutoSave::AfterDelay;
            s.files.auto_save_delay_ms = 50;
        });
        if text.contains("again") {
            draft(&mut h, &ours, "again ");
        }
        // What nobody else wrote is saved by itself: the other had its turn.
        // The file is written a moment before the window knows it.
        let start = std::time::Instant::now();
        while read(&ours) != text || drafts(&h).len() > 1 {
            assert!(start.elapsed().as_secs() < 20, "{}", read(&ours));
            h.run_steps(5);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // On the disk, it is saved for the window once the files thread says
        // so.
        settle(&mut h);
        h.run_steps(5);
        assert_eq!(read(&theirs), "of another program");
        assert_eq!(drafts(&h), ["draft notes"]);
        closes(h);
        assert_eq!(read(&theirs), "of another program");
    }

    // The person can.
    let mut h = launched(&paths);
    h.state_mut().open_path_kept(theirs.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    assert_eq!(read(&theirs), "draft notes");
    drop(h);
    assert_eq!(drafts(&two), ["draft notes"]);
    assert_eq!(read(&open), "notes");
}

#[test]
fn the_window_after_an_update_has_the_unsaved_text() {
    let data = temp("kept-update");
    let paths = Paths::under(&data, &data);
    let mut one = launched(&paths);
    types(&mut one, "before the update");
    // Closing: the new program starts before this window is gone.
    one.state_mut().quit();
    one.step();
    let two = launched(&paths);
    assert_eq!(drafts(&two), ["before the update"]);
    // What is left of the first window does nothing to it.
    one.run_steps(5);
    drop(one);
    assert_eq!(unsaved(&paths).len(), 1);
}

#[test]
fn closed_before_the_files_are_read_nothing_is_lost() {
    let data = temp("kept-early");
    let paths = Paths::under(&data, &data);
    let work = temp("kept-early-work");
    let notes = work.join("notes.md");
    std::fs::write(&notes, "notes").unwrap();
    std::fs::write(work.join("other.md"), "other").unwrap();
    let mut h = launched(&paths);
    h.state_mut().open_path_kept(work.join("other.md"));
    settle(&mut h);
    h.state_mut().open_path_kept(notes.clone());
    settle(&mut h);
    h.event(egui::Event::Text("draft ".into()));
    h.run();
    closes(h);
    let options = || Options {
        paths: Some(paths.clone()),
        ..Options::default()
    };
    // Asked to close at once, by the menu; the files are not read yet.
    let mut wb = Workbench::new(options());
    wb.quit();
    assert!(wb.is_closing());
    drop(wb);
    // With the keeping turned off: the person never saw this text.
    let mut wb = Workbench::new(options());
    wb.change_settings(|s| s.files.hot_exit = false);
    wb.quit();
    assert!(wb.is_closing(), "nothing to ask about");
    drop(wb);
    // By the button of the window, at its first frame.
    let mut wb = Workbench::new(options());
    wb.change_settings(|s| s.files.hot_exit = true);
    let mut input = egui::RawInput::default();
    let window = input.viewports.entry(egui::ViewportId::ROOT).or_default();
    window.events.push(egui::ViewportEvent::Close);
    let mut out = egui::Context::default().run_ui(input, |ui| wb.ui(ui));
    out.textures_delta.clear();
    assert!(wb.is_closing());
    drop(wb);
    let h = launched(&paths);
    assert_eq!(drafts(&h), ["draft notes"]);
    assert_eq!(tabs(&h), ["notes.md", "other.md"], "and the tabs");
    drop(h);

    // Made something else meanwhile: a document has the text.
    std::fs::write(&notes, [0, 1, 2, 0, 0xff]).unwrap();
    let h = launched(&paths);
    assert_eq!(drafts(&h), ["draft notes"]);
    drop(h);
    std::fs::remove_file(&notes).unwrap();
    let h = launched(&paths);
    assert_eq!(drafts(&h), ["draft notes"]);
}

/// What a VYRON of before 20 December 2026 does each time it saves: it writes
/// in place only what it knows, and touches no other file.
pub(crate) fn older_saves(paths: &Paths, change: impl FnOnce(&mut State)) {
    let file = temp("kept-older").join("state.toml");
    std::fs::copy(&paths.state, &file).unwrap();
    let mut state = State::load(&file);
    state.trusted_folders = None;
    state.git_tokens.clear();
    state.git_accounts.clear();
    state.git_last = None;
    state.git_to_forget.clear();
    state.external_agreed.clear();
    state.rest.clear();
    change(&mut state);
    state.save(&file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    let known = |line: &&str| !line.starts_with('#') && !line.starts_with("version = ");
    let text: Vec<&str> = text.lines().filter(known).collect();
    std::fs::write(&paths.state, text.join("\n") + "\n").unwrap();
}

/// A folder of a project, by the name the disk has for it.
pub(crate) fn folder(name: &str) -> PathBuf {
    let dir = temp(name);
    std::fs::write(dir.join("notes.txt"), "notes").unwrap();
    std::fs::canonicalize(dir).unwrap()
}

/// Whether the folder is trusted, once it is open.
pub(crate) fn trusts(h: &mut Window, folder: &Path) -> bool {
    h.state_mut().open_folder(folder.to_path_buf());
    settle(h);
    !h.state().is_restricted()
}

/// Two folders opened, the first one trusted.
fn one_trusted(paths: &Paths, name: &str) -> [PathBuf; 2] {
    let folders = ["yes", "no"].map(|end| folder(&format!("{name}-{end}")));
    let mut h = launched(paths);
    assert!(!trusts(&mut h, &folders[0]));
    h.state_mut().trust_folder();
    settle(&mut h);
    assert!(!trusts(&mut h, &folders[1]));
    closes(h);
    folders
}

#[test]
fn an_older_vyron_does_not_make_a_folder_trusted() {
    for (saves, refused) in [(1, true), (2, true), (3, true), (2, false)] {
        let data = temp("kept-older-trust");
        let paths = Paths::under(&data, &data);
        let [yes, no] = one_trusted(&paths, "kept-older");
        if !refused {
            // The VYRON of 20 December kept no such list.
            for file in ["refused.json", "refused.json.previous"] {
                std::fs::remove_file(data.join(file)).unwrap();
            }
        }
        for n in 0..saves {
            older_saves(&paths, |s| s.remember_file(&no.join(format!("{n}.txt"))));
        }
        let mut h = launched(&paths);
        // Only when a folder asks that did not before: the one refused did.
        let told = h.query_by_label(EN.sf_older_passed).is_some();
        assert_eq!(told, !refused, "{saves}");
        assert!(h.query_by_label(EN.sf_state_previous).is_none());
        assert!(!trusts(&mut h, &no), "{saves} {refused}: it was refused");
        assert!(trusts(&mut h, &yes), "{saves} {refused}");
        closes(h);
        // Said once, and still so.
        let mut h = launched(&paths);
        assert!(h.query_by_label(EN.sf_got_it).is_none());
        assert!(!trusts(&mut h, &no) && trusts(&mut h, &yes));
    }
}

/// The list of the folders refused, as another VYRON left it.
fn refuses(paths: &Paths, folders: &[&Path]) {
    let names: Vec<&str> = folders.iter().map(|f| f.to_str().unwrap()).collect();
    let text = serde_json::to_string(&names).unwrap();
    std::fs::write(paths.state.with_file_name("refused.json"), text).unwrap();
}

#[test]
fn a_folder_refused_is_not_trusted_whatever_the_copy_before_says() {
    let data = temp("kept-refused");
    let paths = Paths::under(&data, &data);
    let [yes, no] = one_trusted(&paths, "kept-refused");
    // The copy trusts one refused, one inside another refused, and one that
    // answers for a third: a project, which holds it.
    let [inside, held] = [no.join("inside"), yes.join("held")];
    for dir in [&inside, &held] {
        std::fs::create_dir(dir).unwrap();
    }
    std::fs::write(yes.join("Cargo.toml"), "[package]\n").unwrap();
    let other = folder("kept-refused-other");
    let mut state = State::load(&paths.state);
    let all = [&yes, &no, &inside, &other];
    all.iter().for_each(|f| state.trust(f));
    state.save_but_git(&paths.state).unwrap();
    state.remember_file(&yes.join("notes.txt"));
    state.save_but_git(&paths.state).unwrap();
    assert!(all.iter().all(|f| State::load(&paths.state).trusts(f)));
    refuses(&paths, &[&no, &held]);
    older_saves(&paths, |s| s.remember_folder(&inside));
    let mut h = launched(&paths);
    h.get_by_label(EN.sf_older_passed);
    let trusted = h.state().remembered().trusted_folders.clone();
    assert_eq!(trusted, Some(vec![other.clone()]));
    for refused in [&no, &inside, &yes, &held] {
        assert!(!trusts(&mut h, refused), "{}", refused.display());
    }
    assert!(trusts(&mut h, &other));
}

#[test]
fn with_nothing_to_say_who_was_trusted_nobody_is() {
    let previous = |paths: &Paths| vyron_core::safe_file::previous_of(&paths.state);
    let refused = |paths: &Paths| paths.state.with_file_name("refused.json");
    type Break<'a> = &'a dyn Fn(&Paths);
    let cases: [(&str, Break); 5] = [
        ("only the refused", &|p| {
            std::fs::remove_file(previous(p)).unwrap();
        }),
        ("the copy is damaged", &|p| {
            std::fs::write(previous(p), "not = [toml").unwrap();
            std::fs::remove_file(refused(p)).unwrap();
            std::fs::remove_file(vyron_core::safe_file::previous_of(&refused(p))).unwrap();
        }),
        ("the refused are damaged", &|p| {
            std::fs::write(refused(p), "[\"/home").unwrap();
            std::fs::write(vyron_core::safe_file::previous_of(&refused(p)), "").unwrap();
        }),
        ("the refused are of a newer one", &|p| {
            std::fs::write(refused(p), r#"{"version": 2, "folders": []}"#).unwrap();
        }),
        ("the copy is of a newer one", &|p| {
            std::fs::write(previous(p), "version = 2\n").unwrap();
        }),
    ];
    for (name, change) in cases {
        let data = temp("kept-nobody");
        let paths = Paths::under(&data, &data);
        let folders = one_trusted(&paths, "kept-nobody");
        older_saves(&paths, |s| s.remember_folder(&folders[0]));
        change(&paths);
        let mut h = launched(&paths);
        h.get_by_label(EN.sf_older_passed);
        let trusted = h.state().remembered().trusted_folders.clone();
        assert_eq!(trusted, Some(Vec::new()), "{name}");
        for folder in &folders {
            assert!(!trusts(&mut h, folder), "{name}");
        }
        closes(h);
        let mut h = launched(&paths);
        assert!(h.query_by_label(EN.sf_older_passed).is_none(), "{name}");
        assert!(!trusts(&mut h, &folders[0]), "{name}");
    }
}

#[test]
fn the_first_launch_with_the_trust_trusts_the_folders_known() {
    let data = temp("kept-first");
    let paths = Paths::under(&data, &data);
    let known = folder("kept-first-known");
    let mut state = State::default();
    state.remember_folder(&known);
    state.save(&paths.state).unwrap();
    older_saves(&paths, |_| {});
    let mut h = launched(&paths);
    // Nothing tells it from a VYRON of 20 December that left one restricted.
    h.get_by_label(EN.sf_known_trusted);
    assert!(h.query_by_label(EN.sf_older_passed).is_none());
    assert!(trusts(&mut h, &known));
    assert!(!trusts(&mut h, &folder("kept-first-new")));
    drop(h);
    // At once followed by the older one: its folders are not trusted.
    let since = folder("kept-first-since");
    older_saves(&paths, |s| s.remember_folder(&since));
    let mut h = launched(&paths);
    assert!(trusts(&mut h, &known) && !trusts(&mut h, &since));
}

#[test]
fn the_very_first_launch_says_nothing_of_the_folders() {
    let data = temp("kept-very-first");
    let h = launched(&Paths::under(&data, &data));
    assert!(h.query_by_label(EN.sf_got_it).is_none());
}

/// Two installations of one profile, opened in turn: nothing changes for the
/// person, and nothing is said.
#[test]
fn an_older_vyron_that_changed_nothing_for_the_folders_is_not_told() {
    let data = temp("kept-in-turn");
    let paths = Paths::under(&data, &data);
    let [yes, no] = one_trusted(&paths, "kept-in-turn");
    for round in 0..3 {
        older_saves(&paths, |s| s.remember_file(&yes.join("notes.txt")));
        let mut h = launched(&paths);
        assert!(h.query_by_label(EN.sf_got_it).is_none(), "{round}");
        assert!(trusts(&mut h, &yes) && !trusts(&mut h, &no), "{round}");
        closes(h);
    }
    // It opened another one, which asks now.
    let other = folder("kept-in-turn-other");
    older_saves(&paths, |s| s.remember_folder(&other));
    let mut h = launched(&paths);
    h.get_by_label(EN.sf_older_passed);
    assert!(!trusts(&mut h, &other) && trusts(&mut h, &yes));
}

/// One window stayed open, of the version before an update, and both save.
#[test]
fn a_window_of_an_older_vyron_beside_changes_no_trust() {
    let data = temp("kept-beside");
    let paths = Paths::under(&data, &data);
    let [yes, no] = one_trusted(&paths, "kept-beside");
    let later = folder("kept-beside-later");
    let mut h = launched(&paths);
    for round in 0..3 {
        older_saves(&paths, |s| s.remember_folder(&no));
        assert!(trusts(&mut h, &yes) && !trusts(&mut h, &no), "{round}");
        if round == 1 {
            assert!(!trusts(&mut h, &later));
            h.state_mut().trust_folder();
            settle(&mut h);
        }
    }
    assert!(h.query_by_label(EN.sf_older_passed).is_none());
    // Another window starts while the older one wrote last.
    older_saves(&paths, |s| s.remember_folder(&no));
    let mut two = launched(&paths);
    assert!(two.query_by_label(EN.sf_got_it).is_none(), "all as it was");
    assert!(trusts(&mut two, &yes) && !trusts(&mut two, &no));
    assert!(trusts(&mut two, &later));
    closes(two);
    closes(h);
    let mut h = launched(&paths);
    assert!(trusts(&mut h, &yes) && trusts(&mut h, &later) && !trusts(&mut h, &no));
}

/// What a newer VYRON keeps with the tabs of a folder is there after the
/// folder was opened and closed by this one.
#[test]
fn what_is_not_known_of_the_tabs_follows_a_folder_opened_again() {
    let data = temp("kept-unknown");
    let paths = Paths::under(&data, &data);
    worked(&paths);
    let text = std::fs::read_to_string(&paths.state).unwrap();
    // At the top, in the session, and in its first file.
    let text = text.replacen("version = 1\n", "version = 1\nmood = \"calm\"\n", 1);
    let text = text.replacen("[[session]]\n", "[[session]]\nzoom = 1.5\n", 1);
    let text = text.replacen("[[session.file]]\n", "[[session.file]]\nfolds = [3]\n", 1);
    std::fs::write(&paths.state, text).unwrap();
    for launch in 0..2 {
        let h = launched(&paths);
        assert_eq!(tabs(&h).len(), 3);
        closes(h);
        let text = std::fs::read_to_string(&paths.state).unwrap();
        for field in ["mood = \"calm\"\n", "zoom = 1.5\n", "folds = [3]\n"] {
            assert_eq!(text.matches(field).count(), 1, "{launch}: {field}{text}");
        }
    }
}

/// The lines of the journal.
pub(crate) fn journal(paths: &Paths) -> usize {
    let files = std::fs::read_dir(paths.state.with_file_name("journal"));
    let files = files.into_iter().flatten().flatten();
    files
        .map(|e| std::fs::read_to_string(e.path()).unwrap().lines().count())
        .sum()
}

/// Changes and saves a file.
fn works(h: &mut Window, file: &Path) {
    // It may be open since the visit before: only the window writes it then.
    if !file.exists() {
        std::fs::write(file, "notes").unwrap();
    }
    let before = std::fs::read_to_string(file).unwrap();
    h.state_mut().open_path_kept(file.to_path_buf());
    settle(h);
    h.event(egui::Event::Text("more ".into()));
    h.run();
    h.state_mut().run(CommandId::Save);
    settle(h);
    let after = std::fs::read_to_string(file).unwrap();
    assert_eq!(after.len(), before.len() + "more ".len(), "{after}");
}

#[test]
fn a_paused_journal_stays_so_when_a_lost_state_is_not_written_at_once() {
    for stopped in [true, false] {
        let data = temp("kept-pause-stop");
        let paths = Paths::under(&data, &data);
        let file = temp("kept-pause-stop-work").join("notes.md");
        let mut h = launched(&paths);
        works(&mut h, &file);
        h.state_mut().set_journal_paused(true);
        closes(h);
        let written = journal(&paths);
        std::fs::write(&paths.state, "not = [toml").unwrap();
        std::fs::write(vyron_core::safe_file::previous_of(&paths.state), "").unwrap();
        if stopped {
            // Killed once the damaged file is set aside.
            State::open(&paths.state);
        } else {
            // Something is in the way of the new file, for that launch.
            let new = vyron_core::safe_file::beside(&paths.state, "new");
            std::fs::create_dir(&new).unwrap();
            drop(launched(&paths));
            std::fs::remove_dir(&new).unwrap();
        }
        assert!(!paths.state.exists());
        for launch in 0..2 {
            let mut h = launched(&paths);
            let told = h.query_by_label_contains(sentence(EN.sf_state_lost));
            assert_eq!(told.is_some(), launch == 0, "{stopped}");
            works(&mut h, &file);
            assert_eq!(journal(&paths), written, "{stopped}, launch {launch}");
            closes(h);
        }
    }
}

#[test]
fn a_paused_journal_does_not_start_again_when_the_state_is_not_read() {
    for case in ["newer", "not readable", "lost"] {
        let data = temp("kept-pause");
        let paths = Paths::under(&data, &data);
        let file = temp("kept-pause-work").join("notes.md");
        let mut h = launched(&paths);
        works(&mut h, &file);
        assert!(journal(&paths) > 0);
        h.state_mut().set_journal_paused(true);
        closes(h);
        let written = journal(&paths);
        match case {
            "newer" => std::fs::write(&paths.state, "version = 2\n").unwrap(),
            // A folder is that on every system.
            "not readable" => {
                std::fs::remove_file(&paths.state).unwrap();
                std::fs::create_dir(&paths.state).unwrap();
            }
            _ => {
                std::fs::write(&paths.state, "not = [toml").unwrap();
                let previous = vyron_core::safe_file::previous_of(&paths.state);
                std::fs::write(previous, "").unwrap();
            }
        }
        // A second launch finds what the first one left.
        for launch in 0..2 {
            let mut h = launched(&paths);
            works(&mut h, &file);
            assert_eq!(journal(&paths), written, "{case}, launch {launch}");
            closes(h);
        }
        // Until the person says so.
        let mut h = launched(&paths);
        h.state_mut().set_journal_paused(false);
        works(&mut h, &file);
        assert!(journal(&paths) > written, "{case}");
    }
}

/// A command that has another name now, or that a newer VYRON has: its
/// shortcut waits in the file, and the settings are saved all the same.
#[test]
fn a_shortcut_for_an_unknown_command_does_not_stop_the_settings() {
    let data = temp("kept-shortcut");
    let paths = Paths::under(&data, &data);
    let newer = "[focus]\nquiet = true\n\n[keybindings]\n\"planet.land\" = \"Mod+Alt+L\"\n";
    std::fs::write(&paths.settings, newer).unwrap();
    let mut h = launched(&paths);
    let read = || std::fs::read_to_string(&paths.settings).unwrap();
    h.state_mut().change_settings(|s| s.editor.tab_size = 3);
    h.run();
    for kept in [
        "tab_size = 3",
        "quiet = true",
        "\"planet.land\" = \"Mod+Alt+L\"",
    ] {
        assert!(read().contains(kept), "{kept}: {}", read());
    }
    assert!(h.query_by_label(EN.sf_settings_not_saved).is_none());
    assert_eq!(h.state().problems(), [""; 0]);
    // Said, by its name, and once.
    h.get_by_label(&vyron_core::i18n::fill(
        EN.sf_unknown_shortcut,
        &[&"planet.land"],
    ));
    h.get_by_label(EN.sf_got_it).click();
    h.run();
    h.state_mut().change_settings(|s| s.editor.tab_size = 5);
    h.run();
    assert!(h.query_by_label(EN.sf_got_it).is_none());
    // Set back to its default, a setting leaves the file.
    h.state_mut().change_settings(|s| s.editor.tab_size = 4);
    assert!(!read().contains("tab_size"), "{}", read());
}

/// Nothing is wrong and nothing can be done: told at the first launch, not at
/// each one. Another shortcut, or the settings read again, and it is said.
#[test]
fn a_shortcut_for_an_unknown_command_is_not_said_at_each_launch() {
    let data = temp("kept-shortcut-once");
    let paths = Paths::under(&data, &data);
    let lands = "[keybindings]\n\"planet.land\" = \"Mod+Alt+L\"\n";
    let leaves = format!("{lands}\"planet.leave\" = \"Mod+Alt+J\"\n");
    for (text, said) in [
        (lands, true),
        (lands, false),
        (&*leaves, true),
        (&*leaves, false),
    ] {
        std::fs::write(&paths.settings, text).unwrap();
        let mut h = launched(&paths);
        let band = |h: &Window| h.query_by_label(EN.sf_got_it).is_some();
        assert_eq!(band(&h), said, "{text}");
        if said {
            h.get_by_label(EN.sf_got_it).click();
            h.run();
        }
        assert!(!band(&h));
        h.state_mut().run(CommandId::ReloadSettings);
        h.run();
        assert!(band(&h), "asked for again");
        closes(h);
    }
}

/// Emptied, with a copy only a newer VYRON understands: the settings are the
/// defaults, and what the person changes is kept.
#[test]
fn settings_emptied_with_a_copy_not_understood_can_be_changed() {
    let data = temp("kept-emptied-newer");
    let paths = Paths::under(&data, &data);
    let newer = "[files]\nauto_save = \"sometimes\"\n";
    let copy = vyron_core::safe_file::previous_of(&paths.settings);
    std::fs::write(copy, newer).unwrap();
    std::fs::write(&paths.settings, "").unwrap();
    for size in [3, 5] {
        let mut h = launched(&paths);
        h.state_mut().change_settings(|s| s.editor.tab_size = size);
        h.run();
        assert_eq!(h.state().settings().editor.tab_size, size);
        let text = std::fs::read_to_string(&paths.settings).unwrap();
        assert!(text.contains(&format!("tab_size = {size}")), "{text}");
        closes(h);
    }
}
