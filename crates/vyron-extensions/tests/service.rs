//! The one service an extension talks to: from its program to what would leave
//! this computer, with a network made up here.

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use vyron_extensions::service::{Answer, Ready, Trouble};
use vyron_extensions::{
    InstallError, Library, Manifest, ManifestError, Package, Reach, Reply, Request, RunError,
    Runner, Sandbox, TIME, Talk,
};

/// One for all these tests: the interpreter is compiled once.
static SANDBOX: LazyLock<Sandbox> = LazyLock::new(Sandbox::new);

/// A folder of its own for a test, empty.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-service-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The network of the tests: each address asked for, and its key.
#[derive(Default)]
struct Made {
    asked: Mutex<Vec<Ready>>,
    takes: Duration,
}

impl Reach for Made {
    fn call(&self, ready: &Ready, _: Duration) -> Result<Answer, Trouble> {
        self.asked.lock().unwrap().push(ready.clone());
        std::thread::sleep(self.takes);
        Ok(Answer {
            status: "200".into(),
            kind: "application/json".into(),
            body: r#"{"left": 12}"#.into(),
        })
    }
}

impl Made {
    fn addresses(&self) -> Vec<String> {
        let asked = self.asked.lock().unwrap();
        asked.iter().map(|ready| ready.address.clone()).collect()
    }
}

const TALKS: &str = r#"
id = "nora.stock"
name = "Stock"
version = "1.0.0"
api = "1.6"
main = "main.ry"
permissions = ["editor.read", "editor.write", "project.read", "service"]

[service]
address = "https://stock.example.com/v1"
key = "X-Api-Key: {key}"

[[commands]]
id = "go"
title = "Go"
"#;

fn package(manifest: &str, program: &str) -> Result<Package, InstallError> {
    Package::new(&SANDBOX, manifest, program.into(), None)
}

/// What runs an extension once it is installed.
fn runner(name: &str, manifest: &str, program: &str) -> Runner {
    let mut library = Library::open(&folder(name));
    let package = package(manifest, program).unwrap();
    library.install(&package).unwrap();
    library.get(&package.manifest.id).unwrap().runner(&SANDBOX)
}

fn talk(made: &Arc<Made>) -> Talk {
    Talk {
        reach: made.clone(),
        key: Some("shop-key-1234".into()),
    }
}

fn go(runner: &Runner, project: Option<&Path>) -> (Result<Reply, RunError>, Vec<String>) {
    let request = Request {
        command: "go".into(),
        locale: "en".into(),
        ..Request::default()
    };
    runner.run_logged(project, request)
}

fn says(reply: Result<Reply, RunError>) -> String {
    reply.unwrap().replace_selection.unwrap()
}

