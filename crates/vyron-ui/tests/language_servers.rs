//! With real language servers, when they are installed: these tests are
//! ignored by default (`cargo test -- --ignored` runs them).

use egui::{Event, Key, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::time::{Duration, Instant};
use vyron_core::{CommandId, Locale};
use vyron_ui::{Options, Workbench};

/// Every label on screen, to say what was there when a test fails.
fn on_screen(h: &Harness<'static, Workbench>) -> String {
    h.query_all(egui_kittest::kittest::by())
        .filter_map(|n| n.accesskit_node().label())
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" | ")
}

/// The end of what the server wrote, when `RA_LOG_FILE` names its log.
fn server_log() -> String {
    let Some(path) = std::env::var_os("RA_LOG_FILE") else {
        return String::new();
    };
    let log = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = log.lines().collect();
    lines[lines.len().saturating_sub(80)..].join("\n")
}

/// Draws until `done`, for at most a minute.
fn until(h: &mut Harness<'static, Workbench>, what: &str, done: impl Fn(&Workbench) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "waited too long: {what}"
        );
        h.state_mut().wait_until_idle();
        // The window keeps moving while a server says it works.
        let _ = h.try_run();
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
#[ignore = "needs pyright-langserver"]
fn go_to_symbol_with_pyright() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-symbols-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("shop.py"),
        "LIMIT = 3\n\n\nclass Basket:\n    def __init__(self):\n        self.items = []\n\n    def add(self, item):\n        self.items.append(item)\n\n\ndef total(basket):\n    return len(basket.items)\n",
    )
    .unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![dir.join("shop.py")],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());

    // The server needs a moment to start: ask until the list comes.
    let start = Instant::now();
    loop {
        h.state_mut().run(CommandId::GoToSymbol);
        h.run();
        if h.state().palette_is_open() {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the server did not start"
        );
        std::thread::sleep(Duration::from_millis(200));
        h.run();
    }
    let start = Instant::now();
    while h.query_by_label("add").is_none() {
        assert!(start.elapsed() < Duration::from_secs(60), "no symbols came");
        h.run();
        std::thread::sleep(Duration::from_millis(50));
    }
    // The breadcrumbs may name the symbol of the caret too.
    for name in ["LIMIT", "Basket", "__init__", "total"] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    h.event(Event::Text("add".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(!h.state().palette_is_open());
    let caret = h.state().active_document().unwrap().buffer.caret_position();
    assert_eq!(caret, (7, 8), "on the name of `add`");
    let _ = std::fs::remove_dir_all(dir);
}

/// What is installed in the environment of the project is found: Pyright is
/// told where its Python is.
#[test]
#[ignore = "needs pyright-langserver and python3"]
fn pyright_reads_the_environment_of_the_project() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-venv-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let python = vyron_core::python::of_computer().expect("python3");
    let made = std::process::Command::new(python)
        .args(["-m", "venv", "--without-pip", ".venv"])
        .current_dir(&dir)
        .status();
    assert!(made.unwrap().success());
    // `lib/python3.14/site-packages`, or `Lib/site-packages` on Windows.
    let lib = dir.join(".venv").join("lib");
    let own = std::fs::read_dir(&lib)
        .unwrap()
        .flatten()
        .map(|e| e.path().join("site-packages"));
    let packages = own.chain([lib.join("site-packages")]).find(|p| p.is_dir());
    std::fs::write(packages.unwrap().join("basket.py"), "LIMIT = 3\n").unwrap();
    let file = dir.join("shop.py");
    std::fs::write(&file, "import basket\nimport nowhere\n").unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![file],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());
    until(&mut h, "the problems", |wb| wb.problem_counts() != (0, 0));
    h.state_mut().run(CommandId::ShowProblems);
    h.run_steps(3);
    let (errors, warnings) = h.state().problem_counts();
    assert_eq!(errors + warnings, 1, "{}", on_screen(&h));
    assert!(on_screen(&h).contains("\"nowhere\""), "{}", on_screen(&h));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs clangd"]
