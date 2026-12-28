//! The extensions written in Rythme: a program and its `extension.toml`, run
//! for real by the interpreter VYRON keeps, in the sandbox of every other.

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use vyron_extensions::service::{Answer, Ready, Trouble};
use vyron_extensions::{
    Api, InstallError, Library, Manifest, ManifestError, Outcome, Package, Permission, Pressed,
    Reach, Request, RunError, Sandbox, Signer, Talk, catalog, panel::Item,
};

/// One for all these tests: the interpreter is compiled once.
static SANDBOX: LazyLock<Sandbox> = LazyLock::new(Sandbox::new);

/// A folder of its own for a test, empty.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-rythme-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The manifest of an extension in Rythme with every permission but those
/// left out.
fn manifest(without: &str) -> String {
    let every = ["editor.read", "editor.write", "project.read", "notify"];
    let permissions: Vec<&str> = every.into_iter().filter(|p| *p != without).collect();
    format!(
        "id = \"nora.test\"\nname = \"Test\"\nversion = \"1.0.0\"\napi = \"1.1\"\n\
         main = \"main.ry\"\npermissions = {permissions:?}\n\n[[commands]]\nid = \"go\"\ntitle = \"Go\"\n"
    )
}

/// An extension in Rythme, checked as one of a folder.
fn package(program: &str) -> Result<Package, InstallError> {
    Package::new(&SANDBOX, &manifest(""), program.into(), None)
}

/// Runs an extension once installed, as VYRON does.
fn installed(package: &Package, project: Option<&Path>, request: Request) -> Ran {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = folder(&format!("run-{next}"));
    let mut library = Library::open(&dir);
    library.install(package).unwrap();
    let library = Library::open(&dir);
    let runner = library.get(&package.manifest.id).unwrap().runner(&SANDBOX);
    let (reply, logs) = runner.run_logged(project, request);
    std::fs::remove_dir_all(dir).unwrap();
    Ran {
        said: reply.map(|reply| Outcome {
            reply,
            logs: Vec::new(),
        }),
        logs: logs.join("\n"),
    }
}

/// What came of a command, and its log.
struct Ran {
    said: Result<Outcome, RunError>,
    logs: String,
}

impl Ran {
    fn replaces(&self) -> Option<&str> {
        self.said
            .as_ref()
            .unwrap()
            .reply
            .replace_selection
            .as_deref()
    }

    fn notifies(&self) -> Option<&str> {
        self.said.as_ref().unwrap().reply.notify.as_deref()
    }
}

fn request(command: &str, selection: &str, locale: &str) -> Request {
    Request {
        command: command.into(),
        language: "python".into(),
        locale: locale.into(),
        selection: Some(selection.into()),
        text: Some("nora@example.com\n".into()),
        path: Some("src/main.py".into()),
        ..Request::default()
    }
}

/// An extension in Rythme that may keep something.
fn keeper(program: &str) -> Package {
    let manifest = manifest("project.read")
        .replace("api = \"1.1\"", "api = \"1.2\"")
        .replace("[\"editor.read\"", "[\"storage\", \"editor.read\"");
    Package::new(&SANDBOX, &manifest, program.into(), None).unwrap()
}

