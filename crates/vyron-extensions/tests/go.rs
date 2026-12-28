//! The extensions written in Go: the empty system they are given, tried with a
//! small module on every machine, then with those Go itself builds.

use std::path::{Path, PathBuf};
use std::process::Command;
use vyron_extensions::{Library, Manifest, Package, Pressed, Request, RunError, Sandbox};

/// A folder of its own, gone at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("vyron-go-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn manifest(api: &str, permissions: &str) -> Manifest {
    let text = format!(
        "id = \"nora.go\"\nname = \"Go\"\nversion = \"1.0.0\"\nauthor = \"Nora Petit\"\n\
         api = \"{api}\"\npermissions = [{permissions}]\n\
         [[commands]]\nid = \"a\"\ntitle = \"A\"\n"
    );
    Manifest::parse(&text).unwrap()
}

/// A module as Go makes them, whose command is `body`: it starts in
/// `_initialize`, which keeps the time it is at 8.
fn module(api: u32, body: &str) -> Vec<u8> {
    let text = format!(
        r#"(module
  (import "wasi_snapshot_preview1" "clock_time_get" (func $time (param i32 i64 i32) (result i32)))
  (import "wasi_snapshot_preview1" "random_get" (func $random (param i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "poll_oneoff" (func $poll (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "path_open" (func $open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "args_sizes_get" (func $args (param i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "proc_exit" (func $exit (param i32)))
  (memory (export "memory") 1)
  (data (i32.const 100) "one\ntwo")
  (data (i32.const 200) "panic: no milk\n\ngoroutine 1\n")
  (func $check (param i32) (if (local.get 0) (then unreachable)))
  (func (export "_initialize") (call $check (call $time (i32.const 0) (i64.const 1) (i32.const 8))))
  (func (export "vyron_api") (result i32)
    ;; Not started, it says nothing.
    (if (i64.eqz (i64.load (i32.const 8))) (then unreachable))
    (i32.const {api}))
  (func (export "vyron_alloc") (param i32) (result i32) (i32.const 4096))
  (func (export "vyron_run") (param i32 i32) (result i64) {body} (i64.const 0)))"#
    );
    wat::parse_str(text).unwrap()
}

const GO: u32 = 0x0001_0008;

/// Runs a command of a module, and what it logged.
fn run(body: &str) -> (Result<(), RunError>, Vec<String>) {
    let sandbox = Sandbox::new();
    let manifest = manifest("1.8", "");
    let module = sandbox
        .compile_for(&module(GO, body), &manifest)
        .expect("a module of Go");
    let (reply, logs) = sandbox.run_logged(&module, &manifest, None, Request::default());
    (reply.map(|_| ()), logs)
}

#[test]
fn the_time_goes_by_only_for_who_sleeps() {
    // Asked twice, it is the same moment.
    let same = "(call $check (call $time (i32.const 0) (i64.const 1) (i32.const 16)))
      (call $check (i64.ne (i64.load (i32.const 8)) (i64.load (i32.const 16))))
      (call $check (i64.eqz (i64.load (i32.const 8))))";
    assert_eq!(run(same).0, Ok(()));
    // An hour of sleep is over at once, and an hour later: who asked is told.
    let sleeps = "(i64.store (i32.const 300) (i64.const 77))
      (i64.store (i32.const 324) (i64.const 3600000000000))
      (call $check (call $poll (i32.const 300) (i32.const 400) (i32.const 1) (i32.const 500)))
      (call $check (i32.ne (i32.load (i32.const 500)) (i32.const 1)))
      (call $check (i64.ne (i64.load (i32.const 400)) (i64.const 77)))
      (call $check (call $time (i32.const 0) (i64.const 1) (i32.const 16)))
      (call $check (i64.ne (i64.load (i32.const 16))
        (i64.add (i64.load (i32.const 8)) (i64.const 3600000000000))))";
    let started = std::time::Instant::now();
    assert_eq!(run(sleeps).0, Ok(()));
    assert!(started.elapsed().as_secs() < 60);
}

#[test]
fn there_is_no_file_and_no_argument() {
    let opens = "(call $check (i32.ne (i32.const 8) (call $open (i32.const 3) (i32.const 0)
        (i32.const 100) (i32.const 3) (i32.const 0) (i64.const -1) (i64.const -1)
        (i32.const 0) (i32.const 16))))
      (i32.store (i32.const 600) (i32.const 5))
      (call $check (call $args (i32.const 600) (i32.const 604)))
      (call $check (i32.load (i32.const 600)))";
    assert_eq!(run(opens).0, Ok(()));
    // Nor is there one to write in: 3 is not an output.
    let writes = "(call $check (i32.ne (i32.const 8)
        (call $write (i32.const 3) (i32.const 0) (i32.const 0) (i32.const 0))))";
    assert_eq!(run(writes).0, Ok(()));
}

#[test]
fn what_it_writes_is_logged_and_chance_is_real() {
    let write = |at: u32, len: u32| {
        format!(
            "(i32.store (i32.const 700) (i32.const {at}))
             (i32.store (i32.const 704) (i32.const {len}))
             (call $check (call $write (i32.const 2) (i32.const 700) (i32.const 1) (i32.const 708)))
             (call $check (i32.ne (i32.load (i32.const 708)) (i32.const {len})))"
        )
    };
    // The end of a line comes with the next text, or with the end.
    let (done, logs) = run(&(write(100, 6) + &write(106, 1) + &write(103, 4)));
    assert_eq!(
        (done, logs),
        (Ok(()), vec!["one".into(), "two".into(), "two".into()])
    );
    // What it says when it stops is why it stopped.
    let (done, logs) = run(&(write(200, 27) + "(call $exit (i32.const 2))"));
    assert_eq!(done, Err(RunError::Crashed("panic: no milk".into())));
    assert_eq!(logs, ["panic: no milk", "goroutine 1"]);
    let (done, _) = run("(call $exit (i32.const 3))");
    let why = "it ended by itself, with the code 3";
    assert_eq!(done, Err(RunError::Crashed(why.into())));
    // Or where nothing leads; but who only wrote about one did not stop there.
    let (done, _) = run(&(write(200, 27) + "(unreachable)"));
    assert_eq!(done, Err(RunError::Crashed("panic: no milk".into())));
    let (done, _) = run(&(write(200, 27) + "(loop $l (br $l))"));
    assert_eq!(done, Err(RunError::TooLong));
    // 300 bytes, more than are drawn at once: the last ones too.
    let draws = "(call $check (call $random (i32.const 1000) (i32.const 300)))
      (call $check (i64.eqz (i64.load (i32.const 1000))))
      (call $check (i64.eqz (i64.load (i32.const 1292))))
      (call $check (i64.eq (i64.load (i32.const 1000)) (i64.load (i32.const 1292))))";
    assert_eq!(run(draws).0, Ok(()));
    // Outside its memory, nothing is written.
    let outside =
        "(call $check (i32.ne (i32.const 21) (call $random (i32.const 65530) (i32.const 99))))";
    assert_eq!(run(outside).0, Ok(()));
}

#[test]
fn a_module_of_go_says_its_version_and_can_start() {
    let sandbox = Sandbox::new();
    let refused = |bytes: &[u8], api: &str| match sandbox.compile_for(bytes, &manifest(api, "")) {
        Err(RunError::Invalid(why)) => why,
        other => panic!("{other:?}"),
    };
    let old = refused(&module(0x0001_0007, ""), "1.7");
    assert!(old.contains("extension API 1.8"), "{old}");
    let text = |more: &str| {
        let text = format!(
            r#"(module {more} (memory (export "memory") 1)
              (func (export "vyron_alloc") (param i32) (result i32) (i32.const 0))
              (func (export "vyron_run") (param i32 i32) (result i64) (i64.const 0)))"#
        );
        wat::parse_str(text).unwrap()
    };
    let import = r#"(import "wasi_snapshot_preview1" "sched_yield" (func (result i32)))"#;
    let program = refused(&text(import), "1.0");
    assert!(program.contains("-buildmode=c-shared"), "{program}");
    // Nothing else of a system, and nothing of another one.
    for name in ["fd_everything", "path_openat"] {
        let import = format!(r#"(import "wasi_snapshot_preview1" "{name}" (func))"#);
        let why = refused(&text(&import), "1.0");
        assert!(why.contains(&format!("unknown import wasi_snapshot_preview1::{name}")));
    }
}

/// Go builds an extension with the SDK of these sources.
fn built(folder: &Path, api: &str, permissions: &str, code: &str) -> Vec<u8> {
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sdk/go/vyron");
    let sdk = sdk.canonicalize().unwrap();
    let name = "github.com/maxlestage/VYRON/sdk/go/vyron";
    let module = format!(
        "module nora.example/go\n\ngo 1.27\n\nrequire {name} v0.0.0\n\nreplace {name} => {}\n",
        sdk.display()
    );
    std::fs::write(folder.join("go.mod"), module).unwrap();
    std::fs::write(folder.join("main.go"), code).unwrap();
    let panel = if permissions.contains("panel") {
        "panel = \"panel\"\n"
    } else {
        ""
    };
    let ids = [
        "upper", "count", "panel", "check", "read", "system", "panics", "loops", "grows",
    ];
    let commands: String = ids
        .iter()
        .map(|id| format!("[[commands]]\nid = \"{id}\"\ntitle = \"{id}\"\n"))
        .collect();
    let manifest = format!(
        "id = \"nora.go\"\nname = \"Go\"\nversion = \"1.0.0\"\nauthor = \"Nora Petit\"\n\
         api = \"{api}\"\npermissions = [{permissions}]\n{panel}{commands}"
    );
    std::fs::write(folder.join("extension.toml"), manifest).unwrap();
    let out = Command::new("go")
        .args([
            "build",
            "-buildmode=c-shared",
            "-ldflags=-s -w",
            "-o",
            "extension.wasm",
            ".",
        ])
        .env("GOOS", "wasip1")
        .env("GOARCH", "wasm")
        .env("GOFLAGS", "-mod=mod")
        .current_dir(folder)
        .output()
        .expect("go");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    std::fs::read(folder.join("extension.wasm")).unwrap()
}

/// The same tries as those of the extensions in Rust, with a program that also
/// asks for all it is not to have.
#[test]
#[ignore = "needs Go"]
fn an_extension_in_go_does_what_one_in_rust_does_and_no_more() {
    let folder = Folder::new("real");
    let all =
        "\"editor.read\", \"editor.write\", \"notify\", \"project.read\", \"storage\", \"panel\"";
    built(&folder.0, "1.8", all, include_str!("go/main.go"));
    let sandbox = Sandbox::new();
    let package = Package::from_folder(&sandbox, &folder.0).expect("an extension");
    let mut library = Library::open(&folder.0.join("extensions"));
    library.install(&package).expect("installed");
    let project = folder.0.join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("a.txt"), "thé\n").unwrap();
    let runner = library.get("nora.go").unwrap().runner(&sandbox);
    let runner = runner.in_project(Some("p".into()));
    // Two runs of it may answer two things: it draws by chance.
    assert_eq!(runner.print(), None);
    let asked = |command: &str, selection: &str| Request {
        command: command.into(),
        locale: "fr".into(),
        selection: Some(selection.into()),
        text: Some("tout".into()),
        path: Some("a.txt".into()),
        ..Request::default()
    };
    let run = |request: Request| runner.run_logged(Some(&project), request);

    let started = std::time::Instant::now();
    let (reply, _) = run(asked("upper", "thé \"vert\"\n"));
    println!("the first command: {:?}", started.elapsed());
    let reply = reply.unwrap();
    assert_eq!(reply.replace_selection.as_deref(), Some("THÉ \"VERT\"\n"));
    assert_eq!(reply.notify.as_deref(), Some("fr a.txt"));
    let started = std::time::Instant::now();
    assert!(run(asked("upper", "a")).0.is_ok());
    println!("the next one: {:?}", started.elapsed());

    // What it keeps is there the next time.
    for count in ["1", "2"] {
        let (reply, _) = run(asked("count", ""));
        assert_eq!(reply.unwrap().notify.as_deref(), Some(count));
    }

    let mut request = asked("panel", "");
    request.pressed = Some(Pressed {
        with: "add".into(),
        fields: [("what".to_owned(), "tea".to_owned())].into(),
    });
    let panel = run(request).0.unwrap().panel.expect("a panel");
    assert_eq!((panel.title.as_str(), panel.items.len()), ("add tea", 8));

    let (reply, logs) = run(asked("check", ""));
    let problems = reply.unwrap().problems;
    assert_eq!(
        (problems[0].line, problems[0].what.as_str()),
        (3, "no milk")
    );
    assert_eq!(logs, ["looked"]);

    let (reply, _) = run(asked("read", ""));
    let said = reply.unwrap().notify.unwrap();
    assert_eq!(said, "thé\n|no such file in the project");

    // No file, network, variable, argument nor time; but real chance.
    let (reply, logs) = run(asked("system", ""));
    assert_eq!(
        reply.unwrap().notify.as_deref(),
        Some("nothing"),
        "{logs:?}"
    );

    let (reply, logs) = run(asked("panics", ""));
    assert_eq!(reply, Err(RunError::Crashed("panic: no milk".into())));
    assert!(
        logs.iter().any(|line| line.contains("goroutine")),
        "{logs:?}"
    );
    assert_eq!(run(asked("loops", "")).0, Err(RunError::TooLong));
    let grown = run(asked("grows", "")).0;
    assert!(
        matches!(grown, Err(RunError::TooMuchMemory | RunError::Crashed(_))),
        "{grown:?}"
    );
    // A command that failed leaves the next one as it was.
    assert!(run(asked("upper", "a")).0.is_ok());
}

