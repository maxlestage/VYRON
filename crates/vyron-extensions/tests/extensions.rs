//! Extensions installed, run and confined, with real modules.

use std::path::{Path, PathBuf};
use vyron_extensions::sandbox::{MOST_PROBLEM, MOST_PROBLEMS};
use vyron_extensions::{
    Change, InstallError, Kind, Library, Manifest, Package, Permission, Pressed, Reply, Request,
    RunError, Sandbox, catalog,
};

/// A folder of its own for a test, empty.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-ext-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn package(id: &str) -> Package {
    catalog(&Sandbox::new())
        .into_iter()
        .map(Result::unwrap)
        .find(|p| p.manifest.id == id)
        .unwrap()
}

fn request(command: &str, selection: &str) -> Request {
    Request {
        command: command.into(),
        language: "rust".into(),
        locale: "fr".into(),
        selection: Some(selection.into()),
        text: Some(format!("let {selection} = 1;\n")),
        path: Some("src/main.rs".into()),
        ..Request::default()
    }
}

/// A module in text, with a manifest that asks for some permissions.
fn module(wat: &str, permissions: &[&str]) -> (Sandbox, wasmtime_module::Compiled, Manifest) {
    let sandbox = Sandbox::new();
    let compiled = sandbox.compile(&wat::parse_str(wat).unwrap());
    let manifest = Manifest::parse(&format!(
        "id = \"test.module\"\nname = \"Test\"\nversion = \"1.0.0\"\npermissions = {permissions:?}\n\n[[commands]]\nid = \"go\"\ntitle = \"Go\"\n"
    ))
    .unwrap();
    (sandbox, compiled, manifest)
}

mod wasmtime_module {
    pub type Compiled = Result<wasmtime::Module, vyron_extensions::RunError>;
}

/// The bump allocator every test module has.
const ALLOC: &str = r#"
  (memory (export "memory") 2)
  (global $next (mut i32) (i32.const 1024))
  (func (export "vyron_alloc") (param $len i32) (result i32)
    (local $at i32)
    (local.set $at (global.get $next))
    (global.set $next (i32.add (global.get $next) (local.get $len)))
    (local.get $at))
"#;

#[test]
fn the_catalog_installs_and_runs() {
    let sandbox = Sandbox::new();
    let packages: Vec<Package> = catalog(&sandbox).into_iter().map(Result::unwrap).collect();
    let ids: Vec<&str> = packages.iter().map(|p| p.manifest.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "vyron.case",
            "vyron.encode",
            "vyron.lists",
            "vyron.text-stats"
        ]
    );

    let dir = folder("catalog");
    let mut library = Library::open(&dir);
    assert!(library.list.is_empty());
    for p in &packages {
        assert_eq!(library.install(p).unwrap(), Change::Installed);
    }
    // What was installed is found again, in the order of the names.
    let library = Library::open(&dir);
    let names: Vec<&str> = library
        .list
        .iter()
        .map(|e| e.manifest.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["Case", "Encode and decode", "Lists", "Text statistics"]
    );
    assert!(library.broken.is_empty());

    let case = library.get("vyron.case").unwrap().runner(&library.sandbox);
    let out = case
        .run(None, request("snake", "parseHttpRequest"))
        .unwrap();
    assert_eq!(
        out.reply.replace_selection.as_deref(),
        Some("parse_http_request")
    );
    assert_eq!(out.reply.notify, None);

    let encode = library
        .get("vyron.encode")
        .unwrap()
        .runner(&library.sandbox);
    let out = encode.run(None, request("base64-encode", "été")).unwrap();
    assert_eq!(out.reply.replace_selection.as_deref(), Some("w6l0w6k="));
    let out = encode
        .run(None, request("base64-decode", "*nope*"))
        .unwrap();
    assert_eq!(
        out.reply.notify.as_deref(),
        Some("La sélection n'est pas du Base64 valide.")
    );

    let stats = library
        .get("vyron.text-stats")
        .unwrap()
        .runner(&library.sandbox);
    let mut asked = request("count", "");
    asked.locale = "en".into();
    let out = stats.run(None, asked).unwrap();
    assert_eq!(
        out.reply.notify.as_deref(),
        Some("3 words · 1 lines · 10 characters (6 not blank) · 1 min to read")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn installing_again_updates_and_keeps_it_off() {
    let dir = folder("update");
    let mut library = Library::open(&dir);
    let first = package("vyron.case");
    library.install(&first).unwrap();
    library.set_enabled("vyron.case", false).unwrap();
    assert_eq!(library.install(&first).unwrap(), Change::Reinstalled);

    let mut newer = first.clone();
    newer.manifest_text = newer
        .manifest_text
        .replace("version = \"1.0.0\"", "version = \"1.1.0\"");
    newer.manifest = Manifest::parse(&newer.manifest_text).unwrap();
    assert_eq!(
        library.install(&newer).unwrap(),
        Change::Updated(semver_of("1.0.0"))
    );
    let again = Library::open(&dir);
    let case = again.get("vyron.case").unwrap();
    assert_eq!(case.manifest.version, semver_of("1.1.0"));
    assert!(!case.enabled, "what was turned off stays off");

    let mut again = again;
    again.set_enabled("vyron.case", true).unwrap();
    assert!(Library::open(&dir).get("vyron.case").unwrap().enabled);
    again.uninstall("vyron.case").unwrap();
    assert!(Library::open(&dir).list.is_empty());
    assert!(!dir.join("vyron.case").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

/// Every file under a folder, but what the state and its lock hold.
fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            found.extend(files(&path));
        } else if !name.starts_with("state.") {
            let bytes = std::fs::read(&path).unwrap();
            found.push((path, bytes));
        }
    }
    found.sort();
    found
}