#[test]
fn a_program_keeps_texts_from_one_command_to_the_next() {
    let program = r#"
fn count(kept) = match kept
  Some(n) -> unwrap(parse_int(n))
  None -> 0
end

fn run(cx)
  if cx.selection == "forget" then return {notify: "{cx.keep("count" ())} {cx.names()}"}
  n = count(cx.kept("count")) + 1
  there = cx.keep_here("last" cx.selection)
  done = cx.keep("count" "{n}")
  if cx.selection == "fail" then return Err("no") end
  {notify: "{n} {done} {there} {cx.kept_here("last")} {cx.names()} {cx.names_here()}"}
end
"#;
    let dir = folder("keeps").join("extensions");
    let mut library = Library::open(&dir);
    library.install(&keeper(program)).unwrap();
    let go = |selection, project: Option<&str>| {
        let runner = library.get("nora.test").unwrap().runner(&SANDBOX);
        let runner = runner.in_project(project.map(str::to_owned));
        let (reply, logs) = runner.run_logged(None, request("go", selection, "fr"));
        reply
            .map(|r| r.notify.unwrap_or_default())
            .map_err(|e| format!("{e} {logs:?}"))
    };
    let first = go("tea", Some("p1")).unwrap();
    assert_eq!(
        first,
        "1 Ok(()) Ok(()) Some(\"tea\") [\"count\"] [\"last\"]"
    );
    assert!(go("fail", Some("p1")).is_err());
    let then = go("cake", None).unwrap();
    let no_project = "Err(\"aucun projet n'est ouvert\") None [\"count\"] []";
    assert_eq!(then, format!("2 Ok(()) {no_project}"));
    assert_eq!(go("forget", None).unwrap(), "Ok(()) []");
    assert!(go("tea", Some("p1")).unwrap().starts_with("1 Ok"));
    std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn a_program_that_keeps_without_the_permission_is_told_where() {
    let why = run("fn run(cx) = {notify: \"{cx.kept(\"a\")}\"}", "");
    let why = why.said.unwrap_err().to_string();
    assert!(
        why.starts_with("main.ry:1:") && why.contains("permission storage"),
        "{why}"
    );
}

/// An extension in Rythme that shows a panel.
fn shower(program: &str) -> Package {
    let manifest = manifest("project.read")
        .replace("api = \"1.1\"", "api = \"1.4\"\npanel = \"go\"")
        .replace("[\"editor.read\"", "[\"panel\", \"editor.read\"");
    Package::new(&SANDBOX, &manifest, program.into(), None).unwrap()
}

#[test]
fn a_program_shows_a_panel_and_reads_what_is_typed_in_it() {
    let program = r#"
fn run(cx) = {
  notify: "{cx.field("what")} {cx.pressed}."
  panel: {
    title: "Words"
    items: push(
      map(words(cx.selection) fn(word) = {row: word runs: "go" with: word})
      {row: "a.py" opens: "a.py" line: 3}
    )
  }
}
"#;
    let package = shower(program);
    let ran = installed(&package, None, request("go", "tea cake", "en"));
    assert_eq!(ran.notifies(), Some(" ."), "{}", ran.logs);
    let panel = ran.said.unwrap().reply.panel.unwrap();
    assert_eq!((panel.title.as_str(), panel.items.len()), ("Words", 3));
    let Item::Row { opens, .. } = &panel.items[2] else {
        panic!("{panel:?}");
    };
    assert_eq!(opens, &Some(("a.py".to_owned(), 3)));
    let pressed = Request {
        pressed: Some(Pressed {
            with: "tea".into(),
            fields: [("what".to_owned(), "milk".to_owned())].into(),
        }),
        ..request("go", "", "en")
    };
    let ran = installed(&package, None, pressed);
    assert_eq!(ran.notifies(), Some("milk tea."));
}

#[test]
fn a_panel_a_program_cannot_show_is_told() {
    let why = |program: &str| run(program, "").said.unwrap_err().to_string();
    assert_eq!(
        why("fn run(cx) = {panel: {title: \"a\"}}"),
        "main.ry: l'extension n'a pas la permission panel"
    );
    let not_one = why("fn run(cx) = {panel: \"a\"}");
    assert!(not_one.contains("pas {panel: Text}"), "{not_one}");
    let nothing = run("fn run(cx) = {panel: None notify: \"a\"}", "");
    assert_eq!(nothing.notifies(), Some("a"));
}

/// Runs a program, on a selection, in French.
fn run(program: &str, selection: &str) -> Ran {
    let package = package(program).unwrap();
    installed(&package, None, request("go", selection, "fr"))
}

#[test]
fn the_extension_of_the_catalog_runs() {
    let from_catalog = catalog(&SANDBOX)
        .into_iter()
        .map(Result::unwrap)
        .find(|p| p.manifest.id == "vyron.lists")
        .unwrap();
    // The catalog is shown without running it: what it has is checked here.
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/lists");
    let mut lists = Package::from_folder(&SANDBOX, &here).unwrap();
    // The same, but that VYRON answers for the one it comes with.
    assert_eq!((&lists.signer, lists.vouched), (&Signer::Nobody, false));
    lists.signer = Signer::Vyron;
    lists.vouched = true;
    assert_eq!(lists, from_catalog);

    let go =
        |command, selection, locale| installed(&lists, None, request(command, selection, locale));
    let lines = "  Nora's\n\n  café\n";
    assert_eq!(
        go("double", lines, "en").replaces(),
        Some("  \"Nora's\", \"café\"\n")
    );
    assert_eq!(
        go("single", lines, "en").replaces(),
        Some("  'Nora''s', 'café'\n")
    );
    assert_eq!(go("bare", "12\n15", "en").replaces(), Some("12, 15"));
    assert_eq!(
        go("lines", "[\"a, b\", 'c', 3]", "en").replaces(),
        Some("a, b\nc\n3")
    );
    assert_eq!(
        go("double", "", "fr").notifies(),
        Some("Sélectionnez d'abord les lignes, ou la liste.")
    );
    // Ten thousand lines are within its budget.
    let many = "nora@example.com, a line of forty-nine characters\n".repeat(10_000);
    assert!(go("double", &many, "en").replaces().unwrap().len() > many.len());
}

#[test]
fn a_program_is_given_the_command_and_answers() {
    let all = run(
        "fn run(cx) = {replace: \"{cx.command} {cx.language} {cx.locale} {cx.path}\" notify: upper(cx.text)}",
        "",
    );
    assert_eq!(all.replaces(), Some("go python fr src/main.py"));
    assert_eq!(all.notifies(), Some("NORA@EXAMPLE.COM\n"));
    // Nothing to do, in the three ways there are to say it.
    for nothing in ["()", "None", "{}"] {
        let ran = run(&format!("fn run(cx) = {nothing}"), "x");
        assert_eq!((ran.replaces(), ran.notifies()), (None, None), "{nothing}");
    }
    // What it prints is its log.
    let ran = run(
        "fn run(cx)\n  print(\"one\" 2)\n  Ok(cx.selection)\nend",
        "a\"é\\\u{1}",
    );
    assert_eq!(ran.replaces(), Some("a\"é\\\u{1}"));
    assert_eq!(ran.logs, "one 2");
    // It says itself why it did nothing.
    let ran = run("fn run(cx) = Err(\"pas une date\")", "x");
    assert_eq!(ran.said, Err(RunError::Program("pas une date".into())));
}

/// In a record as alone: what may be missing or fail never lands as code in
/// the text of the person.
#[test]
fn a_field_of_the_answer_is_a_text_or_nothing() {
    let search = "fn run(cx) = {replace: find_first(cx.selection \"[0-9]+\") notify: \"done\"}";
    let ran = run(search, "a12");
    assert_eq!((ran.replaces(), ran.notifies()), (Some("12"), Some("done")));
    let ran = run(search, "none");
    assert_eq!((ran.replaces(), ran.notifies()), (None, Some("done")));
    let ran = run("fn run(cx) = {replace: Ok(None) notify: ()}", "x");
    assert_eq!((ran.replaces(), ran.notifies()), (None, None));
    // One that failed changes nothing, and says why.
    let ran = run(
        "fn run(cx) = {notify: \"done\" replace: cx.file(\"nope.txt\")}",
        "x",
    );
    assert_eq!(
        ran.said,
        Err(RunError::Program(
            "ce fichier n'est pas dans le projet".into()
        ))
    );
    assert_eq!(
        run("fn run(cx) = {replace: [1 2]}", "x").said,
        Err(RunError::Program(
            "main.ry: run(cx) donne un texte, {replace notify panel problems} ou (), pas {replace: List}"
                .into()
        ))
    );
}

#[test]
fn an_error_of_the_program_is_told_with_its_line() {
    // Before it is installed: what cannot be read, and a name that is not
    // there.
    let refused = |program: &str| match package(program) {
        Err(InstallError::Module(RunError::Program(why))) => why,
        other => panic!("{program}: {other:?}"),
    };
    let why = refused("fn run(cx)\n  x = upper(cx.selection\nend\n");
    assert!(why.starts_with("main.ry:3:1: "), "{why}");
    let why = refused("fn run(cx)\n  uper(cx.selection)\nend\n");
    assert!(why.starts_with("main.ry:2:3: "), "{why}");
    assert!(why.contains("`uper`"), "{why}");
    assert_eq!(
        refused("print(\"hello\")"),
        "main.ry: it has no function run(cx)"
    );

    // While it runs, in the language of the person; the log has the code
    // around, and what was called.
    let ran = run(
        "fn half(text) = int(text) // 0\n\nfn run(cx)\n  \"{half(cx.selection)}\"\nend\n",
        "12",
    );
    let Err(RunError::Program(why)) = &ran.said else {
        panic!("{:?}", ran.said);
    };
    assert!(why.starts_with("main.ry:1:27: "), "{why}");
    assert!(why.contains("zéro"), "{why}");
    assert!(
        ran.logs.contains("fn half(text) = int(text) // 0"),
        "{}",
        ran.logs
    );
    assert!(ran.logs.contains("main.ry:4:5"), "{}", ran.logs);

    // At install, in the language of the person too; and by the name the
    // file has.
    let french = SANDBOX.clone().speaking("fr");
    let other = manifest("").replace("main.ry", "hello.ry");
    let install = |program: &str| match Package::new(&french, &other, program.into(), None) {
        Err(InstallError::Module(RunError::Program(why))) => why,
        other => panic!("{program}: {other:?}"),
    };
    assert_eq!(
        install("print(\"hello\")"),
        "hello.ry: il n'a pas de fonction run(cx)"
    );
    let why = install("fn run(cx) = nowhere");
    assert!(why.starts_with("hello.ry:1:14: nom inconnu"), "{why}");

    // In Spanish too, that the language has apart from its code: what is
    // around the message, and the message.
    let spanish = SANDBOX.clone().speaking("es");
    let install = |program: &str| match Package::new(&spanish, &other, program.into(), None) {
        Err(InstallError::Module(RunError::Program(why))) => why,
        other => panic!("{program}: {other:?}"),
    };
    let why = install("fn run(cx) = nowhere");
    assert!(
        why.starts_with("hello.ry:1:14: nombre desconocido"),
        "{why}"
    );
    let half = "fn run(cx) = \"{int(cx.selection) // 0}\"\n";
    let ran = installed(&package(half).unwrap(), None, request("go", "12", "es"));
    let Err(RunError::Program(why)) = &ran.said else {
        panic!("{:?}", ran.said);
    };
    assert!(why.contains("división entre cero"), "{why}");

    // An answer VYRON can do nothing with is said, not left out.
    assert_eq!(
        run("fn run(cx) = 12", "x").said,
        Err(RunError::Program(
            "main.ry: run(cx) donne un texte, {replace notify panel problems} ou (), pas Int"
                .into()
        ))
    );
    let ran = run("fn run(cx) = {replaces: \"x\"}", "x");
    assert!(
        matches!(&ran.said, Err(RunError::Program(why)) if why.ends_with("pas {replaces}")),
        "{:?}",
        ran.said
    );
}

#[test]
fn a_program_that_never_ends_is_stopped() {
    let started = Instant::now();
    let ran = run("fn run(cx)\n  x = 0\n  while true do x += 1\nend\n", "x");
    assert_eq!(ran.said, Err(RunError::TooLong));
    assert!(started.elapsed() < Duration::from_secs(60));

    // One that never ends before its functions are there is not installed.
    let forever = "x = 0\nwhile true do x += 1\nfn run(cx) = ()\n";
    assert_eq!(
        package(forever),
        Err(InstallError::Module(RunError::TooLong))
    );

    let grows = "fn run(cx)\n  s = \"0123456789\"\n  while true do s = s + s\nend\n";
    let ran = run(grows, "x");
    assert!(
        matches!(
            ran.said,
            Err(RunError::TooMuchMemory | RunError::Program(_))
        ),
        "{:?}",
        ran.said
    );

    // One that calls itself too deep is told where; one written too deep
    // stops alone, without its line.
    let ran = run(
        "fn deep(n) = 1 + deep(n + 1)\nfn run(cx) = \"{deep(0)}\"\n",
        "x",
    );
    assert!(
        matches!(&ran.said, Err(RunError::Program(why)) if why.starts_with("main.ry:1:18: ")),
        "{:?}",
        ran.said
    );
    // How deep is in the guides: `rythme test` allows more.
    let deep = |calls: usize| {
        let program = format!(
            "fn deep(n) = if n == 0 then 0 else 1 + deep(n - 1)\n\
             fn run(cx) = \"{{deep({calls})}}\"\n"
        );
        run(&program, "x").said.is_ok()
    };
    assert!(deep(590) && !deep(600));
    for language in ["en", "fr", "es"] {
        assert!(
            guide(language, "write-an-extension.md").contains(" 600 "),
            "{language}"
        );
    }
    let nested = format!("fn run(cx) = {}1{}", "(".repeat(3_000), ")".repeat(3_000));
    assert!(matches!(
        package(&nested),
        Err(InstallError::Module(RunError::Crashed(_)))
    ));
}

#[test]
fn a_program_has_its_permissions_and_nothing_else() {
    let dir = folder("project");
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("names.txt"), "Nora Petit\n").unwrap();
    std::fs::write(dir.join("secret.txt"), "secret").unwrap();
    let read = |without: &str, path: &str| {
        let program = "fn run(cx) = {notify: cx.file(cx.selection)}";
        let package = Package::new(&SANDBOX, &manifest(without), program.into(), None).unwrap();
        installed(&package, Some(&project), request("go", path, "es"))
    };
    let refused = |why: &str| Err(RunError::Program(why.into()));
    assert_eq!(read("", "names.txt").notifies(), Some("Nora Petit\n"));
    assert_eq!(
        read("", "../secret.txt").said,
        refused("ese archivo no está en el proyecto")
    );
    assert_eq!(
        read("project.read", "names.txt").said,
        refused("la extensión no tiene el permiso project.read")
    );
    assert_eq!(
        read("notify", "names.txt").said,
        Err(RunError::Refused(Permission::Notify))
    );
    // Without the permission to read the editor, its text is empty.
    let unread = Package::new(
        &SANDBOX,
        &manifest("editor.read"),
        "fn run(cx) = \"[{cx.selection}{cx.text}{cx.path}]\"".into(),
        None,
    )
    .unwrap();
    let ran = installed(&unread, None, request("go", "Nora Petit", "en"));
    assert_eq!(ran.replaces(), Some("[]"));

    // No clock, no file by another way, no environment.
    assert_eq!(run("fn run(cx) = \"{time()}\"", "").replaces(), Some("0.0"));
    for outside in [
        format!("read_file({:?})", project.join("names.txt")),
        "env(\"PATH\")".to_owned(),
        "http_get(\"https://example.com\")".to_owned(),
    ] {
        let ran = run(&format!("fn run(cx) = text({outside})"), "");
        let got = match &ran.said {
            Ok(_) => ran.replaces().unwrap_or_default().to_owned(),
            Err(RunError::Program(why)) => format!("Err({why})"),
            Err(other) => panic!("{outside}: {other:?}"),
        };
        assert!(got.starts_with("Err(") || got == "None", "{outside}: {got}");
    }
    // What the language has elsewhere says what there is here instead.
    for (name, call) in [
        ("read_file", "read_file(\"a\")"),
        ("read", "read(\"https://example.com\")"),
        ("write_file", "write_file(\"a\" \"b\")"),
        ("append_file", "append_file(\"a\" \"b\")"),
        ("list_folder", "list_folder(\".\")"),
        ("create_folder", "create_folder(\"a\")"),
        ("delete_file", "delete_file(\"a\")"),
        ("file_info", "file_info(\"a\")"),
        ("input_lines", "input_lines()"),
        ("http_get", "http_get(\"https://example.com\")"),
        ("http_post", "http_post(\"https://example.com\" \"a\")"),
        ("serve", "serve(8080 fn(asked) = \"a\")"),
        ("read_key", "read_key()"),
        ("read_key_timeout", "read_key_timeout(5)"),
        ("play", "play({width: 9} 0 (fn(s e) = s) (fn(s) = []))"),
        ("app", "app({title: \"a\"} 0 (fn(s e) = s) (fn(s) = []))"),
        ("save_png", "save_png(render(9 9 []) \"a.png\")"),
    ] {
        let Err(RunError::Program(why)) = run(&format!("fn run(cx) = {call}"), "").said else {
            panic!("{name}");
        };
        assert!(why.starts_with(&format!("`{name}` ")), "{why}");
        assert!(
            why.contains("extension") && why.contains("cx.file"),
            "{why}"
        );
    }
    // Waiting has no end without a clock: it is refused, with its line.
    let Err(RunError::Program(why)) = run("fn run(cx)\n  sleep(0.001)\nend", "").said else {
        panic!("sleep");
    };
    assert!(why.starts_with("main.ry:2:3: `sleep` "), "{why}");
    // A program may still give one of these names to a function of its own.
    let own = run(
        "fn read(x) = upper(x)\nfn run(cx) = read(cx.selection)",
        "a",
    );
    assert_eq!(own.replaces(), Some("A"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn only_rythme_has_what_vyron_gives_it() {
    // A manifest of 1.0 may not name a program: an older VYRON would take it
    // for a broken module, and not ask to be updated.
    let first = manifest("").replace("api = \"1.1\"", "api = \"1.0\"");
    let refused = Manifest::parse(&first).unwrap_err();
    assert_eq!(refused, ManifestError::NoRythme(Api { major: 1, minor: 0 }));
    assert!(refused.to_string().contains("api = \"1.1\""), "{refused}");

    // The time a module asks for the way Rythme does is still refused, and
    // an `error` it answers is a field like any it does not know.
    let module = |import: &str, answer: &str| {
        wat::parse_str(format!(
            r#"(module {import} (memory (export "memory") 1)
              (data (i32.const 16) "{}")
              (func (export "vyron_alloc") (param i32) (result i32) (i32.const 1024))
              (func (export "vyron_run") (param i32 i32) (result i64)
                (i64.or (i64.shl (i64.const 16) (i64.const 32)) (i64.const {}))))"#,
            answer.replace('"', "\\\""),
            answer.len()
        ))
        .unwrap()
    };
    let clock = r#"(import "env" "rythme_now" (func (result f64)))"#;
    assert_eq!(
        SANDBOX.compile(&module(clock, "{}")).unwrap_err(),
        RunError::Invalid("unknown import env::rythme_now".into())
    );
    let own = manifest("")
        .replace("api = \"1.1\"\n", "")
        .replace("main = \"main.ry\"\n", "");
    for error in [r#""no""#, "5", r#"{"code":0}"#, "null"] {
        let answer = format!(r#"{{"error":{error},"notify":"yes"}}"#);
        let own = Package::new(&SANDBOX, &own, module("", &answer), None).unwrap();
        let ran = installed(&own, None, request("go", "", "en"));
        assert_eq!(ran.notifies(), Some("yes"), "{answer}");
    }
}

/// A guide, in a language.
fn guide(language: &str, page: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/guides")
        .join(language)
        .join(page);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The extension of a guide, from its blocks: the manifest that has this, and
/// the program.
fn example(language: &str, page: &str, manifest: &str) -> Package {
    let guide = guide(language, page);
    let block = |kind: &str, has: &str| {
        let start = format!("```{kind}\n");
        let blocks = guide.split(&start).skip(1);
        let mut blocks = blocks.map(|b| b.split("```").next().unwrap());
        let block = blocks.find(|b| b.contains(has));
        block.unwrap_or_else(|| panic!("{language}: no {kind} with {has}"))
    };
    let dir = folder(&format!("{page}-{language}"));
    std::fs::write(dir.join("extension.toml"), block("toml", manifest)).unwrap();
    std::fs::write(dir.join("main.ry"), block("rythme", "fn run(cx)")).unwrap();
    let example = Package::from_folder(&SANDBOX, &dir).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    example
}

/// The example of the guides is copied by people: it installs and runs as it
/// is written there, in each language.
#[test]
fn the_example_of_the_guide_runs() {
    for language in ["en", "fr", "es"] {
        let example = example(language, "write-an-extension.md", "main.ry");
        let go = |command| installed(&example, None, request(command, "nora petit", language));
        assert_eq!(go("capitals").replaces(), Some("Nora Petit"));
        assert!(go("count").notifies().unwrap().starts_with("2 "));
    }
}

/// The list of the guide: written in the panel, kept, and taken off.
#[test]
fn the_panel_of_the_guide_works() {
    for language in ["en", "fr", "es"] {
        let package = example(language, "extension-panels.md", "panel = ");
        let dir = folder(&format!("todo-{language}")).join("extensions");
        let mut library = Library::open(&dir);
        library.install(&package).unwrap();
        let go = |command: &str, what: &str, with: &str| {
            let runner = library.get("nora.todo").unwrap().runner(&SANDBOX);
            let runner = runner.in_project(Some("p1".into()));
            let pressed = Pressed {
                with: with.into(),
                fields: [("what".to_owned(), what.to_owned())].into(),
            };
            let request = Request {
                pressed: Some(pressed),
                ..request(command, "", language)
            };
            let (reply, logs) = runner.run_logged(None, request);
            let panel = reply.unwrap_or_else(|e| panic!("{e} {logs:?}")).panel;
            let panel = panel.unwrap();
            let rows = panel.items.iter().filter_map(|item| match item {
                Item::Row { label, .. } => Some(label.clone()),
                _ => None,
            });
            (panel.title.clone(), rows.collect::<Vec<_>>().join(" "))
        };
        let shows = |title: &str, rows: &str| (title.to_owned(), rows.to_owned());
        assert_eq!(go("show", "", ""), shows("0 to do", ""));
        assert_eq!(go("add", "", ""), shows("0 to do", ""));
        assert_eq!(go("add", "milk", ""), shows("1 to do", "milk"));
        assert_eq!(go("add", " tea ", ""), shows("2 to do", "milk tea"));
        assert_eq!(go("done", "", "milk"), shows("1 to do", "tea"));
        assert_eq!(go("show", "cake", ""), shows("1 to do", "tea"));
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }
}

/// The check of the guide « An extension as a step of a workflow », as it is
/// written there: it finds the line of the TODO that names nobody.
#[test]
fn the_check_of_the_guide_finds_the_line() {
    for language in ["en", "fr", "es"] {
        let package = example(language, "extension-checks.md", "main.ry");
        assert_eq!(package.manifest.id, "nora.todos");
        let dir = folder(&format!("check-{language}")).join("extensions");
        let mut library = Library::open(&dir);
        library.install(&package).unwrap();
        let runner = library.get("nora.todos").unwrap().runner(&SANDBOX);
        assert!(runner.print().is_some());
        let found = |text: &str| {
            let request = Request {
                text: Some(text.into()),
                ..request("check", text, language)
            };
            let (reply, logs) = runner.run_logged(None, request);
            let reply = reply.unwrap_or_else(|e| panic!("{e} {logs:?}"));
            (reply.problems.iter()).map(|p| p.line).collect::<Vec<_>>()
        };
        let text = "a = 1\n# TODO later\n# TODO(Nora) soon\n# one more TODO\n";
        assert_eq!(found(text), [2, 4], "{language}");
        assert_eq!(found("a = 1\n"), [0; 0], "{language}");
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }
}

/// The extension of the guide « An extension that talks to a service », as it
/// is written there, with a network made up here.
#[test]
fn the_extension_of_the_guide_asks_its_service() {
    struct Tickets;
    impl Reach for Tickets {
        fn call(&self, ready: &Ready, _: Duration) -> Result<Answer, Trouble> {
            let key = ("Authorization".to_owned(), "Bearer shop-key".to_owned());
            assert_eq!(ready.key, Some(key));
            let known = ready.address == "https://tickets.example.com/api/tickets/12";
            Ok(Answer {
                status: if known { "200" } else { "404" }.into(),
                kind: "application/json".into(),
                body: r#"{"title": "The till is slow"}"#.into(),
            })
        }
    }
    for language in ["en", "fr", "es"] {
        let package = example(language, "extension-services.md", "main.ry");
        let dir = folder(&format!("service-{language}")).join("extensions");
        let mut library = Library::open(&dir);
        library.install(&package).unwrap();
        let runner = library.get("nora.tickets").unwrap().runner(&SANDBOX);
        let runner = runner.talking(Talk {
            reach: Arc::new(Tickets),
            key: Some("shop-key".into()),
        });
        let says = |number: &str| {
            runner
                .run_logged(None, request("title", number, language))
                .0
        };
        let told = says(" 12\n").unwrap().notify;
        assert_eq!(told.as_deref(), Some("12: The till is slow"), "{language}");
        let why = says("13").unwrap_err().to_string();
        assert!(why.contains("No ticket 13"), "{language}: {why}");
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }
}