fn format_on_save_with_clangd() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-format-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.c");
    std::fs::write(&file, "int main(){return 0;}\n").unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![file.clone()],
        ..Options::default()
    });
    wb.change_settings(|s| {
        s.appearance.locale = Some(Locale::En);
        s.editor.format_on_save = true;
    });
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());
    // Once the server is ready (Go to Symbol answers), a save formats.
    let start = Instant::now();
    while !h.state().palette_is_open() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the server did not start"
        );
        h.state_mut().run(CommandId::GoToSymbol);
        h.run();
        std::thread::sleep(Duration::from_millis(200));
    }
    h.key_press(Key::Escape);
    h.run();
    // Escape gave the keyboard back to the text: what is typed goes there,
    // before the save (typed after it, it would make the formatting void).
    h.event(Event::Text("int x;".into()));
    h.run();
    h.state_mut().run(CommandId::Save);
    let formatted = |_: &Workbench| {
        std::fs::read_to_string(&file)
            .is_ok_and(|t| t.contains("int x;") && t.contains("int main() { return 0; }"))
    };
    until(&mut h, "the formatted file", formatted);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs clangd"]
fn code_actions_fix_with_clangd() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-actions-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.c");
    std::fs::write(&file, "int main() {\n  int x = 1\n  return x;\n}\n").unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![file.clone()],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the missing semicolon", |wb| {
        wb.problem_counts().0 > 0
    });
    let d = h.state_mut().active_document_mut().unwrap();
    // On `return`, where clangd sees the problem.
    let at = d.buffer.position_at(2, 4);
    d.buffer.set_caret(at, false);
    h.run();

    // The fix of the problem, among the actions: "insert ';'".
    h.state_mut().run(CommandId::CodeAction);
    h.run();
    assert!(h.state().palette_is_open());
    h.event(Event::Text("insert".into()));
    let text = |wb: &Workbench| wb.active_document().unwrap().buffer.text();
    let start = Instant::now();
    while !text(h.state()).contains("int x = 1;") {
        assert!(start.elapsed() < Duration::from_secs(60), "no fix");
        h.state_mut().wait_until_idle();
        h.run();
        if h.state().palette_is_open() {
            h.key_press(Key::Enter);
        }
        h.run();
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs rust-analyzer"]
fn code_actions_import_with_rust_analyzer() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-import-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    let file = dir.join("src/main.rs");
    std::fs::write(
        &file,
        "fn main() {\n    let m: HashMap<u8, u8> = HashMap::new();\n}\n",
    )
    .unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![file.clone()],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());
    let d = h.state_mut().active_document_mut().unwrap();
    let at = d.buffer.position_at(1, 13);
    d.buffer.set_caret(at, false);
    h.run();

    // The import comes from `codeAction/resolve`: its changes are asked
    // for once it is chosen.
    let text = |wb: &Workbench| wb.active_document().unwrap().buffer.text();
    let start = Instant::now();
    while !text(h.state()).contains("use std::collections::HashMap;") {
        if start.elapsed() >= Duration::from_secs(120) {
            // The problems found, in their panel, to say what the server saw.
            h.state_mut().run(CommandId::ShowProblems);
            h.run();
            panic!(
                "no import; errors and warnings {:?}; on screen: {}\n{}",
                h.state().problem_counts(),
                on_screen(&h),
                server_log()
            );
        }
        if !h.state().palette_is_open() {
            h.state_mut().run(CommandId::CodeAction);
            h.run();
            // While the server starts, nothing opens: what is typed then
            // would go into the code, and break the name to import.
            if !h.state().palette_is_open() {
                std::thread::sleep(Duration::from_millis(200));
                h.state_mut().wait_until_idle();
                h.run();
                continue;
            }
            h.event(Event::Text("import".into()));
        }
        // The list comes when the server answers, however long it
        // takes: on a busy machine, well after a few hundred ms.
        let asked = Instant::now();
        while h
            .query_all_by_label_contains("looking for what it can do")
            .next()
            .is_some()
        {
            assert!(
                asked.elapsed() < Duration::from_secs(60),
                "no answer; on screen: {}",
                on_screen(&h)
            );
            std::thread::sleep(Duration::from_millis(100));
            h.run();
        }
        std::thread::sleep(Duration::from_millis(300));
        h.state_mut().wait_until_idle();
        h.run();
        h.key_press(Key::Enter);
        h.run();
        // Still indexing, nothing offered yet: close, and ask again.
        if h.state().palette_is_open() {
            h.key_press(Key::Escape);
            h.run();
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs pyright-langserver"]
fn the_outline_follows_the_caret_with_pyright() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-outline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("shop.py"),
        "class Basket:\n    def add(self, item):\n        return item\n\n    def size(self):\n        return 0\n\n\ndef total():\n    return 1\n",
    )
    .unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![dir.join("shop.py")],
        ..Options::default()
    });
    wb.change_settings(|s| {
        s.appearance.locale = Some(Locale::En);
        s.layout.right_sidebar = true;
    });
    let mut h = Harness::builder()
        .with_size(vec2(1400.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());
    h.state_mut().run(CommandId::ShowOutline);
    let start = Instant::now();
    while h.query_by_label("total").is_none() {
        assert!(start.elapsed() < Duration::from_secs(60), "no outline came");
        h.run();
        std::thread::sleep(Duration::from_millis(50));
    }
    // A click goes to the symbol; it is then the one lit, and the
    // breadcrumbs end with it.
    h.get_by_role_and_label(Role::TreeItem, "size").click();
    h.run();
    h.run();
    let caret = h.state().active_document().unwrap().buffer.caret_position();
    assert_eq!(caret, (4, 8), "on the name of `size`");
    let row = h.get_by_role_and_label(Role::TreeItem, "size");
    assert_eq!(
        row.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True),
        "the symbol of the caret is lit"
    );
    // The breadcrumbs: the class, then the method.
    h.get_by_role_and_label(Role::Link, "Basket");
    h.get_by_role_and_label(Role::Link, "size").click();
    h.run();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs clangd"]
