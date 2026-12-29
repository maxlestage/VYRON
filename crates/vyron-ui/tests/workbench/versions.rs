//! Two versions of VYRON on the same files, in turn: a newer one, whose
//! files this one does not write over, and an older one, which writes them
//! without what it does not know.

use crate::common::*;
use crate::kept::*;
use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::{NodeT, Queryable};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use vyron_core::CommandId;
use vyron_core::i18n::EN;
use vyron_extensions::{Library, Sandbox, catalog};
use vyron_settings::Paths;
use vyron_understand::test_radar::{History, Run};

/// The files of VYRON and a project, both of one person.
struct Place {
    paths: Paths,
    /// Its name on the disk.
    project: PathBuf,
}

impl Place {
    /// Where VYRON was never opened, with an extension installed.
    fn new(name: &str) -> Place {
        let data = temp(name);
        let place = Place {
            paths: Paths::under(&data, &data),
            project: folder(&format!("{name}-project")),
        };
        std::fs::write(place.project.join("main.py"), "print(1)\n").unwrap();
        std::fs::create_dir(place.project.join(".vyron")).unwrap();
        let mut catalog = catalog(&Sandbox::new()).into_iter().map(Result::unwrap);
        let case = catalog.find(|p| p.manifest.id == "vyron.case").unwrap();
        let mut library = Library::open(&place.paths.extensions);
        library.install(&case).unwrap();
        // A file the agent changed, a long time ago.
        let task = place.task();
        std::fs::create_dir_all(&task).unwrap();
        let run = serde_json::json!({
            "v": 1, "root": place.project, "request": "Add a price", "at": 1_766_500_000_000_u64,
        });
        std::fs::write(task.join("run.json"), run.to_string()).unwrap();
        place
    }

    /// A file kept beside the state.
    fn beside(&self, name: &str) -> PathBuf {
        self.paths.state.with_file_name(name)
    }

    /// The copies of the files the agent changed at one request.
    fn task(&self) -> PathBuf {
        let of_project = vyron_filesystem::history::folder(&self.paths.copies, &self.project);
        of_project.join("1766500000000-1-0")
    }

    fn memory(&self) -> PathBuf {
        vyron_understand::memory::path(&self.project)
    }
}

/// A provider that asks for a key.
fn provider() -> &'static str {
    let mut all = vyron_ai::CATALOG.iter();
    all.find(|entry| entry.needs_key).unwrap().id
}