#[test]
fn a_program_talks_to_its_service_and_never_has_the_key() {
    let made = Arc::new(Made::default());
    let program = r#"
fn run(cx)
  answer = cx.get("milk?in=paris")?
  stock = parse_json(answer.body)?
  cx.post("milk" to_json({ordered: 3}))?
  cx.ask("DELETE" "bread")?
  "{answer.status} {stock.left}"
end
"#;
    let runner = runner("program", TALKS, program).talking(talk(&made));
    let (reply, logs) = go(&runner, None);
    assert_eq!(says(reply), "200 12");
    let made = made.asked.lock().unwrap();
    let key = Some(("X-Api-Key".to_owned(), "shop-key-1234".to_owned()));
    assert!(made.iter().all(|ready| ready.key == key));
    let asked: Vec<_> = (made.iter())
        .map(|ready| (ready.method, ready.address.as_str(), ready.body.clone()))
        .collect();
    let json = "application/json".to_owned();
    assert_eq!(
        asked,
        [
            ("GET", "https://stock.example.com/v1/milk?in=paris", None),
            (
                "POST",
                "https://stock.example.com/v1/milk",
                Some((r#"{"ordered": 3}"#.to_owned(), json))
            ),
            ("DELETE", "https://stock.example.com/v1/bread", None),
        ]
    );
    // The person can read what left, and the key is not in it.
    assert_eq!(
        logs,
        [
            "GET https://stock.example.com/v1/milk → 200",
            "POST https://stock.example.com/v1/milk → 200",
            "DELETE https://stock.example.com/v1/bread → 200",
        ]
    );
}

#[test]
fn nothing_else_is_reached() {
    let made = Arc::new(Made::default());
    for (at, path) in ["../admin", "%2e%2e/admin", "a#b"].into_iter().enumerate() {
        let program = format!("fn run(cx) = cx.get(\"{path}\")\n");
        let runner = runner(&format!("else-{at}"), TALKS, &program).talking(talk(&made));
        let (reply, logs) = go(&runner, None);
        let why = reply.unwrap_err().to_string();
        assert!(why.contains("is not a path of its service"), "{why}");
        assert!(logs.is_empty(), "{logs:?}");
    }
    assert!(made.addresses().is_empty());
}

#[test]
fn nothing_leaves_unless_the_person_asked() {
    let runner = runner("alone", TALKS, "fn run(cx) = cx.get(\"milk\")\n");
    let why = go(&runner, None).0.unwrap_err().to_string();
    assert_eq!(why, "nothing leaves from a command that runs by itself");
}

/// Whether something can leave now or not: it could keep what it read.
#[test]
fn what_keeps_secrets_is_not_given_to_an_extension_that_talks() {
    let project = folder("secrets");
    for (path, text) in [
        (".env", "KEY=1"),
        (".git/config", "[remote]"),
        ("notes.txt", "milk"),
    ] {
        let file = project.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(".env", project.join("plain.txt")).unwrap();
    let read = |path: &str| {
        let program = format!("fn run(cx) = cx.file(\"{path}\")\n");
        let name = format!("secrets-{}", path.replace(['.', '/'], "-"));
        let (reply, _) = go(&runner(&name, TALKS, &program), Some(&project));
        reply.map(|reply| reply.replace_selection.unwrap())
    };
    assert_eq!(read("notes.txt").as_deref(), Ok("milk"));
    let mut secrets = vec![".env", ".git/config"];
    if cfg!(unix) {
        secrets.push("plain.txt");
    }
    for path in secrets {
        assert!(matches!(read(path), Err(RunError::Program(_))), "{path}");
    }

    let runner = runner("secrets-open", TALKS, "fn run(cx) = cx.text\n");
    let on = |path: &str| {
        let request = Request {
            command: "go".into(),
            text: Some("text".into()),
            path: Some(path.into()),
            ..Request::default()
        };
        runner.run_logged(Some(&project), request).0
    };
    assert_eq!(on(".env"), Err(RunError::Secret));
    assert_eq!(on("/home/nora/id_rsa"), Err(RunError::Secret));
    assert_eq!(says(on("notes.txt")), "text");
}

#[test]
fn the_time_of_the_service_is_not_that_of_the_command() {
    let made = Arc::new(Made {
        takes: TIME + Duration::from_millis(400),
        ..Made::default()
    });
    let program = "fn run(cx) = match cx.get(\"milk\")\n  Ok(answer) -> answer.body\n  Err(why) -> why\nend\n";
    let runner = runner("slow", TALKS, program).talking(talk(&made));
    assert_eq!(says(go(&runner, None).0), r#"{"left": 12}"#);
}

#[test]
fn what_a_service_answers_changes_without_the_files() {
    let program = "fn run(cx) = \"a\"\n";
    let talks = TALKS.replace("\"editor.read\", \"editor.write\", \"project.read\", ", "");
    assert_eq!(runner("print", &talks, program).print(), None);
    let silent = without_service(&talks).replace("\"service\"", "");
    assert!(runner("print-silent", &silent, program).print().is_some());
}

/// The same manifest without its table `[service]`.
fn without_service(manifest: &str) -> String {
    let start = manifest.find("[service]").unwrap();
    let end = manifest.find("[[commands]]").unwrap();
    format!("{}{}", &manifest[..start], &manifest[end..])
}

#[test]
fn a_service_is_asked_for_with_its_address() {
    let read = |text: &str| Manifest::parse(text).map(|_| ());
    assert_eq!(read(TALKS), Ok(()));
    assert_eq!(
        read(&without_service(TALKS)),
        Err(ManifestError::BadService)
    );
    let unasked = TALKS.replace(", \"service\"]", "]");
    assert_eq!(read(&unasked), Err(ManifestError::BadService));
    let older = read(&TALKS.replace("1.6", "1.5")).unwrap_err();
    assert_eq!(
        older.to_string(),
        "extension API 1.5 has no service: write api = \"1.6\""
    );
    for (good, wrong, why) in [
        (
            "https://stock.example.com/v1",
            "http://stock.example.com",
            "it begins with https://",
        ),
        (
            "https://stock.example.com/v1",
            "https://192.168.1.1/",
            "of the Internet",
        ),
        ("X-Api-Key: {key}", "X-Api-Key", "how a key is sent"),
    ] {
        let refused = read(&TALKS.replace(good, wrong)).unwrap_err().to_string();
        assert!(refused.contains(why), "{refused}");
    }

    // Without it, its functions say why they do nothing.
    let silent = without_service(TALKS).replace(", \"service\"]", "]");
    let runner = runner("silent", &silent, "fn run(cx) = cx.get(\"milk\")\n");
    let why = go(&runner, None).0.unwrap_err().to_string();
    assert_eq!(why, "the extension has no permission service");
}

#[test]
fn a_module_that_talks_needs_an_interface_that_has_it() {
    let module = |api: &str| {
        wat::parse_str(format!(
            r#"(module
              (import "vyron" "service_call" (func (param i32 i32) (result i64)))
              (memory (export "memory") 1)
              (func (export "vyron_alloc") (param i32) (result i32) (i32.const 1024))
              (func (export "vyron_api") (result i32) (i32.const {api}))
              (func (export "vyron_run") (param i32 i32) (result i64) (i64.const 0)))"#
        ))
        .unwrap()
    };
    let new = |api: &str, module: Vec<u8>| {
        let manifest = without_service(TALKS)
            .replace(", \"service\"]", "]")
            .replace("main = \"main.ry\"\n", "")
            .replace("1.6", api);
        Package::new(&SANDBOX, &manifest, module, None)
    };
    assert!(new("1.6", module("0x10006")).is_ok());
    let why = new("1.5", module("0x10005")).unwrap_err().to_string();
    assert!(
        why.contains("is of extension API 1.6, it says 1.5"),
        "{why}"
    );
}