fn inlay_hints_with_clangd() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-inlay-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.cpp");
    std::fs::write(
        &file,
        "int add(int left, int right) { return left + right; }\nint main() {\n  auto total = add(1, 2);\n  return total;\n}\n",
    )
    .unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![file.clone()],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());
    let hints = |wb: &Workbench| -> Vec<(usize, usize, String)> {
        wb.active_document()
            .unwrap()
            .view
            .inlay
            .list
            .iter()
            .map(|h| (h.line, h.column, h.text.trim().to_owned()))
            .collect()
    };
    until(&mut h, "the hints", |wb| hints(wb).len() >= 3);
    let list = hints(h.state());
    assert!(list.contains(&(2, 19, "left:".to_owned())), "{list:?}");
    assert!(list.contains(&(2, 22, "right:".to_owned())), "{list:?}");
    assert!(
        list.iter()
            .any(|(l, c, t)| (*l, *c) == (2, 12) && t.contains("int")),
        "{list:?}"
    );
    // Written in the text, they move what follows on the screen, not in
    // the file: a click after them lands where it is aimed.
    assert!(!std::fs::read_to_string(&file).unwrap().contains("left:"));
    // A change of the text: asked again for the new version.
    h.event(Event::Text("// x\n".into()));
    let version = h.state().active_document().unwrap().buffer.version();
    until(&mut h, "new hints", |wb| {
        wb.active_document().unwrap().view.inlay.version == Some(version)
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs clangd"]
fn type_definition_and_implementation_with_clangd() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-goto-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("shapes.cpp");
    std::fs::write(
        &file,
        "struct Shape {\n  virtual double area() const = 0;\n};\nstruct Square : Shape {\n  double side = 1;\n  double area() const override { return side * side; }\n};\nint main() {\n  Square square;\n  return square.area() > 0;\n}\n",
    )
    .unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![file.clone()],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());
    // Once the server is ready (its hints come), the questions are asked.
    until(&mut h, "the server", |wb| {
        wb.active_document().unwrap().view.inlay.version.is_some()
    });
    let caret_at = |h: &mut Harness<'static, Workbench>, line: usize, column: usize| {
        let doc = h.state_mut().active_document_mut().unwrap();
        let at = doc.buffer.position_at(line, column);
        doc.buffer.set_caret(at, false);
    };
    let caret = |wb: &Workbench| wb.active_document().unwrap().buffer.caret_position();
    // The type of `square`: the struct Square, line 3.
    caret_at(&mut h, 9, 10);
    h.state_mut().run(CommandId::GoToTypeDefinition);
    until(&mut h, "the type", |wb| caret(wb).0 == 3);
    // The implementation of `Shape::area`: in Square, line 5.
    caret_at(&mut h, 1, 18);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::F12);
    until(&mut h, "the implementation", |wb| caret(wb).0 == 5);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs pyright-langserver"]
