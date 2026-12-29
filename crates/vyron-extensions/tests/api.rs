//! The version of the interface between VYRON and its extensions: said by
//! the manifest and by the module, the same on both sides, checked at
//! install and at load; and the guide that tells it, held to the code.

use std::path::{Path, PathBuf};
use vyron_extensions::api::{MODULE, NEEDS, PANELS, PLACES, PROBLEMS, RYTHME, SERVICE, THEMES};
use vyron_extensions::manifest::MOST_THEMES;
use vyron_extensions::panel::{MOST_CHARS, MOST_ITEMS, MOST_PANEL};
use vyron_extensions::sandbox::{
    MEMORY, MOST_BYTES, MOST_FILES, MOST_LOGS, MOST_PROBLEM, MOST_PROBLEMS, TIME,
};
use vyron_extensions::service::{ANSWERS_IN, MOST_CALLS, MOST_READ, MOST_SENT, WAITS};
use vyron_extensions::storage::{MOST_KEPT, MOST_NAME};
use vyron_extensions::{
    API, Api, Category, InstallError, Library, Manifest, Moment, Package, RunError, Sandbox,
    catalog,
};

/// A folder of its own for a test, empty.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-api-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A manifest, with a line for the version of the interface or none.
fn manifest(api: Option<&str>) -> String {
    let api = api.map(|a| format!("api = \"{a}\"\n")).unwrap_or_default();
    format!(
        "id = \"test.api\"\nname = \"Test\"\nversion = \"1.0.0\"\n{api}\n[[commands]]\nid = \"go\"\ntitle = \"Go\"\n"
    )
}

