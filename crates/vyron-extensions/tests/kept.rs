//! One extension of each version of the interface, kept as it was the day that
//! version was the last one: those in Rust and Go were built with the SDK of
//! that day, and are never built again. Each must install and do what it did.
//!
//! When a version is added, its extensions come in `kept/<version>-<language>`
//! with what they answer here. What is there is not rewritten: an extension
//! that no longer passes is one that no longer runs for the person who has it.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use vyron_extensions::api::{API, Api};
use vyron_extensions::service::{Answer, Ready, Trouble};
use vyron_extensions::{
    Library, Moment, Outcome, Package, Pressed, Reach, Request, Runner, Sandbox, Talk,
};

/// One for all these tests: the interpreter is compiled once.
static SANDBOX: LazyLock<Sandbox> = LazyLock::new(Sandbox::new);

/// Every extension kept, and its version.
const KEPT: &[(&str, &str)] = &[
    ("1.0", "rust"),
    ("1.1", "rythme"),
    ("1.2", "rust"),
    ("1.2", "rythme"),
    ("1.3", "rythme"),
    ("1.4", "rust"),
    ("1.4", "rythme"),
    ("1.5", "rust"),
    ("1.5", "rythme"),
    ("1.6", "rust"),
    ("1.6", "rythme"),
    ("1.7", "rythme"),
    ("1.8", "go"),
    ("1.9", "rust"),
    ("1.9", "rythme"),
    ("1.9", "themes"),
];

fn kept() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/kept")
}

/// An extension as it is kept, read as a folder a person installs.
fn package(name: &str) -> Package {
    let folder = kept().join(name);
    let manifest = std::fs::read_to_string(folder.join("extension.toml")).unwrap();
    let packed = folder.join("extension.wasm.gz");
    let program = if packed.exists() {
        let mut bytes = Vec::new();
        flate2::read::GzDecoder::new(std::fs::File::open(packed).unwrap())
            .read_to_end(&mut bytes)
            .unwrap();
        bytes
    } else {
        let main = if folder.join("main.ry").exists() {
            "main.ry"
        } else {
            "extension.wasm"
        };
        // One that only brings themes has no program.
        match std::fs::read(folder.join(main)) {
            Err(_) if name.ends_with("-themes") => Vec::new(),
            read => read.unwrap(),
        }
    };
    Package::new(&SANDBOX, &manifest, program, None)
        .unwrap_or_else(|e| panic!("{name} is no longer an extension: {e:?}"))
}

/// The network of the tests: what is asked, and with which key.
#[derive(Default)]
struct Made(Mutex<Vec<Ready>>);

impl Reach for Made {
    fn call(&self, ready: &Ready, _: Duration) -> Result<Answer, Trouble> {
        self.0.lock().unwrap().push(ready.clone());
        Ok(Answer {
            status: "200".into(),
            kind: "application/json".into(),
            body: r#"{"left": 12}"#.into(),
        })
    }
}

/// An extension installed, beside a project.
struct Tried {
    dir: PathBuf,
    library: Library,
    id: String,
    made: Arc<Made>,
}