fn symbols_of_the_project_with_pyright() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-project-symbols-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("shop.py"),
        "class Basket:\n    def add_item(self, item):\n        pass\n",
    )
    .unwrap();
    std::fs::write(dir.join("main.py"), "print('Nora Petit')\n").unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![dir.join("main.py")],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());
    // The server needs a moment to start: Ctrl+T until the palette opens.
    let start = Instant::now();
    while !h.state().palette_is_open() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the server did not start"
        );
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::T);
        h.run();
        std::thread::sleep(Duration::from_millis(200));
    }
    h.event(Event::Text("Baske".into()));
    let start = Instant::now();
    while h.query_by_label("Basket").is_none() {
        assert!(start.elapsed() < Duration::from_secs(60), "no symbol came");
        h.state_mut().wait_until_idle();
        h.run();
        std::thread::sleep(Duration::from_millis(50));
    }
    h.key_press(Key::Enter);
    until(&mut h, "shop.py", |wb| {
        wb.active_document()
            .and_then(|d| d.path.as_ref())
            .is_some_and(|p| p.ends_with("shop.py"))
    });
    assert_eq!(
        h.state()
            .active_document()
            .unwrap()
            .buffer
            .caret_position()
            .0,
        0
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs clangd"]
fn format_only_the_selection_with_clangd() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-format-range-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.c");
    std::fs::write(&file, "int a(){return 1;}\nint b(){return 2;}\n").unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![file.clone()],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());
    until(&mut h, "the server", |wb| {
        wb.active_document().unwrap().view.inlay.version.is_some()
    });
    // The caret on the second line: only it is formatted.
    {
        let doc = h.state_mut().active_document_mut().unwrap();
        let at = doc.buffer.position_at(1, 3);
        doc.buffer.set_caret(at, false);
    }
    h.state_mut().run(CommandId::FormatSelection);
    let text = |wb: &Workbench| wb.active_document().unwrap().buffer.text();
    until(&mut h, "the line formatted", |wb| {
        text(wb).contains("int b() { return 2; }")
    });
    assert!(
        text(h.state()).starts_with("int a(){return 1;}\n"),
        "{}",
        text(h.state())
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs clangd"]
fn places_of_the_symbol_under_the_caret_with_clangd() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-marks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.cpp");
    // `total` three times as a variable, once in a comment, once in a
    // string: only the variable is marked, its assignments framed.
    let text = "int main() {\n  int total = 1;\n  // total\n  total = total + 2;\n  const char *s = \"total\";\n  return total;\n}\n";
    std::fs::write(&file, text).unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![file.clone()],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());
    let at = text.find("total").unwrap() + 2;
    h.state_mut()
        .active_document_mut()
        .unwrap()
        .buffer
        .set_caret(at, false);
    let marks = |wb: &Workbench| -> Vec<(usize, usize, bool)> {
        wb.active_document()
            .unwrap()
            .view
            .symbol_marks
            .list
            .iter()
            .map(|m| (m.line, m.start, m.write))
            .collect()
    };
    until(&mut h, "the places", |wb| marks(wb).len() >= 3);
    let list = marks(h.state());
    let lines: Vec<usize> = list.iter().map(|m| m.0).collect();
    assert!(!lines.contains(&2) && !lines.contains(&4), "{list:?}");
    assert!(list.contains(&(5, 9, false)), "{list:?}");
    assert!(list.iter().any(|m| m.0 == 3 && m.2), "{list:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs clangd"]