/// Everything a person does that writes a file of VYRON.
fn a_day(h: &mut Window, place: &Place) {
    if !trusts(h, &place.project) {
        h.state_mut().trust_folder();
    }
    settle(h);
    // It may be open since the day before: only the window writes it.
    let notes = place.project.join("notes.txt");
    let before = std::fs::read_to_string(&notes).unwrap();
    h.state_mut().open_path_kept(notes.clone());
    settle(h);
    h.event(Event::Text("more ".into()));
    h.run();
    h.state_mut().run(CommandId::Save);
    settle(h);
    assert_ne!(std::fs::read_to_string(&notes).unwrap(), before);
    h.state_mut().change_settings(|s| {
        s.editor.tab_size = 3;
        s.ai.provider = provider().into();
        // Nobody answers there.
        let nowhere = "http://127.0.0.1:9/v1".into();
        s.ai.addresses.insert(provider().into(), nowhere);
    });

    // The arguments of a program.
    h.state_mut().open_path_kept(place.project.join("main.py"));
    settle(h);
    h.state_mut().run(CommandId::ShowDebugger);
    h.run();
    let field = egui::Id::unique("vyron-debug-arguments");
    h.ctx.memory_mut(|m| m.request_focus(field));
    h.run();
    h.event(Event::Text("-v ".into()));
    h.run();

    // A note of the project.
    h.state_mut().run(CommandId::ShowMemory);
    h.run();
    if h.query_by_label_contains(EN.pm_new).is_some() {
        h.key_press(Key::Escape);
        h.run();
        h.state_mut().run(CommandId::PinNote);
        h.run();
        h.run();
        h.event(Event::Text("Prices are in cents".into()));
        h.run();
        h.get_by_label(EN.save).click();
        h.run();
    }
    h.key_press(Key::Escape);
    h.run();

    // An extension is turned off, or put back.
    h.state_mut().run(CommandId::ShowExtensions);
    h.step();
    settle(h);
    let switch = format!("{} Case", EN.ext_enabled);
    if let Some(switch) = h.query_by_label(&switch) {
        switch.click();
    } else {
        // Lower than the window shows, when the path of a file is long.
        let install = |h: &Window| h.get_all_by_label(EN.ext_install).next().unwrap().rect();
        h.get_all_by_label(EN.ext_install)
            .next()
            .unwrap()
            .scroll_to_me();
        settle(h);
        assert!(install(h).bottom() < h.ctx.content_rect().bottom());
        h.get_all_by_label(EN.ext_install).next().unwrap().click();
        h.run();
        h.get_by_label(EN.ext_allow).click();
    }
    h.run();

    // A key.
    h.key_press_modifiers(Modifiers::COMMAND, Key::L);
    h.run();
    h.run();
    h.get_by_label("Assistant settings").click();
    h.run();
    h.run();
    h.get_by_role(egui::Role::PasswordInput).click();
    h.run();
    h.event(Event::Text("words, not a key".into()));
    h.run();
    h.get_by_label(EN.ai_key_save_test).click();
    h.run();
    settle(h);
    h.key_press(Key::Escape);
    h.run();

    // A folder that is not trusted, and a text that is not saved.
    let other = folder("versions-other");
    assert!(!trusts(h, &other));
    h.state_mut().open_folder(place.project.clone());
    settle(h);
    types(h, "not saved");
}

/// A file of a newer VYRON.
struct Newer {
    file: fn(&Place) -> PathBuf,
    text: fn(&Place) -> String,
    /// What the person reads, and where: a command that shows it, or none for
    /// the band.
    said: &'static str,
    shown_by: Option<CommandId>,
}

/// Every file nobody could write again, whose format has a number.
const NEWER: [Newer; 11] = [
    Newer {
        file: |p| p.paths.state.clone(),
        text: |_| "version = 2\n[planets]\nearth = 1\n".into(),
        said: EN.sf_state_newer,
        shown_by: None,
    },
    Newer {
        file: |p| p.beside("refused.json"),
        text: |_| r#"{"version": 2, "folders": {"all": []}}"#.into(),
        said: EN.sf_refused_newer,
        shown_by: None,
    },
    Newer {
        file: |p| p.beside("unsaved.json"),
        text: |_| r#"{"version": 2, "texts": ["a poem"]}"#.into(),
        said: EN.sf_kept_newer,
        shown_by: None,
    },
    Newer {
        file: |p| p.beside("unsaved-9-0.json"),
        text: |_| r#"{"version": 2, "texts": ["a poem"]}"#.into(),
        said: EN.sf_kept_newer,
        shown_by: None,
    },
    Newer {
        file: |p| p.paths.keys.clone(),
        text: |_| "version = 2\n[custom]\nkey = \"words\"\n".into(),
        said: EN.sf_kept_newer,
        shown_by: None,
    },
    Newer {
        file: |p| p.beside("debug.json"),
        text: |_| r#"{"version": 2, "programs": []}"#.into(),
        said: EN.sf_kept_newer,
        shown_by: None,
    },
    Newer {
        file: |p| p.beside("projects.json"),
        text: |_| r#"{"version": 2, "projects": {"by": "planet"}}"#.into(),
        said: EN.sf_kept_newer,
        shown_by: None,
    },
    Newer {
        file: |p| p.paths.extensions.join("state.toml"),
        text: |_| "version = 2\noff = [\"vyron.case\"]\n".into(),
        said: EN.sf_kept_newer,
        shown_by: None,
    },
    Newer {
        file: Place::memory,
        text: |_| r#"{"version": 2, "entries": {"new": "shape"}}"#.into(),
        said: EN.sf_kept_newer,
        shown_by: None,
    },
    Newer {
        file: |p| p.paths.online.join("shop-main").join("online.toml"),
        text: |_| "version = 99\nplanet = \"earth\"\n".into(),
        said: EN.ol_f_newer,
        shown_by: Some(CommandId::ShowOnlineProjects),
    },
    Newer {
        file: |p| p.task().join("entries.jsonl"),
        text: |_| "{\"v\":2,\"planet\":\"earth\"}\n".into(),
        said: EN.fk_newer,
        shown_by: Some(CommandId::ShowAgentFiles),
    },
];