/// The disk refuses the last step, once the new version is in its place: the
/// one before is there again, and runs.
#[test]
fn an_update_that_fails_leaves_the_one_before() {
    let dir = folder("update-fails");
    let mut library = Library::open(&dir);
    let first = package("vyron.case");
    library.install(&first).unwrap();
    let there = files(&dir);

    let mut newer = first.clone();
    newer.manifest_text = (newer.manifest_text).replace("\"1.0.0\"", "\"1.1.0\"");
    newer.manifest = Manifest::parse(&newer.manifest_text).unwrap();
    // What says which extensions are known cannot be written.
    let state = dir.join("state.toml");
    let known = std::fs::read(&state).unwrap();
    std::fs::remove_file(&state).unwrap();
    std::fs::create_dir(&state).unwrap();
    let refused = library.install(&newer);
    assert!(matches!(refused, Err(InstallError::Disk(_))), "{refused:?}");
    // So can another, that was not there: nothing of it stays.
    let refused = library.install(&package("vyron.encode"));
    assert!(matches!(refused, Err(InstallError::Disk(_))), "{refused:?}");
    std::fs::remove_dir(&state).unwrap();
    std::fs::write(&state, &known).unwrap();

    assert_eq!(files(&dir), there, "nothing changed, nothing is left");
    let case = library.get("vyron.case").unwrap();
    assert_eq!(case.manifest.version, semver_of("1.0.0"));
    assert!(library.get("vyron.encode").is_none());
    let library = Library::open(&dir);
    let case = library.get("vyron.case").unwrap();
    assert!(case.enabled && !case.modified);
    let done = case.runner(&library.sandbox);
    done.run(None, request("upper", "total")).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

/// The computer stops at each moment of an update: what is found again is one
/// of the two versions, whole, and nothing beside.
#[test]
fn an_update_cut_anywhere_leaves_a_whole_version() {
    let dir = folder("update-cut");
    let mut library = Library::open(&dir);
    let first = package("vyron.case");
    library.install(&first).unwrap();
    let (place, state) = (dir.join("vyron.case"), dir.join("state.toml"));
    let before = dir.join("vyron.case+before");
    let new = dir.join("vyron.case+new");
    let old = std::fs::read(&state).unwrap();
    let mut newer = first.clone();
    newer.manifest_text = (newer.manifest_text).replace("\"1.0.0\"", "\"1.1.0\"");
    newer.manifest = Manifest::parse(&newer.manifest_text).unwrap();
    let put = |at: &Path, package: &Package| {
        std::fs::create_dir_all(at).unwrap();
        std::fs::write(at.join("extension.toml"), &package.manifest_text).unwrap();
        std::fs::write(at.join("extension.wasm"), &package.wasm).unwrap();
    };
    let clear = || {
        for folder in [&place, &before, &new] {
            let _ = std::fs::remove_dir_all(folder);
        }
    };
    let found = |what: &str, version: &str| {
        let library = Library::open(&dir);
        assert!(library.broken.is_empty(), "{what}: {:?}", library.broken);
        assert_eq!(library.list.len(), 1, "{what}");
        let case = &library.list[0];
        assert_eq!(case.manifest.version, semver_of(version), "{what}");
        assert!(case.enabled && !case.modified, "{what}");
        assert!(place.exists() && !before.exists(), "{what}");
    };

    clear();
    put(&place, &first);
    std::fs::create_dir(&new).unwrap();
    std::fs::write(new.join("extension.toml"), "id = ").unwrap();
    found("the new one half written", "1.0.0");

    clear();
    put(&before, &first);
    put(&new, &newer);
    found("the place empty", "1.0.0");

    clear();
    put(&before, &first);
    put(&place, &newer);
    found("the new one in place, not known yet", "1.0.0");

    library.install(&newer).unwrap();
    assert_ne!(std::fs::read(&state).unwrap(), old);
    clear();
    put(&before, &first);
    put(&place, &newer);
    found("known, the one before not removed yet", "1.1.0");

    clear();
    put(&place, &newer);
    std::fs::create_dir(&before).unwrap();
    std::fs::write(before.join("extension.toml"), &first.manifest_text).unwrap();
    found("the one before half removed", "1.1.0");
    std::fs::remove_dir_all(dir).unwrap();
}

fn semver_of(v: &str) -> semver::Version {
    semver::Version::parse(v).unwrap()
}

#[test]
fn a_folder_is_installed_as_it_is_and_checked() {
    let sandbox = Sandbox::new();
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/encode");
    let p = Package::from_folder(&sandbox, &here).unwrap();
    assert_eq!(p.manifest.id, "vyron.encode");

    let dir = folder("from");
    assert_eq!(
        Package::from_folder(&sandbox, &dir),
        Err(InstallError::NoManifest)
    );
    std::fs::write(dir.join("extension.toml"), &p.manifest_text).unwrap();
    assert_eq!(
        Package::from_folder(&sandbox, &dir),
        Err(InstallError::NoModule("extension.wasm".into()))
    );
    std::fs::write(dir.join("extension.wasm"), b"not a module").unwrap();
    assert!(matches!(
        Package::from_folder(&sandbox, &dir),
        Err(InstallError::Module(RunError::Invalid(_)))
    ));
    // A module that asks for the system is refused: VYRON offers none, but an
    // empty one to what is built as Go does, for the API that has it.
    let started = r#"(func (export "_initialize"))"#;
    let system = "wasi_snapshot_preview1";
    for (from, name, start, why) in [
        ("env", "system", "", "unknown import env::system"),
        (
            system,
            "thread_spawn",
            started,
            "unknown import wasi_snapshot_preview1::thread_spawn",
        ),
        (
            system,
            "fd_write",
            "",
            "no export _initialize: go build -buildmode=c-shared",
        ),
        (
            system,
            "fd_write",
            started,
            "it is made for a system, as those of Go: that is of extension API 1.8, it says 1.0",
        ),
    ] {
        let module = wat::parse_str(format!(
            r#"(module (import "{from}" "{name}" (func (param i32 i32 i32 i32) (result i32))) {ALLOC}
                {start}
                (func (export "vyron_run") (param i32 i32) (result i64) (i64.const 0)))"#
        ))
        .unwrap();
        std::fs::write(dir.join("extension.wasm"), module).unwrap();
        assert_eq!(
            Package::from_folder(&sandbox, &dir),
            Err(InstallError::Module(RunError::Invalid(why.into())))
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn what_it_may_not_do_it_does_not_get() {
    let sandbox = Sandbox::new();
    let case = package("vyron.case");
    let module = sandbox.compile(&case.wasm).unwrap();
    let with = |permissions: &str| {
        Manifest::parse(&case.manifest_text.replace(
            "permissions = [\"editor.read\", \"editor.write\"]",
            &format!("permissions = {permissions}"),
        ))
        .unwrap()
    };
    // It cannot read the selection: it is not given, there is nothing to do.
    let out = sandbox
        .run(
            &module,
            &with("[\"editor.write\"]"),
            None,
            request("snake", "fooBar"),
        )
        .unwrap();
    assert_eq!(out.reply, Default::default());
    // It may read but not write: its answer is refused.
    assert_eq!(
        sandbox.run(
            &module,
            &with("[\"editor.read\"]"),
            None,
            request("snake", "fooBar")
        ),
        Err(RunError::Refused(Permission::EditorWrite))
    );
}

#[test]
fn a_module_that_runs_away_is_stopped() {
    let (sandbox, compiled, manifest) = module(
        &format!(
            r#"(module {ALLOC} (func (export "vyron_run") (param i32 i32) (result i64) (loop $l (br $l)) (i64.const 0)))"#
        ),
        &[],
    );
    let started = std::time::Instant::now();
    assert_eq!(
        sandbox.run(&compiled.unwrap(), &manifest, None, Request::default()),
        Err(RunError::TooLong)
    );
    assert!(started.elapsed().as_secs() < 30);

    let (sandbox, compiled, manifest) = module(
        &format!(
            r#"(module {ALLOC} (func (export "vyron_run") (param i32 i32) (result i64) (drop (memory.grow (i32.const 2000))) (i64.const 0)))"#
        ),
        &[],
    );
    assert_eq!(
        sandbox.run(&compiled.unwrap(), &manifest, None, Request::default()),
        Err(RunError::TooMuchMemory)
    );

    let (sandbox, compiled, manifest) = module(
        &format!(
            r#"(module {ALLOC} (func (export "vyron_run") (param i32 i32) (result i64) unreachable))"#
        ),
        &[],
    );
    assert!(matches!(
        sandbox.run(&compiled.unwrap(), &manifest, None, Request::default()),
        Err(RunError::Crashed(_))
    ));

    let (_, compiled, _) = module(r#"(module (memory (export "memory") 1))"#, &[]);
    assert_eq!(
        compiled.unwrap_err(),
        RunError::Invalid("no export vyron_alloc".into())
    );
}

/// A module that reads a file of the project and answers what it holds,
/// or nothing when it is refused.
fn reader(path: &str) -> String {
    format!(
        r#"(module
  (import "vyron" "read_file" (func $read (param i32 i32) (result i64)))
  (import "vyron" "log" (func $log (param i32 i32)))
  {ALLOC}
  (data (i32.const 16) "{path}")
  (func (export "vyron_run") (param i32 i32) (result i64)
    (local $r i64)
    (call $log (i32.const 16) (i32.const {len}))
    (local.set $r (call $read (i32.const 16) (i32.const {len})))
    (if (result i64) (i64.lt_s (local.get $r) (i64.const 0))
      (then (i64.const 0))
      (else (local.get $r)))))"#,
        len = path.len()
    )
}

#[test]
fn it_reads_the_project_only_if_allowed_no_secret_and_nothing_outside() {
    let dir = folder("project");
    let project = dir.join("project");
    std::fs::create_dir_all(project.join("data")).unwrap();
    std::fs::write(project.join("data/answer.json"), r#"{"notify":"inside"}"#).unwrap();
    std::fs::write(dir.join("secret.json"), r#"{"notify":"outside"}"#).unwrap();

    let (sandbox, compiled, manifest) =
        module(&reader("data/answer.json"), &["project.read", "notify"]);
    let out = sandbox
        .run(
            &compiled.unwrap(),
            &manifest,
            Some(&project),
            Request::default(),
        )
        .unwrap();
    assert_eq!(out.reply.notify.as_deref(), Some("inside"));
    assert_eq!(out.logs, ["data/answer.json"]);

    // Without the permission, it reads nothing.
    let (sandbox, compiled, manifest) = module(&reader("data/answer.json"), &["notify"]);
    let out = sandbox
        .run(
            &compiled.unwrap(),
            &manifest,
            Some(&project),
            Request::default(),
        )
        .unwrap();
    assert_eq!(out.reply.notify, None);

    // Nor what keeps secrets, even by another name.
    std::fs::create_dir_all(project.join(".git")).unwrap();
    for name in [".env", ".git/config", "id_rsa"] {
        std::fs::write(project.join(name), r#"{"notify":"secret"}"#).unwrap();
    }
    let mut secrets = vec![".env", "./.env", ".git/config", "data/../.env", "id_rsa"];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(".env", project.join("notes.json")).unwrap();
        secrets.push("notes.json");
    }
    for path in secrets {
        let (sandbox, compiled, manifest) = module(&reader(path), &["project.read", "notify"]);
        let out = sandbox
            .run(
                &compiled.unwrap(),
                &manifest,
                Some(&project),
                Request::default(),
            )
            .unwrap();
        assert_eq!(out.reply.notify, None, "{path}");
    }

    // Nothing outside the project, whatever the path.
    let whole = dir.join("secret.json").to_string_lossy().replace('\\', "/");
    for path in [
        "../secret.json",
        "/etc/hostname",
        "data/../../secret.json",
        &whole,
    ] {
        let (sandbox, compiled, manifest) = module(&reader(path), &["project.read", "notify"]);
        let out = sandbox
            .run(
                &compiled.unwrap(),
                &manifest,
                Some(&project),
                Request::default(),
            )
            .unwrap();
        assert_eq!(out.reply.notify, None, "{path}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_damaged_list_keeps_off_what_was_turned_off() {
    let dir = folder("damaged");
    let mut library = Library::open(&dir);
    library.install(&package("vyron.case")).unwrap();
    library.install(&package("vyron.encode")).unwrap();
    library.set_enabled("vyron.case", false).unwrap();
    let state = dir.join("state.toml");
    let whole = std::fs::read(&state).unwrap();
    let on = |library: &Library, id: &str| library.get(id).unwrap().enabled;
    for len in 0..whole.len() {
        std::fs::write(&state, &whole[..len]).unwrap();
        let library = Library::open(&dir);
        assert!(library.from_previous, "{len}");
        assert!(!on(&library, "vyron.case"), "{len}");
        assert!(on(&library, "vyron.encode"), "{len}");
    }
    let aside = std::fs::read_dir(&dir).unwrap().flatten();
    let aside = aside.filter(|e| e.file_name().to_string_lossy().contains(".damaged-"));
    assert_eq!(aside.count(), 3, "the last ones only");
    // The next change puts the file right.
    let mut library = Library::open(&dir);
    library.set_enabled("vyron.encode", true).unwrap();
    assert_eq!(std::fs::read(&state).unwrap(), whole);
    assert!(!Library::open(&dir).from_previous);

    // Two windows: what one turned off, the other does not turn on again.
    let mut other = Library::open(&dir);
    library.set_enabled("vyron.encode", false).unwrap();
    other.set_enabled("vyron.case", true).unwrap();
    let now = Library::open(&dir);
    assert!(!on(&now, "vyron.encode") && on(&now, "vyron.case"));

    // Not readable: nothing is written over it.
    std::fs::remove_file(&state).unwrap();
    std::fs::create_dir(&state).unwrap();
    assert!(Library::open(&dir).set_enabled("vyron.case", true).is_err());
    assert!(state.is_dir());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn what_a_newer_vyron_keeps_of_the_extensions_stays() {
    let dir = folder("rest");
    let mut library = Library::open(&dir);
    library.install(&package("vyron.case")).unwrap();
    library.install(&package("vyron.encode")).unwrap();
    let state = dir.join("state.toml");
    let table = || -> toml::Table { std::fs::read_to_string(&state).unwrap().parse().unwrap() };
    let mut newer = table();
    newer.insert("seen".into(), toml::toml! { at = 5 }.into());
    newer.insert("version".into(), 1.into());
    newer["installed"]["vyron.case"]
        .as_table_mut()
        .unwrap()
        .insert("reread".into(), "by Nora".into());
    let text = toml::to_string(&newer).unwrap();
    for file in [state.clone(), dir.join("state.toml.previous")] {
        std::fs::write(file, &text).unwrap();
    }
    let mut library = Library::open(&dir);
    assert!(library.list.iter().all(|e| e.enabled && !e.modified));
    library.set_enabled("vyron.encode", false).unwrap();
    let now = table();
    assert_eq!(now["seen"], newer["seen"]);
    assert_eq!(now["installed"], newer["installed"]);
    assert_eq!(now["disabled"].as_array().unwrap().len(), 1);
    // What was agreed for a package is not agreed for another one.
    library.install(&package("vyron.case")).unwrap();
    assert_eq!(table()["installed"], newer["installed"], "the same bytes");
    let mut other = package("vyron.case");
    other.manifest_text.push('\n');
    library.install(&other).unwrap();
    assert!(table()["installed"]["vyron.case"].get("reread").is_none());
    assert_eq!(table()["seen"], newer["seen"]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_list_of_a_newer_vyron_is_left_as_it_is_and_all_is_off() {
    let dir = folder("newer");
    let mut open = Library::open(&dir);
    open.install(&package("vyron.case")).unwrap();
    let state = dir.join("state.toml");
    let newer = "version = 2\noff = [\"vyron.case\"]\n";
    let kept = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    // The file as it is, or cut: its copy says who wrote it.
    for there in [newer, "version = 2\nof", ""] {
        std::fs::write(&state, there).unwrap();
        std::fs::write(dir.join("state.toml.previous"), newer).unwrap();
        let mut library = Library::open(&dir);
        assert_eq!(library.newer.as_deref(), Some(state.as_path()), "{there}");
        assert!(!library.get("vyron.case").unwrap().enabled);
        for library in [&mut library, &mut open] {
            let case = package("vyron.case");
            let encode = package("vyron.encode");
            assert_eq!(library.install(&case), Err(InstallError::Newer));
            assert_eq!(library.install(&encode), Err(InstallError::Newer));
            assert_eq!(library.uninstall("vyron.case"), Err(InstallError::Newer));
            assert_eq!(
                library.set_enabled("vyron.case", true),
                Err(InstallError::Newer)
            );
        }
        assert_eq!(
            (
                kept("state.toml").as_str(),
                kept("state.toml.previous").as_str()
            ),
            (there, newer)
        );
        assert!(dir.join("vyron.case/extension.wasm").exists());
        assert!(!dir.join("vyron.encode").exists());
        assert!(!library.get("vyron.case").unwrap().enabled);
    }
    // Turned off in a window open since before: off until it closes.
    assert_eq!(
        open.set_enabled("vyron.case", false),
        Err(InstallError::Newer)
    );
    assert!(!open.get("vyron.case").unwrap().enabled);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn what_changes_behind_its_back_runs_no_more() {
    let dir = folder("modified");
    let mut library = Library::open(&dir);
    library.install(&package("vyron.case")).unwrap();
    let runner = library.get("vyron.case").unwrap().runner(&library.sandbox);

    // Its module is replaced on the disk: by another one that is valid.
    let other = package("vyron.encode");
    std::fs::write(dir.join("vyron.case/extension.wasm"), &other.wasm).unwrap();
    assert_eq!(
        runner.run(None, request("snake", "fooBar")),
        Err(RunError::Modified),
        "what was not compiled yet is checked before"
    );
    let mut library = Library::open(&dir);
    let case = library.get("vyron.case").unwrap();
    assert!(case.modified && !case.enabled);
    library.set_enabled("vyron.case", true).unwrap();
    assert!(!library.get("vyron.case").unwrap().enabled, "it stays off");
    let runner = library.get("vyron.case").unwrap().runner(&library.sandbox);
    assert_eq!(
        runner.run(None, request("snake", "fooBar")),
        Err(RunError::Modified)
    );

    // Installed again, it is itself again, and on.
    assert_eq!(
        library.install(&package("vyron.case")).unwrap(),
        Change::Reinstalled
    );
    let library = Library::open(&dir);
    let case = library.get("vyron.case").unwrap();
    assert!(!case.modified && case.enabled);

    // A folder put there by hand was never installed: it is off.
    let copy = dir.join("vyron.encode");
    std::fs::create_dir_all(&copy).unwrap();
    std::fs::write(copy.join("extension.toml"), &other.manifest_text).unwrap();
    std::fs::write(copy.join("extension.wasm"), &other.wasm).unwrap();
    let library = Library::open(&dir);
    let encode = library.get("vyron.encode").unwrap();
    assert!(encode.modified && !encode.enabled);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A module that reads a file of the project again and again, forever: the
/// work is in VYRON, which its budget of work does not count.
fn reread(path: &str) -> String {
    format!(
        r#"(module
  (import "vyron" "read_file" (func $read (param i32 i32) (result i64)))
  (memory (export "memory") 40)
  (func (export "vyron_alloc") (param $len i32) (result i32) (i32.const 4096))
  (data (i32.const 16) "{path}")
  (func (export "vyron_run") (param i32 i32) (result i64)
    (loop $l (drop (call $read (i32.const 16) (i32.const {len}))) (br $l))
    (i64.const 0)))"#,
        len = path.len()
    )
}

#[test]
fn a_module_that_reads_files_without_end_is_stopped_on_time() {
    let dir = folder("reread");
    std::fs::write(dir.join("big.txt"), "Nora Petit\n".repeat(100_000)).unwrap();
    let (sandbox, compiled, manifest) = module(&reread("big.txt"), &["project.read"]);
    let started = std::time::Instant::now();
    assert_eq!(
        sandbox.run(
            &compiled.unwrap(),
            &manifest,
            Some(&dir),
            Request::default()
        ),
        Err(RunError::TooLong)
    );
    let took = started.elapsed();
    assert!(
        took >= vyron_extensions::TIME && took < vyron_extensions::TIME * 2,
        "{took:?}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_module_may_not_grow_a_table_without_end() {
    let (sandbox, compiled, manifest) = module(
        &format!(
            r#"(module {ALLOC} (table 1 funcref)
  (func (export "vyron_run") (param i32 i32) (result i64)
    (drop (table.grow (ref.null func) (i32.const 50000000))) (i64.const 0)))"#
        ),
        &[],
    );
    assert_eq!(
        sandbox.run(&compiled.unwrap(), &manifest, None, Request::default()),
        Err(RunError::TooMuchMemory)
    );
}

#[test]
fn what_a_module_logged_is_kept_when_it_fails() {
    let (sandbox, compiled, manifest) = module(
        &format!(
            r#"(module
  (import "vyron" "log" (func $log (param i32 i32)))
  {ALLOC}
  (data (i32.const 16) "about to fail")
  (func (export "vyron_run") (param i32 i32) (result i64)
    (call $log (i32.const 16) (i32.const 13))
    unreachable))"#
        ),
        &[],
    );
    let (reply, logs) = sandbox.run_logged(&compiled.unwrap(), &manifest, None, Request::default());
    assert!(matches!(reply, Err(RunError::Crashed(_))), "{reply:?}");
    assert_eq!(logs, ["about to fail"]);
}

/// Found while a window is open: what runs there can be stopped, and nothing
/// else starts.
#[test]
fn a_newer_list_found_late_lets_an_extension_be_turned_off_only() {
    let dir = folder("newer-late");
    let mut library = Library::open(&dir);
    library.install(&package("vyron.case")).unwrap();
    library.install(&package("vyron.encode")).unwrap();
    library.set_enabled("vyron.encode", false).unwrap();
    let newer = "version = 2\n";
    std::fs::write(dir.join("state.toml"), newer).unwrap();
    let on = |library: &Library, id: &str| library.get(id).unwrap().enabled;
    let refused = library.set_enabled("vyron.encode", true);
    assert_eq!(refused, Err(InstallError::Newer));
    assert!(!on(&library, "vyron.encode") && on(&library, "vyron.case"));
    let refused = library.set_enabled("vyron.case", false);
    assert_eq!(refused, Err(InstallError::Newer));
    assert!(!on(&library, "vyron.case"));
    assert_eq!(
        std::fs::read_to_string(dir.join("state.toml")).unwrap(),
        newer
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// A module that logs the text it kept by the name `log`, and makes it an `x`
/// longer; it logs `log` when it cannot, and may fail once it did.
fn keeper(place: u32, fails: bool) -> String {
    let end = if fails { "unreachable" } else { "" };
    format!(
        r#"(module
          (import "vyron" "kept_get" (func $get (param i32 i32 i32) (result i64)))
          (import "vyron" "kept_set" (func $set (param i32 i32 i32 i32 i32) (result i64)))
          (import "vyron" "log" (func $log (param i32 i32)))
          {ALLOC}
          (data (i32.const 0) "log")
          (data (i32.const 16) "xxxxxxxxxxxxxxxx")
          (func (export "vyron_api") (result i32) (i32.const 0x10002))
          (func (export "vyron_run") (param i32 i32) (result i64)
            (local $was i64) (local $n i32)
            (local.set $was (call $get (i32.const {place}) (i32.const 0) (i32.const 3)))
            (if (i64.gt_s (local.get $was) (i64.const 0))
              (then
                (local.set $n (i32.wrap_i64 (local.get $was)))
                (call $log
                  (i32.wrap_i64 (i64.shr_u (local.get $was) (i64.const 32)))
                  (local.get $n))))
            (if (i64.ne (i64.const 0)
                  (call $set (i32.const {place}) (i32.const 0) (i32.const 3)
                    (i32.const 16) (i32.add (local.get $n) (i32.const 1))))
              (then (call $log (i32.const 0) (i32.const 3))))
            {end}
            (i64.const 0)))"#
    )
}

/// An extension made of a module that keeps something.
fn keeping(id: &str, permissions: &[&str], wat: &str) -> Result<Package, InstallError> {
    let manifest = format!(
        "id = \"{id}\"\nname = \"Keeper\"\nversion = \"1.0.0\"\napi = \"1.2\"\npermissions = {permissions:?}\n\n[[commands]]\nid = \"go\"\ntitle = \"Go\"\n"
    );
    Package::new(
        &Sandbox::new(),
        &manifest,
        wat::parse_str(wat).unwrap(),
        None,
    )
}

/// What an extension logs when it runs, in this project.
fn logged(library: &Library, id: &str, project: Option<&str>) -> Vec<String> {
    let runner = library.get(id).unwrap().runner(&library.sandbox);
    runner
        .in_project(project.map(str::to_owned))
        .run_logged(None, request("go", ""))
        .1
}

#[test]
fn what_an_extension_keeps_is_its_own_and_goes_with_it() {
    let dir = folder("keeps").join("extensions");
    let mut library = Library::open(&dir);
    let every = keeper(0, false);
    for id in ["nora.one", "nora.two"] {
        let package = keeping(id, &["storage"], &every).unwrap();
        library.install(&package).unwrap();
    }
    let none: Vec<String> = Vec::new();
    // It counts from one command to the next, and from one launch to the next.
    assert_eq!(logged(&library, "nora.one", None), none);
    assert_eq!(logged(&library, "nora.one", None), ["x"]);
    let mut library = Library::open(&dir);
    assert_eq!(logged(&library, "nora.one", Some("p1")), ["xx"]);
    // Another extension, of the same names, has its own.
    assert_eq!(logged(&library, "nora.two", None), none);
    // A new version finds what the one before kept; one that fails changes
    // nothing of it.
    let fails = keeping("nora.one", &["storage"], &keeper(0, true)).unwrap();
    library.install(&fails).unwrap();
    for _ in 0..2 {
        assert_eq!(logged(&library, "nora.one", None), ["xxx"]);
    }
    let again = keeping("nora.one", &["storage"], &every).unwrap();
    library.install(&again).unwrap();
    assert_eq!(logged(&library, "nora.one", None), ["xxx"]);
    library.look_at_kept("nora.one");
    assert!(library.get("nora.one").unwrap().kept > 0);
    // Erased at the wish of the person, or removed with it.
    library.erase_kept("nora.one").unwrap();
    assert_eq!(library.get("nora.one").unwrap().kept, 0);
    assert_eq!(logged(&library, "nora.one", None), none);
    library.uninstall("nora.one").unwrap();
    assert!(!dir.with_file_name("extensions-kept/nora.one").exists());
    library.install(&again).unwrap();
    assert_eq!(logged(&library, "nora.one", None), none);
    assert_eq!(logged(&library, "nora.two", None), ["x"]);
    std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn what_another_of_the_same_name_kept_is_not_given() {
    let dir = folder("impostor").join("extensions");
    let mut library = Library::open(&dir);
    let package = keeping("nora.one", &["storage"], &keeper(0, false)).unwrap();
    library.install(&package).unwrap();
    logged(&library, "nora.one", None);
    // Its folder is thrown away by hand; one of the same name comes later.
    std::fs::remove_dir_all(dir.join("nora.one")).unwrap();
    let mut library = Library::open(&dir);
    library.install(&package).unwrap();
    assert!(logged(&library, "nora.one", None).is_empty());
    std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn what_is_kept_of_a_project_stays_with_it() {
    let dir = folder("keeps-project").join("extensions");
    let mut library = Library::open(&dir);
    let package = keeping("nora.one", &["storage"], &keeper(1, false)).unwrap();
    library.install(&package).unwrap();
    assert!(logged(&library, "nora.one", Some("p1")).is_empty());
    assert_eq!(logged(&library, "nora.one", Some("p1")), ["x"]);
    assert!(logged(&library, "nora.one", Some("p2")).is_empty());
    // Without a project, nothing is kept, and it is told.
    assert_eq!(logged(&library, "nora.one", None), ["log"]);
    assert_eq!(logged(&library, "nora.one", None), ["log"]);
    std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn nothing_is_kept_without_the_permission_nor_for_an_older_interface() {
    let dir = folder("keeps-refused").join("extensions");
    let mut library = Library::open(&dir);
    let package = keeping("nora.one", &[], &keeper(0, false)).unwrap();
    library.install(&package).unwrap();
    assert_eq!(logged(&library, "nora.one", None), ["log"]);
    assert_eq!(logged(&library, "nora.one", None), ["log"]);
    assert!(!dir.with_file_name("extensions-kept").exists());

    let older = keeper(0, false).replace("0x10002", "0x10001");
    let manifest = "id = \"nora.old\"\nname = \"Old\"\nversion = \"1.0.0\"\napi = \"1.1\"\n\n[[commands]]\nid = \"go\"\ntitle = \"Go\"\n";
    let refused = Package::new(
        &Sandbox::new(),
        manifest,
        wat::parse_str(older).unwrap(),
        None,
    );
    let why = refused.unwrap_err().to_string();
    assert!(
        why.contains("is of extension API 1.2, it says 1.1"),
        "{why}"
    );
    std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn what_cannot_be_read_stops_the_command_and_says_why() {
    let dir = folder("keeps-newer").join("extensions");
    let mut library = Library::open(&dir);
    let package = keeping("nora.one", &["storage"], &keeper(0, false)).unwrap();
    library.install(&package).unwrap();
    let kept = dir.with_file_name("extensions-kept").join("nora.one");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(kept.join("everywhere.toml"), "version = 99\n").unwrap();
    let runner = library.get("nora.one").unwrap().runner(&library.sandbox);
    let why = runner.run(None, request("go", "")).unwrap_err();
    assert_eq!(why, RunError::Kept("a newer VYRON wrote it".into()));
    std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

/// A module that shows `panel`, and logs what the field `what` holds and what
/// was clicked, `none` for neither.
fn shower(panel: &str) -> String {
    let len = panel.len();
    let panel = panel.replace('"', "\\\"");
    format!(
        r#"(module
          (import "vyron" "panel_show" (func $show (param i32 i32) (result i64)))
          (import "vyron" "panel_field" (func $field (param i32 i32) (result i64)))
          (import "vyron" "panel_pressed" (func $pressed (result i64)))
          (import "vyron" "log" (func $log (param i32 i32)))
          {ALLOC}
          (data (i32.const 0) "what")
          (data (i32.const 8) "none")
          (data (i32.const 16) "{panel}")
          (func $say (param $given i64)
            (if (i64.lt_s (local.get $given) (i64.const 0))
              (then (call $log (i32.const 8) (i32.const 4)))
              (else
                (call $log
                  (i32.wrap_i64 (i64.shr_u (local.get $given) (i64.const 32)))
                  (i32.wrap_i64 (local.get $given))))))
          (func (export "vyron_api") (result i32) (i32.const 0x10004))
          (func (export "vyron_run") (param i32 i32) (result i64)
            (call $say (call $field (i32.const 0) (i32.const 4)))
            (call $say (call $pressed))
            (if (i64.ne (i64.const 0) (call $show (i32.const 16) (i32.const {len})))
              (then (call $log (i32.const 8) (i32.const 4))))
            (i64.const 0)))"#
    )
}

/// An extension made of a module that shows a panel.
fn showing(shows: &str, wat: &str) -> Result<Package, InstallError> {
    let manifest = format!(
        "id = \"nora.one\"\nname = \"One\"\nversion = \"1.0.0\"\napi = \"1.4\"\n{shows}\n\n[[commands]]\nid = \"go\"\ntitle = \"Go\"\n"
    );
    Package::new(
        &Sandbox::new(),
        &manifest,
        wat::parse_str(wat).unwrap(),
        None,
    )
}

const SHOWS: &str = "permissions = [\"panel\"]\npanel = \"go\"";

/// What came of an extension run once, and what it logged.
fn shown(package: &Package, pressed: Option<Pressed>) -> (Result<Reply, RunError>, Vec<String>) {
    let sandbox = Sandbox::new();
    let module = sandbox
        .compile_for(&package.wasm, &package.manifest)
        .unwrap();
    let request = Request {
        pressed,
        ..request("go", "")
    };
    sandbox.run_logged(&module, &package.manifest, None, request)
}

#[test]
fn a_panel_is_shown_and_tells_what_was_typed_and_clicked() {
    let panel = r#"{"title":"One","items":["Hello",{"button":"Go","runs":"go"}]}"#;
    let package = showing(SHOWS, &shower(panel)).unwrap();
    let (reply, logs) = shown(&package, None);
    let panel = reply.unwrap().panel.unwrap();
    assert_eq!((panel.title.as_str(), panel.items.len()), ("One", 2));
    assert_eq!(logs, ["none", "none"]);
    let pressed = Pressed {
        with: "milk".into(),
        fields: [("what".to_owned(), "tea é".to_owned())].into(),
    };
    assert_eq!(shown(&package, Some(pressed)).1, ["tea é", "milk"]);
}

#[test]
fn a_panel_that_is_wrong_is_told_and_none_is_shown_without_the_permission() {
    let wrong = showing(
        SHOWS,
        &shower(r#"{"items":[{"button":"Go","runs":"pay"}]}"#),
    )
    .unwrap();
    let why = shown(&wrong, None).0.unwrap_err();
    let expected = "item 1: \"pay\" is no command of the extension";
    assert_eq!(why, RunError::Panel(expected.into()));
    let wrong = showing(SHOWS, &shower("nothing")).unwrap();
    let why = shown(&wrong, None).0.unwrap_err();
    assert!(matches!(why, RunError::Panel(_)), "{why}");

    let refused = showing("", &shower(r#"{"title":"One"}"#)).unwrap();
    let pressed = Some(Pressed::default());
    let (reply, logs) = shown(&refused, pressed);
    assert_eq!(reply.unwrap().panel, None);
    assert_eq!(logs, ["none", "none", "none"]);
}

#[test]
fn a_panel_needs_an_interface_that_has_them() {
    let older = shower("{}").replace("0x10004", "0x10003");
    let manifest = "id = \"nora.old\"\nname = \"Old\"\nversion = \"1.0.0\"\napi = \"1.3\"\n\n[[commands]]\nid = \"go\"\ntitle = \"Go\"\n";
    let module = wat::parse_str(older).unwrap();
    let refused = Package::new(&Sandbox::new(), manifest, module, None);
    let why = refused.unwrap_err().to_string();
    assert!(
        why.contains("is of extension API 1.4, it says 1.3"),
        "{why}"
    );
}

/// A module that says this problem as many times.
fn finder(path: &str, line: i32, what: &str, times: u32) -> String {
    let (path_len, len) = (path.len(), what.len());
    format!(
        r#"(module
          (import "vyron" "problem" (func $problem (param i32 i32 i32 i32 i32)))
          {ALLOC}
          (data (i32.const 0) "{path}")
          (data (i32.const 2048) "{what}")
          (func (export "vyron_api") (result i32) (i32.const 0x10005))
          (func (export "vyron_run") (param i32 i32) (result i64)
            (local $i i32)
            (loop $again
              (call $problem (i32.const 0) (i32.const {path_len}) (i32.const {line})
                (i32.const 2048) (i32.const {len}))
              (local.set $i (i32.add (local.get $i) (i32.const 1)))
              (br_if $again (i32.lt_u (local.get $i) (i32.const {times}))))
            (i64.const 0)))"#
    )
}

fn finding(api: &str, wat: &str) -> Result<Package, InstallError> {
    let manifest = format!(
        "id = \"nora.one\"\nname = \"One\"\nversion = \"1.0.0\"\napi = \"{api}\"\n\n[[commands]]\nid = \"go\"\ntitle = \"Go\"\n"
    );
    let module = wat::parse_str(wat).unwrap();
    Package::new(&Sandbox::new(), &manifest, module, None)
}

#[test]
fn what_is_found_is_told_with_its_place_and_has_a_limit() {
    let found = |wat: &str| {
        let package = finding("1.5", wat).unwrap();
        shown(&package, None).0.unwrap().problems
    };
    let one = found(&finder("a/b.py", 4, " wrong here ", 1));
    assert_eq!(one.len(), 1);
    let one = (one[0].path.as_str(), one[0].line, one[0].what.as_str());
    assert_eq!(one, ("a/b.py", 4, "wrong here"));

    let long = "x".repeat(MOST_PROBLEM + 200);
    let many = found(&finder("", 0, &long, 5_000));
    assert_eq!(many.len(), MOST_PROBLEMS);
    assert_eq!((many[0].path.as_str(), many[0].line), ("", 1));
    assert_eq!(many[0].what.len(), MOST_PROBLEM);

    // Read outside of its memory: nothing is made up.
    let outside = finder("a", 1, "b", 1).replace(
        "(i32.const 2048) (i32.const 1)",
        "(i32.const -9) (i32.const 1)",
    );
    assert!(found(&outside).iter().all(|p| p.what.is_empty()));
}

#[test]
fn what_is_found_needs_an_interface_that_has_it() {
    let older = finder("", 1, "a", 1).replace("0x10005", "0x10004");
    let why = finding("1.4", &older).unwrap_err().to_string();
    let expected = "is of extension API 1.5, it says 1.4";
    assert!(why.contains(expected), "{why}");
}

#[test]
fn an_exact_place_and_the_files_need_an_interface_that_has_them() {
    let sandbox = Sandbox::new();
    let dir = folder("places");
    let run = |api: &str, more: &str, program: &str| {
        let manifest = format!(
            "id = \"test.places\"\nname = \"Places\"\nversion = \"1.0.0\"\napi = \"{api}\"\n\
             main = \"main.ry\"\n{more}\n[[commands]]\nid = \"go\"\ntitle = \"Go\"\n"
        );
        let package = Package::new(&sandbox, &manifest, program.into(), None).unwrap();
        let mut library = Library::open(&dir);
        library.install(&package).unwrap();
        let runner = library.get("test.places").unwrap().runner(&sandbox);
        let done = runner.run(None, request("go", "a"));
        std::fs::remove_dir_all(&dir).unwrap();
        done
    };
    let exact = "fn run(cx) = {problems: [{line: 2 from: 3 to: 2 kind: \"error\" text: \"No\"}]}";
    let why = run("1.8", "", exact).unwrap_err().to_string();
    let expected = "are of extension API 1.9, it says 1.8";
    assert!(why.contains(expected), "{why}");
    let found = run("1.9", "", exact).unwrap().reply.problems;
    // An end before the start is that of the line.
    let place = (found[0].line, found[0].from, found[0].to);
    assert_eq!((place, found[0].kind), ((2, 3, 0), Kind::Error));
    // What says no more than a line is still of the interface before.
    let line = "fn run(cx) = {problems: [{line: 2 text: \"No\"}]}";
    let found = run("1.5", "", line).unwrap().reply.problems;
    assert_eq!((found[0].from, found[0].kind), (0, Kind::Warning));
    let odd = "fn run(cx) = {problems: [{line: 2 kind: \"grave\" text: \"No\"}]}";
    let why = run("1.9", "", odd).unwrap_err().to_string();
    assert!(why.contains("grave"), "{why}");

    // The list of the files is a permission, and needs a project.
    let files = "fn run(cx) = match cx.files()\n  Ok(_) -> {notify: \"all\"}\n  Err(why) -> {notify: why}\nend";
    let says = |more: &str| run("1.9", more, files).unwrap().reply.notify;
    let refused = says("permissions = [\"notify\"]").unwrap();
    assert!(refused.contains("project.read"), "{refused}");
    let none = says("permissions = [\"notify\", \"project.read\"]").unwrap();
    assert!(!none.contains("project.read") && none != "all", "{none}");
}

#[test]
fn an_extension_may_only_bring_themes() {
    let sandbox = Sandbox::new();
    let written = |api: &str, more: &str| {
        format!(
            "id = \"test.colors\"\nname = \"Colors\"\nversion = \"1.0.0\"\napi = \"{api}\"\n{more}"
        )
    };
    let evening = "[[themes]]\nname = \"Evening\"\nextends = \"VYRON Dark\"\n";
    let whole = |manifest: &str, wasm: &[u8]| Package::new(&sandbox, manifest, wasm.to_vec(), None);
    let package = whole(&written("1.9", evening), b"").unwrap();
    assert!(!package.manifest.runs());

    // It is installed, and there the next day as it was.
    let dir = folder("themes");
    let source = dir.join("source");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(source.join("extension.toml"), written("1.9", evening)).unwrap();
    let read = Package::from_folder(&sandbox, &source).unwrap();
    let mut library = Library::open(&dir.join("installed"));
    library.install(&read).unwrap();
    let library = Library::open(&dir.join("installed"));
    let there = library.get("test.colors").unwrap();
    assert!(there.enabled && !there.modified);
    assert_eq!(there.manifest.themes[0].name, "Evening");
    let _ = std::fs::remove_dir_all(&dir);

    // What is not a theme, or asks for what nothing would use, is refused.
    let permission = format!("permissions = [\"project.read\"]\n{evening}");
    let twice = format!("{evening}{evening}");
    let odd = format!("{evening}colors = {{ sky = \"#0000ff\" }}\n");
    let many: String = (0..21)
        .map(|n| evening.replace("Evening", &format!("Evening {n}")))
        .collect();
    for (manifest, expected) in [
        (written("1.8", evening), "write api = \"1.9\""),
        (written("1.9", ""), "command"),
        (written("1.9", &permission), "command"),
        (written("1.9", &twice), "two of this name"),
        (written("1.9", &odd), "sky"),
        (written("1.9", &many), "20 at most"),
        (
            written("1.9", &evening.replace("VYRON Dark", "Nobody")),
            "Nobody",
        ),
    ] {
        let why = whole(&manifest, b"").unwrap_err().to_string();
        assert!(why.contains(expected), "{expected}: {why}");
    }
    let hidden = whole(&written("1.9", evening), b"\0asm").unwrap_err();
    assert!(hidden.to_string().contains("command"), "{hidden}");
}