/// A module that does nothing, and says it was made for `packed`, or
/// says nothing.
fn module(packed: Option<u32>) -> Vec<u8> {
    let api = packed
        .map(|p| format!(r#"(func (export "vyron_api") (result i32) (i32.const {p}))"#))
        .unwrap_or_default();
    wat::parse_str(format!(
        r#"(module (memory (export "memory") 1)
            (func (export "vyron_alloc") (param i32) (result i32) (i32.const 1024))
            (func (export "vyron_run") (param i32 i32) (result i64) (i64.const 0))
            {api})"#
    ))
    .unwrap()
}

#[test]
fn the_sdk_writes_for_the_interface_vyron_offers() {
    assert_eq!(
        Api {
            major: vyron_extension::API_MAJOR,
            minor: vyron_extension::API_MINOR,
        },
        MODULE
    );
    // What it writes runs here: a later version only adds.
    assert!(MODULE.runs_on(API));
}

#[test]
fn the_extensions_that_come_with_vyron_say_it_on_both_sides() {
    let sandbox = Sandbox::new();
    for package in catalog(&sandbox) {
        let package = package.unwrap();
        // A program in Rythme says it in its manifest alone.
        if package.manifest.is_rythme() {
            assert_eq!(package.manifest.api, RYTHME, "{}", package.manifest.id);
            continue;
        }
        let module = sandbox.compile(&package.wasm).unwrap();
        assert!(
            module.get_export("vyron_api").is_some(),
            "{}: rebuild it with scripts/build-extensions.sh",
            package.manifest.id
        );
        assert_eq!(sandbox.api(&module), Ok(MODULE), "{}", package.manifest.id);
        assert_eq!(package.manifest.api, MODULE, "{}", package.manifest.id);
        assert!(
            package
                .manifest_text
                .contains(&format!("api = \"{MODULE}\"")),
            "{}: its extension.toml says it",
            package.manifest.id
        );
    }
}

#[test]
fn an_extension_that_does_not_say_was_made_for_the_first() {
    let sandbox = Sandbox::new();
    let p = Package::new(&sandbox, &manifest(None), module(None), None).unwrap();
    assert_eq!(p.manifest.api, Api { major: 1, minor: 0 });
    let p = Package::new(&sandbox, &manifest(Some("1.0")), module(None), None).unwrap();
    assert_eq!(p.manifest.api, Api { major: 1, minor: 0 });
    assert!(Package::new(&sandbox, &manifest(None), module(Some(0x0001_0000)), None).is_ok());
}

#[test]
fn the_module_and_its_manifest_must_agree() {
    let sandbox = Sandbox::new();
    let refused = Package::new(
        &sandbox,
        &manifest(Some("1.0")),
        module(Some(0x0002_0000)),
        None,
    );
    let error = RunError::Api {
        module: Api { major: 2, minor: 0 },
        manifest: Api { major: 1, minor: 0 },
    };
    assert_eq!(refused, Err(InstallError::Module(error.clone())));
    assert_eq!(
        error.to_string(),
        "its module was made for extension API 2.0, its manifest says 1.0"
    );
    // A module that says nothing is 1.0: a manifest may not claim more.
    let later = Api {
        minor: API.minor + 1,
        ..API
    };
    assert!(matches!(
        Package::new(
            &sandbox,
            &manifest(Some(&later.to_string())),
            module(None),
            None
        ),
        Err(InstallError::Manifest(_))
    ));
}

#[test]
fn an_extension_made_for_another_interface_is_refused_and_says_what_to_update() {
    let sandbox = Sandbox::new();
    let next = Api {
        major: API.major + 1,
        minor: 0,
    };
    let refused = Package::new(
        &sandbox,
        &manifest(Some(&next.to_string())),
        module(Some(next.packed())),
        None,
    )
    .unwrap_err();
    assert_eq!(
        refused.to_string(),
        format!("made for extension API {next}, this VYRON offers API {API}: update VYRON")
    );
    let old = Api { major: 0, minor: 3 };
    let refused = Package::new(
        &sandbox,
        &manifest(Some("0.3")),
        module(Some(old.packed())),
        None,
    )
    .unwrap_err();
    assert_eq!(
        refused.to_string(),
        format!(
            "made for extension API 0.3, which this VYRON (API {API}) no longer runs: update the extension"
        )
    );
}

#[test]
fn what_is_installed_is_checked_again_at_load() {
    let sandbox = Sandbox::new();
    let dir = folder("load");
    let mut library = Library::open(&dir);
    let p = Package::new(
        &sandbox,
        &manifest(Some(&API.to_string())),
        module(Some(API.packed())),
        None,
    )
    .unwrap();
    library.install(&p).unwrap();
    assert!(Library::open(&dir).broken.is_empty());

    // Its manifest now says an interface this VYRON does not offer: it is
    // not loaded, and the reason is said.
    let next = Api {
        major: API.major + 1,
        minor: 0,
    };
    std::fs::write(
        dir.join("test.api/extension.toml"),
        manifest(Some(&next.to_string())),
    )
    .unwrap();
    let library = Library::open(&dir);
    assert!(library.get("test.api").is_none());
    let (name, why) = &library.broken[0];
    assert_eq!(name, "test.api");
    assert!(why.contains("update VYRON"), "{why}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_module_that_never_says_its_version_is_stopped() {
    let sandbox = Sandbox::new();
    let forever = wat::parse_str(
        r#"(module (memory (export "memory") 1)
            (func (export "vyron_alloc") (param i32) (result i32) (i32.const 1024))
            (func (export "vyron_run") (param i32 i32) (result i64) (i64.const 0))
            (func (export "vyron_api") (result i32) (loop $l (br $l)) (i32.const 0)))"#,
    )
    .unwrap();
    let module = sandbox.compile(&forever).unwrap();
    assert_eq!(sandbox.api(&module), Err(RunError::TooLong));
    let m = Manifest::parse(&manifest(None)).unwrap();
    assert_eq!(
        sandbox.compile_for(&forever, &m).unwrap_err(),
        RunError::TooLong
    );
}

/// A guide, in a language.
fn guide(language: &str, page: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/guides")
        .join(language)
        .join(page);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn the_guide_tells_the_interface_as_the_code_has_it() {
    for (language, mebibytes) in [("en", "MiB"), ("fr", "Mio"), ("es", "MiB")] {
        let text = guide(language, "write-an-extension.md");
        let panels = guide(language, "extension-panels.md");
        assert!(
            panels.contains(&format!("api = \"{PANELS}\"")),
            "{language}"
        );
        let needs = guide(language, "extensions.md");
        assert!(needs.contains(&format!("api = \"{NEEDS}\"")), "{language}");
        for category in Category::ALL {
            let word = format!("`{}`", format!("{category:?}").to_lowercase());
            assert!(needs.contains(&word), "{language}: {word}");
        }
        let says = |what: &str| {
            assert!(
                text.contains(what),
                "{language}: the guide should say {what:?}"
            )
        };
        // The Rust example is of the version its SDK writes.
        says(&format!("api = \"{MODULE}\""));
        says(&format!("API {API}"));
        for name in [
            "memory",
            "vyron_api",
            "vyron_alloc",
            "vyron_run",
            "log",
            "read_file",
            "kept_get",
            "kept_set",
            "kept_forget",
            "kept_names",
        ] {
            says(&format!("`{name}"));
        }
        for permission in [
            "editor.read",
            "editor.write",
            "project.read",
            "notify",
            "storage",
            "on.open",
            "on.save",
            "panel",
            "service",
        ] {
            says(&format!("`{permission}`"));
        }
        says(&format!("{} {mebibytes}", MEMORY >> 20));
        says(&format!("{} {mebibytes}", MOST_BYTES >> 20));
        says(&format!("{} s", TIME.as_secs()));
        says(&MOST_LOGS.to_string());
        says(&format!("{} {mebibytes}", MOST_KEPT >> 20));
        says(&format!("{MOST_NAME} "));
        for name in [
            "kept",
            "keep",
            "names",
            "kept_here",
            "keep_here",
            "names_here",
        ] {
            says(&format!("cx.{name}"));
        }
        // Those of the panels are in a page of their own.
        for name in ["panel_show", "panel_field", "panel_pressed", "panel`"] {
            assert!(panels.contains(&format!("`{name}")), "{language}: {name}");
        }
        for name in ["cx.field(", "cx.pressed", "palette = false"] {
            assert!(panels.contains(name), "{language}: {name}");
        }
        let grouped = |n: usize| match language {
            "en" => format!("{},{:03} ", n / 1000, n % 1000),
            "fr" => format!("{} {:03} ", n / 1000, n % 1000),
            _ => format!("{}.{:03} ", n / 1000, n % 1000),
        };
        let checks = guide(language, "extension-checks.md");
        assert!(checks.contains(&format!("api = \"{PROBLEMS}\"")));
        for name in ["problem(", "problems", "replace", "Err("] {
            assert!(checks.contains(&format!("`{name}")), "{language}: {name}");
        }
        assert!(checks.contains(&format!("api = \"{PLACES}\"")));
        for name in [
            "from`",
            "to`",
            "kind`",
            "problem_at(",
            "list_files()",
            "cx.files()",
        ] {
            assert!(checks.contains(&format!("`{name}")), "{language}: {name}");
        }
        let most = grouped(MOST_FILES);
        assert!(checks.contains(&most), "{language}: {most}");
        // The extension that only brings themes is one, as it is written there.
        let themes = guide(language, "extension-themes.md");
        let mut blocks = themes.split("```toml\n").skip(1);
        let its = blocks.next().and_then(|b| b.split("```").next()).unwrap();
        let its = Package::new(&Sandbox::new(), its, Vec::new(), None).unwrap();
        assert_eq!(its.manifest.themes.len(), 2, "{language}");
        assert_eq!(its.manifest.api, THEMES, "{language}");
        for limit in [format!("{MOST_THEMES} "), "60 ".to_owned()] {
            assert!(themes.contains(&limit), "{language}: {limit}");
        }
        let limits = [format!(" {MOST_PROBLEMS} "), grouped(MOST_PROBLEM)];
        for limit in limits {
            assert!(checks.contains(&limit), "{language}: {limit}");
        }
        let service = guide(language, "extension-services.md");
        for what in [
            format!("api = \"{SERVICE}\""),
            format!("extension_for!(\"{SERVICE}\", run)"),
            "`service_call(ptr, len) -> i64`".to_owned(),
            format!(" {MOST_CALLS} "),
            format!(" {} {mebibytes} ", MOST_SENT >> 20),
            format!(" {} {mebibytes} ", MOST_READ >> 20),
            format!(" {} s ", ANSWERS_IN.as_secs()),
            format!(" {} s ", WAITS.as_secs()),
        ] {
            assert!(service.contains(&what), "{language}: {what}");
        }
        for n in [MOST_ITEMS, MOST_CHARS] {
            assert!(panels.contains(&grouped(n)), "{language}: {}", grouped(n));
        }
        let kibibytes = mebibytes.replace('M', "K");
        let room = format!("{} {kibibytes}", MOST_PANEL >> 10);
        assert!(panels.contains(&room), "{language}: {room}");
        // The command that runs by itself is read as it is written there.
        let blocks = text.split("```toml\n").skip(1);
        let mut blocks = blocks.map(|b| b.split("```").next().unwrap());
        let alone = blocks.find(|b| b.contains("on = [")).unwrap();
        let start = format!(
            "id = \"nora.tidy\"\nname = \"Tidy\"\nversion = \"1.0.0\"\napi = \"{API}\"\n\
             permissions = [\"on.save\"]\n{alone}"
        );
        let tidy = Manifest::parse(&start).unwrap();
        assert_eq!(tidy.alone(Moment::Save, "python").count(), 1);
        assert_eq!(tidy.alone(Moment::Save, "rust").count(), 0);
    }
}