/// What else is kept there, and why no version is refused.
const OTHERS: [&str; 21] = [
    // Its version is refused in the tests of `vyron-journal`.
    "ai-journal",
    // Its version is refused in the tests of `talk`: its name is the
    // identity of the project.
    "conversations",
    // Read setting by setting: what is not known is told and kept.
    "config.toml",
    // One word, one theme, one try: a text of the person.
    "dictionary.txt",
    "themes",
    "playground",
    // Lines read one by one, never written again: another format takes
    // another name.
    "journal",
    "history",
    "test-radar",
    "builds",
    "speeds",
    "health",
    // Its version is refused in the tests of `vyron-workflow`.
    "workflows",
    // The same in those of `vyron-artifacts`.
    "artifacts",
    // Made again when they are lost.
    "dependencies",
    "embeddings",
    "logs",
    "agent-copies",
    "tried-lines",
    // Pictures, only ever shown.
    "test-shots",
    // Read at once, then gone.
    "recordings",
];

/// Written by a newer VYRON, a file is the same to the byte after a whole
/// visit of this one, under its name, and the person was told.
#[test]
fn a_file_of_a_newer_vyron_is_not_changed_by_a_whole_visit() {
    for case in NEWER {
        let place = Place::new("versions-newer");
        let file = (case.file)(&place);
        let text = (case.text)(&place);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, &text).unwrap();
        // Told at each visit, once.
        for visit in 0..2 {
            let what = format!("{}, visit {visit}", file.display());
            let mut h = launched(&place.paths);
            h.state_mut().open_folder(place.project.clone());
            settle(&mut h);
            let said = |h: &Window| h.query_all_by_label_contains(sentence(case.said)).count();
            if case.shown_by.is_none() {
                assert_eq!(said(&h), 1, "{what}");
                h.get_by_label(EN.sf_got_it).click();
                h.run();
            }
            a_day(&mut h, &place);
            assert!(h.query_by_label(EN.sf_got_it).is_none(), "{what}: once");
            if let Some(command) = case.shown_by {
                h.state_mut().run(command);
                h.run();
                settle(&mut h);
                assert!(said(&h) > 0, "{what}");
            }
            closes(h);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text, "{what}");
            assert!(aside(&file).is_empty(), "{what}");
        }
    }
}

/// A file kept beside the others has a case above, or a line that says why
/// it needs none.
#[test]
fn every_file_kept_has_a_case() {
    let place = Place::new("versions-names");
    // A new place does not compile here: give it a case too.
    let Paths {
        settings: _,
        themes: _,
        state: _,
        logs: _,
        keys: _,
        extensions: _,
        history: _,
        online: _,
        remote: _,
        agent_copies: _,
        agents: _,
        copies: _,
        conversations: _,
        ai_journal: _,
    } = &place.paths;
    let mut h = launched(&place.paths);
    a_day(&mut h, &place);
    closes(h);
    let mut names = BTreeSet::new();
    let data = place.paths.state.parent().unwrap();
    for entry in std::fs::read_dir(data).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        // The copy of the time before, and the locks, go with their file.
        let name = name.trim_end_matches(".previous");
        if !name.ends_with(".lock") {
            names.insert(name.to_owned());
        }
    }
    let known: BTreeSet<String> = NEWER
        .iter()
        .map(|case| (case.file)(&place))
        .filter_map(|file| {
            let inside = file.strip_prefix(data).ok()?.iter().next()?;
            Some(inside.to_str().unwrap().to_owned())
        })
        .chain(OTHERS.map(str::to_owned))
        .collect();
    let of_a_window = |name: &str| name.starts_with("unsaved-");
    for name in &names {
        assert!(
            known.contains(name) || of_a_window(name),
            "{name}: a file with no case"
        );
    }
    // A whole visit writes these: the test above would prove nothing if it
    // did not.
    assert!(names.iter().any(|name| of_a_window(name)), "{names:?}");
    for case in NEWER.iter().filter(|case| case.shown_by.is_none()) {
        let file = (case.file)(&place);
        let unsaved = file.to_string_lossy().contains("unsaved");
        assert!(unsaved || file.exists(), "{}", file.display());
    }
}