impl Drop for Tried {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Tried {
    fn new(name: &str) -> Tried {
        let dir = std::env::temp_dir().join(format!("vyron-kept-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("shop")).unwrap();
        std::fs::write(dir.join("shop/notes.md"), "milk").unwrap();
        std::fs::write(dir.join("out.md"), "not yours").unwrap();
        let package = package(name);
        let mut library = Library::open(&dir.join("extensions"));
        // What it needs comes first.
        for needed in package.manifest.needs.keys() {
            let (name, _) = KEPT
                .iter()
                .map(|(api, language)| format!("{api}-{language}"))
                .map(|name| (name.clone(), self::package(&name).manifest.id))
                .find(|(_, id)| id == needed)
                .unwrap();
            library.install(&self::package(&name)).unwrap();
        }
        library.install(&package).unwrap();
        // Read again from the disk, as the next day.
        let library = Library::open(&dir.join("extensions"));
        assert!(library.broken.is_empty(), "{name}: {:?}", library.broken);
        let id = package.manifest.id.clone();
        assert!(
            library.get(&id).is_some(),
            "{name} is not there the next day"
        );
        Tried {
            dir,
            library,
            id,
            made: Arc::default(),
        }
    }

    fn runner(&self) -> Runner {
        let talk = Talk {
            reach: self.made.clone(),
            key: Some("shop-key-1234".into()),
        };
        let installed = self.library.get(&self.id).unwrap();
        installed
            .runner(&SANDBOX)
            .in_project(Some("shop".into()))
            .talking(talk)
    }

    fn does(&self, command: &str) -> Outcome {
        self.does_with(command, None)
    }

    fn does_with(&self, command: &str, pressed: Option<Pressed>) -> Outcome {
        self.runner()
            .run(Some(&self.dir.join("shop")), request(command, pressed))
            .unwrap_or_else(|e| panic!("{} {command}: {e:?}", self.id))
    }

    /// What it says at the bottom of the window.
    fn says(&self, command: &str) -> String {
        self.does(command).reply.notify.unwrap_or_default()
    }
}

fn request(command: &str, pressed: Option<Pressed>) -> Request {
    Request {
        command: command.into(),
        language: "markdown".into(),
        locale: "fr".into(),
        selection: Some("milk  \nbread".into()),
        text: Some("milk  \nbread\nmilk".into()),
        path: Some("notes.md".into()),
        pressed,
    }
}

fn pressed() -> Option<Pressed> {
    Some(Pressed {
        with: "milk".into(),
        fields: BTreeMap::from([("what".into(), "two litres".into())]),
    })
}

#[test]
fn there_is_one_for_each_version() {
    // A new version of the interface comes with its extension.
    for minor in 0..=API.minor {
        let version = Api {
            major: API.major,
            minor,
        }
        .to_string();
        assert!(
            KEPT.iter().any(|(api, _)| *api == version),
            "no extension kept for API {version}: add one in tests/kept"
        );
    }
    // And the list is what is on the disk, each made for what it says.
    let mut found: Vec<String> = std::fs::read_dir(kept())
        .unwrap()
        .map(|one| one.unwrap().file_name().into_string().unwrap())
        .collect();
    found.sort();
    let listed: Vec<String> = KEPT.iter().map(|(a, l)| format!("{a}-{l}")).collect();
    assert_eq!(found, listed);
    for (api, language) in KEPT {
        let package = package(&format!("{api}-{language}"));
        assert_eq!(package.manifest.api.to_string(), *api);
    }
}

#[test]
fn api_1_0_reads_writes_and_says() {
    let one = Tried::new("1.0-rust");
    let done = one.does("upper").reply;
    assert_eq!(done.replace_selection.as_deref(), Some("MILK  \nBREAD"));
    assert_eq!(done.notify.as_deref(), Some("Done"));
    let seen = one.does("where");
    assert_eq!(seen.logs, ["asked in fr"]);
    assert_eq!(
        seen.reply.notify.unwrap(),
        "markdown · fr · Some(\"notes.md\") · Some(\"milk  \\nbread\\nmilk\")"
    );
    assert_eq!(one.says("files"), "Ok(\"milk\") · true · true");
    assert_eq!(one.does("nothing").reply, Default::default());
}

#[test]
fn api_1_1_does_the_same_in_rythme() {
    let one = Tried::new("1.1-rythme");
    let done = one.does("upper").reply;
    assert_eq!(done.replace_selection.as_deref(), Some("MILK  \nBREAD"));
    assert_eq!(done.notify.as_deref(), Some("Done"));
    assert_eq!(
        one.says("where"),
        "markdown · fr · notes.md · milk  \nbread\nmilk"
    );
    assert_eq!(one.says("files"), "read milk · refused · refused");
    assert_eq!(one.does("nothing").reply, Default::default());
    let wrong = one.runner().run(None, request("wrong", None));
    assert!(
        format!("{wrong:?}").contains("this one says why"),
        "{wrong:?}"
    );
}

#[test]
fn api_1_2_keeps_and_forgets() {
    let two = Tried::new("1.2-rust");
    assert_eq!(
        two.says("keep"),
        "Ok(()) Ok(()) · (Ok(Some(\"for all\")), Ok([\"list\"])) · \
         (Ok(Some(\"milk  \\nbread\")), Ok([\"list\"]))"
    );
    assert_eq!(
        two.says("forget"),
        "Ok(()) · (Ok(None), Ok([])) · (Ok(Some(\"milk  \\nbread\")), Ok([\"list\"]))"
    );
    assert_eq!(
        two.says("recall"),
        "(Ok(None), Ok([])) · (Ok(Some(\"milk  \\nbread\")), Ok([\"list\"]))"
    );
    let two = Tried::new("1.2-rythme");
    assert_eq!(
        two.says("keep"),
        "Ok(()) Ok(()) · Some(\"for all\") [\"list\"] · Some(\"milk  \\nbread\") [\"list\"]"
    );
    assert_eq!(
        two.says("forget"),
        "Ok(()) · None [] · Some(\"milk  \\nbread\") [\"list\"]"
    );
    assert_eq!(
        two.says("recall"),
        "as it was · None [] · Some(\"milk  \\nbread\") [\"list\"]"
    );
}

#[test]
fn api_1_3_runs_by_itself() {
    let three = Tried::new("1.3-rythme");
    let command = &three.library.get(&three.id).unwrap().manifest.commands[0];
    assert_eq!(command.on, [Moment::Open, Moment::Save]);
    assert_eq!(command.languages, ["markdown"]);
    let done = three
        .runner()
        .alone(Moment::Save)
        .run(None, request("tidy", None))
        .unwrap();
    assert_eq!(done.reply.replace_selection.as_deref(), Some("milk\nbread"));
}

#[test]
fn api_1_4_shows_its_panel() {
    let rust = Tried::new("1.4-rust").does("show").reply.panel.unwrap();
    let rythme = Tried::new("1.4-rythme").does("show").reply.panel.unwrap();
    assert_eq!(rust.title, "Four things");
    assert_eq!(rust.items.len(), 10);
    assert_eq!(rust, rythme);
    for name in ["1.4-rust", "1.4-rythme"] {
        let four = Tried::new(name);
        let said = four.does_with("add", pressed()).reply.notify.unwrap();
        assert!(said.contains("two litres"), "{name}: {said}");
        assert!(said.contains("milk"), "{name}: {said}");
    }
}

#[test]
fn api_1_5_says_what_is_wrong() {
    // The first looks at the selection, the second at the whole file.
    for (name, of_check) in [
        ("1.5-rust", &[":1 Milk again"][..]),
        ("1.5-rythme", &[":1 Milk again", ":3 Milk again"]),
    ] {
        let five = Tried::new(name);
        let found = |command: &str| {
            let problems = five.does(command).reply.problems;
            let told = |p: vyron_extensions::Problem| format!("{}:{} {}", p.path, p.line, p.what);
            problems.into_iter().map(told).collect::<Vec<_>>()
        };
        assert_eq!(found("whole"), ["notes.md:2 In another file"], "{name}");
        assert_eq!(found("check"), of_check, "{name}");
        assert_eq!(five.says("check"), "Looked", "{name}");
    }
}

#[test]
fn api_1_6_talks_to_its_service() {
    for (name, get, post) in [
        ("1.6-rust", "true {\"left\": 12}", "true {\"left\": 12}"),
        (
            "1.6-rythme",
            "200 application/json {\"left\": 12}",
            "200 application/json {\"left\": 12}",
        ),
    ] {
        let six = Tried::new(name);
        assert_eq!(six.says("get"), get, "{name}");
        assert_eq!(six.says("post"), post, "{name}");
        let asked = six.made.0.lock().unwrap();
        assert_eq!(
            format!("{asked:?}"),
            "[GET https://stock.example.com/v1/milk?shop=1, \
             POST https://stock.example.com/v1/milk]"
        );
        let key = Some(("X-Api-Key".into(), "shop-key-1234".into()));
        assert!(asked.iter().all(|one| one.key == key), "{name}");
        let (sent, kind) = asked[1].body.clone().unwrap();
        assert_eq!(sent.replace(' ', ""), r#"{"add":2}"#, "{name}");
        assert_eq!(kind, "application/json", "{name}");
    }
}

#[test]
fn api_1_7_needs_the_others() {
    let seven = Tried::new("1.7-rythme");
    assert_eq!(seven.says("go"), "Seven, in fr");
    let manifest = &seven.library.get(&seven.id).unwrap().manifest;
    assert_eq!(manifest.needs.len(), 2);
    assert!(manifest.category.is_some());
}

#[test]
fn api_1_8_in_go() {
    let eight = Tried::new("1.8-go");
    let done = eight.does("upper").reply;
    assert_eq!(done.replace_selection.as_deref(), Some("MILK  \nBREAD"));
    assert_eq!(done.notify.as_deref(), Some("fr notes.md"));
    assert_eq!(done.problems.len(), 1);
    assert_eq!(eight.says("files"), "milk | refused");
    assert_eq!(eight.says("keep"), "milk  \nbread");
    let shown = eight.does_with("show", pressed()).reply;
    assert_eq!(shown.panel.unwrap().title, "Eight things");
    assert_eq!(shown.notify.as_deref(), Some("milk two litres"));
}

#[test]
fn api_1_9_says_the_exact_place_and_lists_the_files() {
    use vyron_extensions::Kind;
    // The first looks at the selection, the second at the whole file.
    for (name, last) in [("1.9-rust", 1), ("1.9-rythme", 3)] {
        let nine = Tried::new(name);
        std::fs::write(nine.dir.join("shop/.env"), "KEY=1").unwrap();
        std::fs::create_dir_all(nine.dir.join("shop/src")).unwrap();
        std::fs::write(nine.dir.join("shop/src/main.rs"), "").unwrap();
        let found = nine.does("check").reply.problems;
        let (known, milk) = found.split_last().unwrap();
        for one in milk {
            assert_eq!((one.from, one.to, one.kind), (1, 5, Kind::Error), "{name}");
        }
        assert_eq!(milk.last().unwrap().line, last, "{name}");
        assert_eq!((known.from, known.to, known.kind), (0, 0, Kind::Info));
        assert_eq!(known.path, "notes.md", "{name}");
        // The one that keeps secrets is not told.
        let said = nine.says("files");
        let words = said.replace(['"', ',', '[', ']', '(', ')'], " ");
        let files: Vec<&str> = words.split_whitespace().filter(|w| *w != "Ok").collect();
        assert_eq!(files, ["notes.md", "src/main.rs"], "{name}");
    }
}

#[test]
fn api_1_9_brings_themes() {
    let both = Tried::new("1.9-rythme");
    let its = &both.library.get(&both.id).unwrap().manifest;
    assert_eq!(its.themes[0].name, "Milk");
    let only = Tried::new("1.9-themes");
    let its = &only.library.get(&only.id).unwrap().manifest;
    assert!(!its.runs());
    let names: Vec<_> = its.themes.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Evening", "Late evening"]);
}