fn calls_of_a_function_with_clangd() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-calls-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.cpp");
    std::fs::write(
        &file,
        "int twice(int x) { return x * 2; }\nint add(int a, int b) { return twice(a) + b; }\nint main() {\n  int total = add(1, 2);\n  return add(total, 3);\n}\n",
    )
    .unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![file.clone()],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());
    until(&mut h, "the server", |wb| {
        wb.active_document().unwrap().view.inlay.version.is_some()
    });
    let caret_at = |h: &mut Harness<'static, Workbench>, line: usize, column: usize| {
        let doc = h.state_mut().active_document_mut().unwrap();
        let at = doc.buffer.position_at(line, column);
        doc.buffer.set_caret(at, false);
    };
    // Who calls `add`: main, twice.
    caret_at(&mut h, 1, 5);
    h.key_press_modifiers(egui::Modifiers::SHIFT | egui::Modifiers::ALT, Key::H);
    for _ in 0..200 {
        h.run_steps(2);
        if h.query_by_label_contains("Calls of “add” (2)").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    h.get_by_label_contains("Calls of “add” (2)");
    // A click goes to the second call, in main.
    h.get_by_label_contains("main — return add(total, 3);")
        .click();
    let caret = |wb: &Workbench| wb.active_document().unwrap().buffer.caret_position();
    until(&mut h, "the call", |wb| caret(wb) == (4, 9));
    // What `add` calls: twice, where it is defined.
    caret_at(&mut h, 1, 5);
    h.state_mut().run(CommandId::ShowOutgoingCalls);
    for _ in 0..200 {
        h.run_steps(2);
        if h.query_by_label_contains("What “add” calls (1)").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    h.get_by_label_contains("twice — int twice(int x)");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs clangd"]
fn semantic_highlighting_with_clangd() {
    use vyron_ui::highlight::Kind;
    let dir = std::env::temp_dir().join(format!("vyron-ui-semantic-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.cpp");
    // `count` is a parameter: where it is used too, not only declared.
    std::fs::write(
        &file,
        "struct Basket { int size; };\nint twice(int count) {\n  return count * 2;\n}\n",
    )
    .unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![file.clone()],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());
    until(&mut h, "the colors", |wb| {
        wb.active_document()
            .unwrap()
            .view
            .semantic
            .version
            .is_some()
    });
    let colors = &h.state().active_document().unwrap().view.semantic;
    let line2 = colors.of_line(2);
    assert!(
        line2
            .iter()
            .any(|s| (s.start, s.end, s.kind) == (9, 14, Kind::Parameter)),
        "{line2:?}"
    );
    let line0 = colors.of_line(0);
    assert!(
        line0
            .iter()
            .any(|s| (s.start, s.end, s.kind) == (7, 13, Kind::Type)),
        "{line0:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs rust-analyzer"]
fn names_that_change_are_underlined_with_rust_analyzer() {
    use vyron_ui::highlight::Kind;
    let dir = std::env::temp_dir().join(format!("vyron-ui-mutable-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    let file = dir.join("src/main.rs");
    std::fs::write(
        &file,
        "fn add(left: u32, right: u32) -> u32 {\n    let mut total = left;\n    total += right;\n    total\n}\n\nfn main() {\n    println!(\"{}\", add(1, 2));\n}\n",
    )
    .unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![file.clone()],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());
    // rust-analyzer answers before it has read the project: until `total`
    // is known to change.
    until(&mut h, "the names that change", |wb| {
        !wb.active_document()
            .unwrap()
            .view
            .semantic
            .mutable_of(2)
            .is_empty()
    });
    let colors = &h.state().active_document().unwrap().view.semantic;
    assert_eq!(colors.mutable_of(2)[0].start, 4, "{:?}", colors.of_line(2));
    assert!(colors.mutable_of(1).iter().any(|s| s.start == 12));
    // `left` and `right` are parameters, and do not change.
    assert!(
        colors
            .of_line(2)
            .iter()
            .any(|s| (s.start, s.end, s.kind) == (13, 18, Kind::Parameter)),
        "{:?}",
        colors.of_line(2)
    );
    assert!(colors.mutable_of(0).is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs rust-analyzer"]
fn code_lenses_with_rust_analyzer() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-lens-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    let file = dir.join("src/lib.rs");
    std::fs::write(
        &file,
        "pub trait Shape {\n    fn area(&self) -> f64;\n}\n\n\
         pub struct Square(pub f64);\n\n\
         impl Shape for Square {\n    fn area(&self) -> f64 {\n        self.0 * self.0\n    }\n}\n\n\
         pub struct Circle(pub f64);\n\n\
         impl Shape for Circle {\n    fn area(&self) -> f64 {\n        3.0 * self.0 * self.0\n    }\n}\n\n\
         #[test]\nfn a_square_of_two() {\n    assert_eq!(Square(2.0).area(), 4.0);\n}\n",
    )
    .unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![file.clone()],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());

    // The count of the implementations is resolved once the project is read.
    let start = Instant::now();
    while h.query_by_label("2 implementations").is_none() {
        assert!(start.elapsed() < Duration::from_secs(120), "no lens");
        std::thread::sleep(Duration::from_millis(200));
        h.state_mut().wait_until_idle();
        h.run();
    }
    assert!(h.query_all_by_label_contains("Run Test").next().is_some());
    h.get_by_label("2 implementations").click();
    h.run();
    h.get_by_label_contains("impl Shape for Circle");
    h.get_by_label_contains("impl Shape for Square");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs clangd"]
fn type_hierarchy_with_clangd() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-types-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("shapes.cpp");
    std::fs::write(
        &file,
        "struct Shape { virtual double area() const = 0; };\nstruct Named { const char* name; };\nstruct Circle : Shape, Named { double r; double area() const override { return 3.14 * r * r; } };\nstruct Square : Shape { double s; double area() const override { return s * s; } };\nint main() { Circle c; return (int)c.area(); }\n",
    )
    .unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![file.clone()],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());
    until(&mut h, "the server", |wb| {
        wb.active_document().unwrap().view.inlay.version.is_some()
    });
    let caret_at = |h: &mut Harness<'static, Workbench>, line: usize, column: usize| {
        let doc = h.state_mut().active_document_mut().unwrap();
        let at = doc.buffer.position_at(line, column);
        doc.buffer.set_caret(at, false);
    };
    let wait = |h: &mut Harness<'static, Workbench>, label: &str| {
        for _ in 0..200 {
            h.run_steps(2);
            if h.query_by_label_contains(label).is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        h.get_by_label_contains(label);
    };
    // What Circle derives from: Shape and Named.
    caret_at(&mut h, 2, 9);
    h.state_mut().run(CommandId::ShowSupertypes);
    wait(&mut h, "Supertypes of “Circle” (2)");
    h.get_by_label_contains("Named — struct Named");
    // What derives from Shape: Circle and Square; a click goes there.
    h.key_press(Key::Escape);
    h.run();
    caret_at(&mut h, 0, 9);
    h.state_mut().run(CommandId::ShowSubtypes);
    wait(&mut h, "Subtypes of “Shape” (2)");
    h.get_by_label_contains("Square — struct Square").click();
    let caret = |wb: &Workbench| wb.active_document().unwrap().buffer.caret_position();
    until(&mut h, "the subtype", |wb| caret(wb) == (3, 7));
    // Nothing derives from Square.
    h.state_mut().run(CommandId::ShowSubtypes);
    for _ in 0..200 {
        h.run_steps(2);
        if h.state()
            .message()
            .is_some_and(|m| m.text.contains("Nothing extends or implements “Square”"))
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        h.state()
            .message()
            .unwrap()
            .text
            .contains("Nothing extends or implements “Square”")
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Opens `files` (the last one shown) in a folder of their own, once its
/// server is ready.
fn opened(name: &str, files: &[(&str, &str)]) -> (Harness<'static, Workbench>, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("vyron-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (file, text) in files {
        let file = dir.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    let shown = dir.join(files.last().unwrap().0);
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![shown],
        ..Options::default()
    });
    wb.change_settings(|s| {
        s.appearance.locale = Some(Locale::En);
        s.editor.format_on_save = true;
    });
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |wb| wb.active_document().is_some());
    // Go to Symbol answers once the server is ready.
    let start = Instant::now();
    while !h.state().palette_is_open() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the server did not start: {}",
            on_screen(&h)
        );
        h.state_mut().run(CommandId::GoToSymbol);
        let _ = h.try_run();
        std::thread::sleep(Duration::from_millis(200));
    }
    h.key_press(Key::Escape);
    let _ = h.try_run();
    (h, dir)
}