/// Changes a file in place, as another VYRON would.
fn rewrites(file: &Path, change: impl FnOnce(&str) -> String) {
    let before = std::fs::read_to_string(file).unwrap();
    let after = change(&before);
    assert_ne!(before, after, "{}", file.display());
    std::fs::write(file, after).unwrap();
}

/// The journal of the month, the only one there is.
fn journal_file(place: &Place) -> PathBuf {
    let folder = std::fs::read_dir(place.beside("journal")).unwrap();
    folder.map(|e| e.unwrap().path()).max().unwrap()
}

/// A newer VYRON that only added something, this one for a day, then the
/// newer one: it finds all it had added.
#[test]
fn what_a_newer_vyron_added_is_there_after_a_day_of_this_one() {
    let place = Place::new("versions-added");
    let mut h = launched(&place.paths);
    h.state_mut().open_folder(place.project.clone());
    settle(&mut h);
    a_day(&mut h, &place);
    closes(h);

    // At the top of each file, and in what a list holds.
    let on_top = |text: &str| format!("planet = 1\n{text}");
    let in_objects = |text: &str| text.replacen("{\n", "{\n\"planet\": 1,\n", 1);
    let paths = &place.paths;
    let extensions = paths.extensions.join("state.toml");
    type Adds<'a> = &'a dyn Fn(&str) -> String;
    let files: [(PathBuf, Adds); 7] = [
        (paths.state.clone(), &on_top),
        (paths.settings.clone(), &on_top),
        (paths.keys.clone(), &on_top),
        (extensions, &on_top),
        (place.beside("debug.json"), &in_objects),
        (place.memory(), &in_objects),
        (journal_file(&place), &|t| format!("{{\"planet\":1}}\n{t}")),
    ];
    for (file, change) in &files {
        rewrites(file, change);
    }
    for day in 0..2 {
        let mut h = launched(&place.paths);
        assert!(h.query_by_label(EN.sf_got_it).is_none(), "{day}");
        a_day(&mut h, &place);
        closes(h);
        for (file, _) in &files {
            let text = std::fs::read_to_string(file).unwrap();
            let kept = text.matches("planet").count();
            assert_eq!(kept, 1, "{day}: {} {text}", file.display());
        }
    }
}