/// Without a permission, it is told so, as any other.
#[test]
#[ignore = "needs Go"]
fn an_extension_in_go_has_only_what_it_asked() {
    let folder = Folder::new("refused");
    let bytes = built(&folder.0, "1.8", "\"notify\"", include_str!("go/main.go"));
    let sandbox = Sandbox::new();
    let text = std::fs::read_to_string(folder.0.join("extension.toml")).unwrap();
    let manifest = Manifest::parse(&text).unwrap();
    let module = sandbox.compile_for(&bytes, &manifest).unwrap();
    let run = |command: &str| {
        let request = Request {
            command: command.into(),
            selection: Some("secret".into()),
            ..Request::default()
        };
        sandbox.run(&module, &manifest, Some(&folder.0), request)
    };
    let refused = "the extension has not the permission";
    let said = |command: &str| run(command).unwrap().reply.notify.unwrap();
    assert_eq!(said("read"), format!("{refused}|{refused}"));
    assert_eq!(said("count"), refused);
    // What it was not given is not there.
    let upper = run("upper");
    assert!(matches!(upper, Err(RunError::Refused(_))), "{upper:?}");
}

/// The SDK of Go, and its guides, say what VYRON offers.
#[test]
fn the_sdk_of_go_is_of_the_version_vyron_offers() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |path: &str| std::fs::read_to_string(root.join(path)).unwrap();
    let sdk = read("sdk/go/vyron/vyron.go");
    let minor = format!("APIMinor = {}\n", GO & 0xFFFF);
    assert!(sdk.contains(&minor) && sdk.contains("APIMajor = 1\n"));
    for language in ["fr", "en", "es"] {
        let guide = read(&format!("docs/guides/{language}/extension-in-go.md"));
        assert!(guide.contains("api = \"1.8\""), "{language}");
        for name in [
            "Extension",
            "Replace",
            "Notify",
            "AndNotify",
            "ReadFile",
            "Keep",
            "Kept",
            "Forget",
            "Names",
            "Show",
            "Held",
            "Pressed",
            "Problem",
            "ProblemIn",
            "Get",
            "Post",
            "Call",
            "Log",
        ] {
            let told = ["`", ".", "`Everywhere."].iter().any(|before| {
                ["`", "("]
                    .iter()
                    .any(|after| guide.contains(&format!("{before}{name}{after}")))
            });
            assert!(told, "{language}: {name}");
        }
    }
    // All it imports is offered to a module that asked for every permission.
    let host = read("sdk/go/vyron/host_wasm.go");
    let imports = host
        .lines()
        .filter_map(|l| l.strip_prefix("//go:wasmimport vyron "));
    let imports: String = imports
        .map(|name| format!("(import \"vyron\" \"{name}\" (func))"))
        .collect();
    assert_eq!(imports.matches("import").count(), 11);
    let compiled = |imports: &str| {
        let text = format!(
            r#"(module {imports} (memory (export "memory") 1)
              (func (export "vyron_api") (result i32) (i32.const {GO}))
              (func (export "vyron_alloc") (param i32) (result i32) (i32.const 0))
              (func (export "vyron_run") (param i32 i32) (result i64) (i64.const 0)))"#
        );
        let module = wat::parse_str(text).unwrap();
        Sandbox::new().compile_for(&module, &manifest("1.8", ""))
    };
    // Their names are known: only their types, not said here, are not theirs.
    let Err(RunError::Crashed(why)) = compiled(&imports) else {
        panic!("their types are wrong here");
    };
    assert!(
        why.starts_with("incompatible import type for `vyron::"),
        "{why}"
    );
    let Err(RunError::Invalid(why)) = compiled(&imports.replace("read_file", "write_file")) else {
        panic!("nothing offers it");
    };
    assert_eq!(why, "unknown import vyron::write_file");
}