/// The mistake is found, and a save formats.
fn finds_a_mistake_and_formats(
    h: &mut Harness<'static, Workbench>,
    file: &std::path::Path,
    formatted: &str,
) {
    until(h, "the mistake", |wb| wb.problem_counts().0 > 0);
    // Without a change there is nothing to save.
    h.event(Event::Text(" ".into()));
    let _ = h.try_run();
    h.state_mut().run(CommandId::Save);
    let start = Instant::now();
    loop {
        let _ = h.try_run();
        let text = std::fs::read_to_string(file).unwrap_or_default();
        if text == formatted {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "not formatted: {text:?}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
#[ignore = "needs gopls and go"]
fn go_is_checked_and_formatted_with_gopls() {
    let (mut h, dir) = opened(
        "gopls",
        &[
            ("go.mod", "module example.com/shop\n\ngo 1.21\n"),
            ("go.work", "go 1.21\n\nuse   .\n"),
            (
                "main.go",
                "package main\n\nfunc total(a int) int { return a }\n\nfunc main() {\n  total( \"three\" )\n}\n",
            ),
        ],
    );
    let file = dir.join("main.go");
    finds_a_mistake_and_formats(
        &mut h,
        &file,
        "package main\n\nfunc total(a int) int { return a }\n\nfunc main() {\n\ttotal(\"three\")\n}\n",
    );
    // The same server reads `go.work`, by its own name.
    let work = dir.join("go.work");
    h.state_mut().open_path(work.clone());
    until(&mut h, "go.work", |wb| {
        wb.active_document()
            .is_some_and(|d| d.path.as_deref() == Some(work.as_path()))
    });
    finds_a_mistake_and_formats(&mut h, &work, "go 1.21\n\nuse .\n");
    // And `go.mod`.
    h.state_mut().open_path(dir.join("go.mod"));
    until(&mut h, "go.mod", |wb| {
        wb.active_document()
            .is_some_and(|d| d.language == vyron_core::Language::GoMod)
    });
    h.event(Event::Text("nothing ".into()));
    until(&mut h, "the mistake of go.mod", |wb| {
        wb.problem_counts().0 > 1
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs rythme"]
fn rythme_is_checked_and_formatted_with_its_server() {
    let (mut h, dir) = opened(
        "rythme",
        &[
            (
                "rythme.toml",
                "name = \"shop\"\nversion = \"0.1.0\"\nentry = \"src/main.ry\"\n",
            ),
            (
                "src/main.ry",
                "fn total(cart) = sum(cart)\n\nprint(  totl([1 2]))\n",
            ),
        ],
    );
    let file = dir.join("src/main.ry");
    finds_a_mistake_and_formats(
        &mut h,
        &file,
        "fn total(cart) = sum(cart)\n\nprint(totl([1 2]))\n",
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// With ShellCheck and shfmt the script is checked and formatted; without
/// them the person is told. Nothing to try without the server: these three
/// are not among what the machines of the project install.
#[test]
#[ignore = "needs bash-language-server"]
fn a_script_is_checked_and_formatted_or_what_is_missing_is_said() {
    if vyron_core::process::which("bash-language-server").is_none() {
        eprintln!("bash-language-server is not here: nothing was tried");
        return;
    }
    let (mut h, dir) = opened(
        "bash",
        &[(
            "deploy.sh",
            "#!/bin/sh\nif true; then\n  total = 3\n  echo   Nora\nfi\n",
        )],
    );
    let said = h.state().message().map(|m| m.text.clone());
    let said = said.unwrap_or_default();
    if let Some((names, line)) = vyron_core::shfmt::missing(&["shellcheck", "shfmt"]) {
        assert!(said.contains(&names) && said.contains(&line), "{said}");
    } else {
        assert!(!said.contains("ShellCheck"), "nothing is missing: {said}");
        let file = dir.join("deploy.sh");
        finds_a_mistake_and_formats(
            &mut h,
            &file,
            "#!/bin/sh\nif true; then\n  total = 3\n  echo Nora\nfi\n",
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}