/// This VYRON, one of before that writes the same files, then this one: the
/// person loses nothing, trusts nobody new, and no file is called damaged.
#[test]
fn an_older_vyron_in_the_middle_loses_nothing() {
    let place = Place::new("versions-turn");
    let notes = place.project.join("notes.txt");
    let mut h = launched(&place.paths);
    h.state_mut().open_folder(place.project.clone());
    settle(&mut h);
    a_day(&mut h, &place);
    let refused = h.state().remembered().recent_folders.clone();
    let refused = refused.into_iter().find(|f| *f != place.project).unwrap();
    closes(h);
    let written = journal(&place.paths);
    let saved = || vyron_filesystem::history::versions(&place.paths.history, &notes).len();
    let saves = saved();
    assert!(written > 0 && saves > 0);

    // A day of the older one, which opens a folder of its own.
    let since = folder("versions-turn-since");
    older_saves(&place.paths, |s| s.remember_folder(&since));
    rewrites(&place.paths.settings, |text| {
        text.replace("tab_size = 3", "tab_size = 6")
    });
    rewrites(&place.memory(), |text| text.replace("cents", "centimes"));
    rewrites(&journal_file(&place), |text| {
        let last = text.lines().next_back().unwrap().to_owned();
        format!("{text}{last}\n")
    });
    // It names what it keeps of the project after its folder.
    let ran = |command: &str| Run {
        command: command.into(),
        ..Run::default()
    };
    let by_path = History::of(&place.beside("test-radar"), &place.project);
    by_path.add(&ran("echo older")).unwrap();
    let left = r#"[{"text":"older text","path":null,"name":"","line":0,"column":0}]"#;
    std::fs::write(place.beside("unsaved.json"), left).unwrap();

    let mut h = launched(&place.paths);
    // The folder of the other one asks: said, and nothing else is.
    h.get_by_label(EN.sf_older_passed);
    for text in [
        EN.sf_state_previous,
        EN.sf_state_lost,
        EN.sf_keys_lost,
        EN.sf_refused_lost,
        EN.sf_extensions_previous,
        EN.sf_unsaved_lost,
        EN.sf_kept_newer,
    ] {
        let said = h.query_by_label_contains(sentence(text));
        assert!(said.is_none(), "{text}");
    }
    assert_eq!(drafts(&h), ["not saved", "older text"]);
    assert_eq!(h.state().settings().editor.tab_size, 6);
    assert!(trusts(&mut h, &place.project));
    assert!(!trusts(&mut h, &refused) && !trusts(&mut h, &since));
    assert!(trusts(&mut h, &place.project));
    assert!(tabs(&h).contains(&"main.py".to_owned()), "{:?}", tabs(&h));
    let memory = &h.state().understand.memory.memory;
    assert_eq!(memory.entries[0].title, "Prices are in centimes");
    assert!(journal(&place.paths) > written);
    assert_eq!(saved(), saves);
    // What it kept of the project joined the rest, once.
    h.state_mut().run(CommandId::ShowTestRadar);
    settle(&mut h);
    let runs = h.state().understand.test_radar.runs.iter();
    let runs: Vec<&str> = runs.map(|run| run.command.as_str()).collect();
    assert_eq!(runs, ["echo older"]);
    closes(h);

    // The key, the arguments of the program, the extension turned off.
    let keys = vyron_settings::Keys::load(&place.paths.keys);
    assert_eq!(keys.get(provider()).as_deref(), Some("words, not a key"));
    let library = Library::open(&place.paths.extensions);
    let case = library.get("vyron.case").unwrap();
    assert!(!case.enabled && !case.modified);
    let debug = std::fs::read_to_string(place.beside("debug.json")).unwrap();
    assert!(debug.contains("\"-v \""), "{debug}");
    let data = place.paths.state.parent().unwrap();
    for entry in std::fs::read_dir(data).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        assert!(!name.contains(".damaged-"), "{name}");
    }
}

/// A newer list of the extensions, noticed while a window is open: what is on
/// there can still be turned off, and nothing else is offered.
#[test]
fn an_extension_on_can_be_turned_off_when_a_newer_list_comes() {
    let place = Place::new("versions-late");
    let mut catalog = catalog(&Sandbox::new()).into_iter().map(Result::unwrap);
    let encode = catalog.find(|p| p.manifest.id == "vyron.encode").unwrap();
    let mut library = Library::open(&place.paths.extensions);
    library.install(&encode).unwrap();
    let mut h = launched(&place.paths);
    h.state_mut().run(CommandId::ShowExtensions);
    h.step();
    settle(&mut h);
    let names = [&encode.manifest.name, "Case"].map(|name| format!("{} {name}", EN.ext_enabled));
    let shown = |h: &Window| names.clone().map(|name| h.query_by_label(&name).is_some());
    assert_eq!(shown(&h), [true, true]);
    let file = place.paths.extensions.join("state.toml");
    let newer = "version = 2\n";
    std::fs::write(&file, newer).unwrap();
    for (name, left) in [(&names[1], [true, false]), (&names[0], [false, false])] {
        // Below what is seen when the place of the file, said above, is long.
        h.get_by_label(name).scroll_to_me();
        h.run();
        h.get_by_label(name).click();
        h.run();
        assert_eq!(shown(&h), left);
        assert!(h.query_by_label(EN.ext_uninstall).is_none());
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
}

/// Git changes the memory of the project just before a note is saved: what was
/// typed stays there, to be saved once the file can be read again.
#[test]
fn a_note_typed_stays_when_the_memory_can_no_longer_be_read() {
    let marks = "<<<<<<< ours\n{}\n=======\n{}\n>>>>>>> theirs\n";
    for text in ["{\"version\": 2, \"entries\": []}", marks] {
        let place = Place::new("versions-note");
        let mut h = launched(&place.paths);
        h.state_mut().open_folder(place.project.clone());
        settle(&mut h);
        h.state_mut().run(CommandId::PinNote);
        h.run();
        h.run();
        h.event(Event::Text("Prices are in cents".into()));
        h.run();
        h.get_by_label(EN.save).click();
        std::fs::write(place.memory(), text).unwrap();
        h.run();
        let typed = |h: &Window| {
            let form = h.state().understand.memory.form.as_ref();
            form.map(|form| form.title.clone())
        };
        let read = || std::fs::read_to_string(place.memory()).unwrap();
        // Before the next look at the file, and after.
        for _ in 0..2 {
            assert_eq!(typed(&h).as_deref(), Some("Prices are in cents"), "{text}");
            assert!(h.state().understand.memory.error.is_some());
            assert_eq!(read(), text);
            // On the screen too, to be copied; nothing says it can be saved.
            assert!(h.query_all_by_value("Prices are in cents").count() > 0);
            assert!(h.get_by_label(EN.save).accesskit_node().is_disabled());
            std::thread::sleep(std::time::Duration::from_millis(2100));
            h.run();
        }
        std::fs::write(place.memory(), "{\"version\": 1, \"entries\": []}").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2100));
        h.run();
        h.get_by_label(EN.save).click();
        h.run();
        assert_eq!(typed(&h), None);
        assert!(read().contains("Prices are in cents"), "{}", read());
    }
}

/// A key given with a file of a newer VYRON and no keychain serves until VYRON
/// closes: the panel says that, and not that it is kept.
#[test]
fn a_key_that_cannot_be_kept_is_said_to_last_until_vyron_closes() {
    let place = Place::new("versions-key");
    let newer = "version = 2\n";
    std::fs::write(&place.paths.keys, newer).unwrap();
    let mut h = launched(&place.paths);
    h.get_by_label(EN.sf_got_it).click();
    h.run();
    h.state_mut().change_settings(|s| {
        s.ai.provider = provider().into();
        let nowhere = "http://127.0.0.1:9/v1".into();
        s.ai.addresses.insert(provider().into(), nowhere);
    });
    h.key_press_modifiers(Modifiers::COMMAND, Key::L);
    h.run();
    h.run();
    h.event(Event::Text("What is this?".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let asks = |h: &Window| h.query_by_label_contains(EN.ai_add_key).is_some();
    assert!(asks(&h));
    h.get_by_label("Assistant settings").click();
    h.run();
    h.run();
    assert!(h.query_by_label(EN.ai_key_for_now).is_none());
    h.get_by_role(egui::Role::PasswordInput).click();
    h.run();
    h.event(Event::Text("words, not a key".into()));
    h.run();
    h.get_by_label(EN.ai_key_save_test).click();
    h.run();
    settle(&mut h);
    h.get_by_label(EN.ai_key_for_now);
    h.get_by_label_contains(sentence(EN.sf_kept_newer));
    assert!(h.query_by_label(EN.ai_key_in_file).is_none());
    // Asked again, it is tried: nobody answers there.
    h.get_by_label(EN.ai_key_save_test).click();
    h.run();
    settle(&mut h);
    assert!(
        h.query_by_label_contains(sentence(EN.sf_kept_newer))
            .is_none()
    );
    h.get_by_label(EN.ai_key_for_now);
    h.key_press(Key::Escape);
    h.run();
    assert!(!asks(&h), "it has a key now");
    assert_eq!(std::fs::read_to_string(&place.paths.keys).unwrap(), newer);
}
