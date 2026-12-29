//! An example of every file VYRON writes, as each version wrote it: what is
//! on the computer of someone must still be read after an update.
//!
//! `kept/1/` was written by VYRON 0.1.0, in December 2026, before any format
//! changed. Never write it again: a new format gets a folder of its own,
//! `kept/2/`, and the tests of `1/` stay. The lists refused, the documents not saved and the
//! dictionary (`refused.json`, `unsaved.json`, `dictionary.txt`) are written
//! by functions of the window: a run of them gave the bytes, and the first
//! two are read by a test beside each (`trust.rs`, `hot_exit.rs`).
//!
//! `kept/2/` has what the last VYRON to write `state.toml` without its version
//! kept, and that `1/` does not show: the same rules hold.
//!
//! `kept/3/` has the first register of the projects. What `1/` has of a
//! project is named after its path; the names of today are in the test that
//! reads the register.
//!
//! `kept/4/` has the first versions of a file that say who wrote them: `1/`
//! has only those the person saved.
//!
//! `kept/5/` has a task of the journal with its end, which `1/` says nothing
//! of.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use vyron_agent::semantic::{Semantic, pieces};
use vyron_ai::Provider;
use vyron_core::Locale;
use vyron_deps::{Advisory, Dependency, Ecosystem, Findings, Whole};
use vyron_extensions::{Library, Manifest, Package, Signer};
use vyron_filesystem::copies::{Copies, Did, Doing, Keeper};
use vyron_filesystem::history::{Origin, record, record_at, versions};
use vyron_filesystem::{By, Door};
use vyron_git::online::{Access, Address, Copy, Look, Sides};
use vyron_panels::debug_launch::{Launch, Launches};
use vyron_settings::{
    ClosedFile, ExternalAgent, GitAccount, Keys, OpenFile, OpenSplit, OpenTerminal, Paths, Session,
    Settings, State,
};
use vyron_understand::health_days::{self, Days};
use vyron_understand::journal::{self, End, Event, How, Journal};
use vyron_understand::last_check::LastCheck;
use vyron_understand::memory::{self, Entry, Memory, Pin};
use vyron_understand::test_radar::{History, Outcome, Run, TestResult, fnv};
use vyron_understand::tours::{self, Step, Tour};

/// The project of the examples. A Unix path on every system: the tests
/// compare texts, no such file exists.
const SHOP: &str = "/home/nora/shop";
/// When the examples were written: seconds since 1970.
const AT: i64 = 1_798_036_000;

thread_local! {
    /// The examples are read as if they had the ends of lines of Windows.
    static WINDOWS: Cell<bool> = const { Cell::new(false) };
}

/// The examples of a version.
fn kept(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/kept/1")
        .join(name)
}

/// Those of the second folder.
fn kept_since(name: &str) -> PathBuf {
    kept("../2").join(name)
}

/// Those of the third folder.
fn kept_last(name: &str) -> PathBuf {
    kept("../3").join(name)
}

/// Those of the fourth folder.
fn kept_who(name: &str) -> PathBuf {
    kept("../4").join(name)
}

/// Those of the fifth folder.
fn kept_ends(name: &str) -> PathBuf {
    kept("../5").join(name)
}

fn temp(name: &str) -> PathBuf {
    let ends = if WINDOWS.get() { "-crlf" } else { "" };
    let name = format!("vyron-kept-{name}{ends}-{}", std::process::id());
    let dir = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// An example, copied where a reader looks for it: reading may move a file.
fn put(name: &str, to: &Path) {
    put_from(&kept(name), to);
}

fn put_from(example: &Path, to: &Path) {
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    let mut bytes = std::fs::read(example).unwrap();
    if WINDOWS.get() {
        let text = String::from_utf8(bytes).unwrap();
        bytes = text.replace('\n', "\r\n").into_bytes();
    }
    std::fs::write(to, bytes).unwrap();
}

fn path(p: &str) -> PathBuf {
    PathBuf::from(p)
}

fn state() -> State {
    State {
        reopen: Some(path(SHOP)),
        recent_folders: vec![path(SHOP), path("/home/nora/blog")],
        recent_files: vec![
            path("/home/nora/shop/src/café.rs"),
            path("/home/nora/notes.txt"),
        ],
        sessions: vec![
            Session {
                folder: Some(path(SHOP)),
                files: vec![
                    OpenFile {
                        path: path("/home/nora/shop/src/main.rs"),
                        line: 12,
                        column: 4,
                        bookmarks: vec![3, 40],
                        pinned: true,
                        ..OpenFile::default()
                    },
                    OpenFile {
                        path: path("/home/nora/shop/src/café.rs"),
                        line: 0,
                        column: 7,
                        ..OpenFile::default()
                    },
                ],
                active: Some(1),
                terminals: vec![
                    OpenTerminal {
                        directory: Some(path("/home/nora/shop/web")),
                        name: Some("serveur".into()),
                        shown: true,
                        ..OpenTerminal::default()
                    },
                    OpenTerminal {
                        shell: Some("/usr/bin/fish".into()),
                        args: vec!["-l".into()],
                        beside: true,
                        ..OpenTerminal::default()
                    },
                ],
                split: Some(OpenSplit {
                    file: 0,
                    down: true,
                    share: 0.25,
                    chosen: 0,
                    ..OpenSplit::default()
                }),
                closed: vec![ClosedFile {
                    path: path("/home/nora/shop/README.md"),
                    line: 2,
                    column: 7,
                    place: 1,
                    pinned: true,
                    group: 4,
                    ..ClosedFile::default()
                }],
                ..Session::default()
            },
            Session {
                folder: None,
                files: vec![OpenFile {
                    path: path("/home/nora/notes.txt"),
                    line: 9,
                    ..OpenFile::default()
                }],
                active: Some(0),
                ..Session::default()
            },
        ],
        journal_paused: true,
        searches: vec!["fn main".into(), "a \"quoted\" one".into()],
        replacements: vec!["run".into()],
        used_commands: vec!["file.save".into(), "edit.undo".into()],
        trusted_folders: Some(vec![path(SHOP)]),
        git_tokens: BTreeMap::from([("https://git.example.com:8443".into(), "nora".into())]),
        git_accounts: BTreeMap::from([(
            "https://git.example.com:8443".into(),
            GitAccount {
                kind: "gitea".into(),
                web: "https://git.example.com:8443/tools".into(),
                login: "nora".into(),
                ..GitAccount::default()
            },
        )]),
        git_last: Some("https://git.example.com:8443".into()),
        git_to_forget: BTreeSet::from(["https://old.example.com".into()]),
        // The rest came after these examples.
        ..State::default()
    }
}

/// The same, with what came after the first examples.
fn state_since() -> State {
    State {
        external_agreed: BTreeMap::from([("Agent of Nora".into(), "0123456789abcdef".into())]),
        ..state()
    }
}

/// What a VYRON that knew no trust remembered.
fn first_state() -> State {
    State {
        reopen: Some(path(SHOP)),
        recent_folders: vec![path(SHOP)],
        sessions: vec![Session {
            folder: Some(path(SHOP)),
            files: vec![OpenFile {
                path: path("/home/nora/shop/src/main.rs"),
                line: 3,
                column: 1,
                ..OpenFile::default()
            }],
            active: Some(0),
            ..Session::default()
        }],
        ..State::default()
    }
}

fn settings() -> Settings {
    let mut s = Settings::default();
    s.appearance.theme = "VYRON Light".into();
    s.appearance.locale = Some(Locale::Fr);
    s.appearance.ui_scale = 1.25;
    s.appearance.editor_font_size = 15.5;
    s.appearance.editor_font = "Fira Code".into();
    s.editor.tab_size = 2;
    s.editor.insert_spaces = false;
    s.files.auto_save = vyron_settings::AutoSave::OnFocusChange;
    s.files.hot_exit = false;
    s.terminal.shell = "/usr/bin/fish".into();
    s.ai.provider = "ollama".into();
    s.keybindings
        .insert("file.save".into(), "Mod+Shift+S".into());
    s.keybindings.insert("app.quit".into(), String::new());
    s
}

/// The same, with an external agent.
fn settings_since() -> Settings {
    let words = |list: &[&str]| list.iter().map(|w| (*w).to_owned()).collect();
    let mut s = settings();
    s.ai.provider = "nora".into();
    s.ai.agent = "Agent of Nora".into();
    s.ai.external = vec![ExternalAgent {
        name: "Agent of Nora".into(),
        program: "/opt/nora/agent".into(),
        args: words(&["--stdio"]),
        keep: words(&["NORA_KEY"]),
        asks: words(&["ask"]),
        lends: true,
    }];
    s
}

/// What was asked of the programs debugged, the last one first.
fn launches() -> [Launch; 2] {
    [
        Launch {
            project: Some(path(SHOP)),
            program: path("/home/nora/shop/pay.py"),
            arguments: "--name \"Nora Petit\"".into(),
            every_error: true,
            ..Launch::default()
        },
        Launch {
            project: None,
            program: path("/home/nora/notes.py"),
            arguments: "one".into(),
            every_error: false,
            ..Launch::default()
        },
    ]
}

/// A line of each kind.
fn events() -> Vec<Event> {
    let event = |after, kind, file: &str, text: &str| Event {
        at: AT + after,
        kind,
        project: SHOP.into(),
        file: file.into(),
        text: text.into(),
        run: String::new(),
        end: None,
    };
    vec![
        event(0, journal::Kind::Edit, "src/café.rs", ""),
        event(60, journal::Kind::Save, "src/café.rs", ""),
        event(120, journal::Kind::Task, "", "cargo test"),
        event(180, journal::Kind::Note, "", "Demander à Nora pour l'API"),
    ]
}

fn runs() -> Vec<Run> {
    let result = |name: &str, outcome, ms, message: &str| TestResult {
        suite: "src/main.rs".into(),
        name: name.into(),
        outcome,
        ms,
        message: message.into(),
        shots: Vec::new(),
    };
    vec![
        Run {
            at: AT,
            command: "cargo test".into(),
            took_ms: 4200,
            exit: Some(101),
            stopped: false,
            part_of: None,
            state: Some("1f2e3d4c5b6a7988".into()),
            results: vec![
                result("adds", Outcome::Passed, Some(12), ""),
                result("pays", Outcome::Failed, None, "left: 1\nright: 2"),
                result("ships", Outcome::Skipped, None, ""),
            ],
            tail: String::new(),
            masked: false,
        },
        Run {
            at: AT + 600,
            command: "cargo test".into(),
            took_ms: 90,
            exit: None,
            stopped: true,
            part_of: None,
            state: None,
            results: Vec::new(),
            tail: "error: could not compile `shop`".into(),
            masked: false,
        },
    ]
}

fn days() -> Vec<health_days::Day> {
    use vyron_understand::health::Kind;
    let day = |text: &str, score, steps, worse: &[&str]| health_days::Day {
        day: text.parse().unwrap(),
        score,
        steps,
        spots: vec![health_days::Spot {
            file: "src/café.rs".into(),
            commits: 12,
            lines: 400,
            authors: 2,
        }],
        worse: worse.iter().map(|w| (*w).to_owned()).collect(),
    };
    vec![
        day("2026-12-22", 74, vec![(Kind::Secrets, 1)], &[]),
        day(
            "2026-12-23",
            61,
            vec![
                (Kind::Vulnerable, 1),
                (Kind::Failing, 1),
                (Kind::Lost, 2),
                (Kind::Flaky, 1),
                (Kind::MaybeSecrets, 1),
                (Kind::Islands, 3),
                (Kind::Hot, 1),
                (Kind::Behind, 4),
                (Kind::Unchecked, 0),
                (Kind::Untested, 0),
            ],
            &["src/café.rs"],
        ),
    ]
}

fn dependencies() -> Vec<Dependency> {
    [("time", "0.1.0"), ("serde", "1.0.200")]
        .map(|(name, version)| Dependency {
            ecosystem: Ecosystem::Cargo,
            name: name.into(),
            wanted: version.into(),
            resolved: Some(version.into()),
            dev: false,
            manifest: path("Cargo.toml"),
            line: 0,
        })
        .to_vec()
}

fn findings() -> Findings {
    let mut found = Findings {
        vulnerabilities_checked: true,
        ..Findings::default()
    };
    found
        .latest
        .insert((Ecosystem::Cargo, "serde".to_owned()), "1.0.300".to_owned());
    found.advisories.insert(
        (Ecosystem::Cargo, "time".to_owned(), "0.1.0".to_owned()),
        vec![Advisory {
            id: "RUSTSEC-2020-0071".into(),
            summary: "Segfault".into(),
            severity: None,
            fixed: vec!["0.2.23".into()],
            aliases: vec!["CVE-2020-26235".into()],
        }],
    );
    found
}

fn project_memory() -> Memory {
    let entry = |id, kind, title: &str, body: &str, pin| Entry {
        id,
        kind,
        title: title.into(),
        body: body.into(),
        pin,
        author: "Nora Petit".into(),
        time: AT,
        rest: Default::default(),
    };
    let mut memory = Memory::default();
    memory.entries = vec![
        entry(
            1_766_500_000_000,
            memory::Kind::Note,
            "Les prix sont en centimes",
            "Jamais en virgule.",
            Some(Pin {
                file: "src/café.rs".into(),
                line: 12,
                code: "fn price() -> u64 {".into(),
                rest: Default::default(),
            }),
        ),
        entry(
            1_766_500_000_001,
            memory::Kind::Decision,
            "PostgreSQL",
            "",
            None,
        ),
        entry(
            1_766_500_000_002,
            memory::Kind::Warning,
            "Do not cache",
            "",
            None,
        ),
    ];
    memory
}

fn tour() -> Tour {
    let mut other = serde_json::Map::new();
    other.insert("ref".into(), "main".into());
    Tour {
        schema: Some("https://aka.ms/codetour-schema".into()),
        title: "Bienvenue".into(),
        description: Some("La boutique en deux étapes.".into()),
        steps: vec![
            Step {
                file: Some("src/main.rs".into()),
                line: Some(3),
                title: Some("Le début".into()),
                description: "Tout part d'**ici**.".into(),
                pattern: Some(r"^\s*fn main\(\)".into()),
                ..Step::default()
            },
            Step {
                directory: Some("src".into()),
                description: "Le code.".into(),
                ..Step::default()
            },
        ],
        primary: Some(true),
        other,
    }
}

const MANIFESTS: [&str; 2] = [
    "id = \"test.on\"\nname = \"On\"\nversion = \"1.0.0\"\nauthor = \"Nora Petit\"\nvyron = \">=0.1\"\ndescription = \"Stays on.\"\n\n[[commands]]\nid = \"run\"\ntitle = \"Run\"\n",
    "id = \"test.off\"\nname = \"Off\"\nversion = \"1.2.0\"\nauthor = \"Nora Petit\"\nvyron = \">=0.1\"\ndescription = \"Turned off.\"\n\n[[commands]]\nid = \"run\"\ntitle = \"Run\"\n",
];

/// Never run: the library only takes its fingerprint.
const MODULE: &[u8] = b"not a module";

fn package(manifest: &str) -> Package {
    Package {
        manifest: Manifest::parse(manifest).unwrap(),
        manifest_text: manifest.into(),
        wasm: MODULE.into(),
        readme: None,
        signature: None,
        signer: Signer::Nobody,
        vouched: false,
        from: None,
    }
}

/// The server the vectors were asked of.
const ASKED: &str = "http://127.0.0.1:11434/v1";
/// The text of a file searched by its meaning.
const TEXT: &str = "fn price() -> u64 {\n    1200\n}\n";

/// A model of embeddings on this computer, which gives every text the same
/// vector.
fn embeddings() -> Provider {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for socket in listener.incoming().map_while(Result::ok) {
            let mut reader = BufReader::new(socket);
            let (mut length, mut line) = (0, String::new());
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                let header = line.to_ascii_lowercase();
                if let Some(n) = header.strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap_or(0);
                }
                line.clear();
            }
            let mut body = vec![0; length];
            let _ = reader.read_exact(&mut body);
            let asked: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let data: Vec<_> = (0..asked["input"].as_array().map_or(0, Vec::len))
                .map(|i| serde_json::json!({"index": i, "embedding": [0.5, 0.25, -1.0]}))
                .collect();
            let reply = serde_json::json!({ "data": data }).to_string();
            let _ = write!(
                reader.get_mut(),
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
        }
    });
    let mut provider = Provider::new(vyron_ai::find("custom"));
    provider.endpoint = endpoint;
    provider.model = "tiny-embed".into();
    provider
}

/// A version of a file, and when it was saved, in milliseconds.
/// What each of those who write kept.
const WRITTEN: [(&str, Origin); 3] = [
    (VERSION, Origin::Before),
    (TEXT, Origin::Agent),
    ("fn price() -> u64 {\n    1300\n}\n", Origin::Tool),
];
const VERSION: &str = "// été\nfn a() {}\n";
const SAVED: i64 = 1_766_500_000_000;

/// The name an address has in the file of the vectors.
fn mark(address: &str) -> String {
    format!("{:016x}", fnv(address.as_bytes()))
}

/// How many pieces were sent to find `TEXT` again, with the vectors of
/// `file`.
fn sent(provider: &Provider, file: &Path) -> usize {
    let mut search = Semantic::new(provider.clone(), Some(file.to_path_buf()));
    let pieces = pieces("src/price.rs", TEXT);
    let found = search
        .nearest("price", &pieces, 5, &AtomicBool::new(false), &mut |_, _| {})
        .unwrap();
    assert_eq!(found.len(), 1);
    search.sent
}

/// Wrote `kept/1/`. Never run it again for this folder: the examples are
/// worth something because an older VYRON wrote them.
#[test]
#[ignore = "the examples are written once"]
fn write_the_examples() {
    let dir = temp("write");
    let shop = Path::new(SHOP);
    let give = |from: &Path, name: &str| {
        let to = kept(name);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(from, to).unwrap();
    };
    let paths = Paths::under(&dir, &dir);

    state().save(&paths.state).unwrap();
    give(&paths.state, "state.toml");
    first_state().save(&paths.state).unwrap();
    give(&paths.state, "state-first.toml");
    settings().save(&paths).unwrap();
    give(&paths.settings, "config.toml");
    Keys::load(&paths.keys)
        .set("openai", Some("words, not a key"))
        .unwrap();
    give(&paths.keys, "keys.toml");

    let journal = Journal::new(dir.join("journal"));
    events().iter().for_each(|e| journal.append(e).unwrap());
    give(&dir.join("journal/2026-12.jsonl"), "journal/2026-12.jsonl");
    let history = History::of(&dir.join("test-radar"), shop);
    runs().iter().for_each(|r| history.add(r).unwrap());
    give(&history.file, "test-radar/project.jsonl");
    let kept_days = Days::of(&dir.join("health"), shop);
    days().iter().for_each(|d| kept_days.keep(d).unwrap());
    give(&kept_days.file, "health/project.jsonl");
    LastCheck::of(&dir.join("dependencies"), shop)
        .keep(&dependencies(), &Whole::default(), &findings(), AT)
        .unwrap();
    let id = format!("{:016x}.json", fnv(SHOP.as_bytes()));
    give(
        &dir.join("dependencies").join(id),
        "dependencies/project.json",
    );

    let provider = embeddings();
    let vectors = dir.join("vectors.json");
    assert_eq!(sent(&provider, &vectors), 1);
    let text = std::fs::read_to_string(&vectors).unwrap();
    let text = text.replace(&mark(&provider.endpoint), &mark(ASKED));
    std::fs::write(&vectors, text).unwrap();
    give(&vectors, "embeddings/project.json");

    let mut library = Library::open(&paths.extensions);
    for manifest in MANIFESTS {
        library.install(&package(manifest)).unwrap();
    }
    library.set_enabled("test.off", false).unwrap();
    give(
        &paths.extensions.join("state.toml"),
        "extensions/state.toml",
    );

    let mut door = Door::of_project(&dir, By::Person, None);
    project_memory().save(&mut door, &dir).unwrap();
    give(&memory::path(&dir), "memory.json");
    tours::save(&mut door, &dir, Path::new("welcome.tour"), &tour()).unwrap();
    assert_eq!(door.close().files.len(), 2);
    give(&dir.join("welcome.tour"), "welcome.tour");

    let file = shop.join("src/café.rs");
    vyron_filesystem::history::record_at(&paths.history, &file, VERSION, SAVED).unwrap();
    let folder = vyron_filesystem::history::folder(&paths.history, &file);
    give(&folder.join("path"), "history/path");
    give(
        &folder.join("1766500000000.txt"),
        "history/1766500000000.txt",
    );

    // A project of a folder of this computer: its address is made that of
    // the demonstration.
    let bare = dir.join("shop.git");
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=Nora Petit",
                "-c",
                "user.email=nora@example.com",
            ])
            .args(["-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(&dir)
            .status()
            .unwrap();
        assert!(done.success());
    };
    git(&["init", "-q", "work"]);
    std::fs::write(dir.join("work/a.txt"), "a\n").unwrap();
    git(&["-C", "work", "add", "."]);
    git(&["-C", "work", "commit", "-q", "-m", "One"]);
    git(&["clone", "-q", "--bare", "work", "shop.git"]);
    let copy = Copy::open(
        &paths.online,
        &Address::for_tests(&bare),
        "main",
        &Access::Own,
        &mut |_| true,
    )
    .unwrap();
    let text = std::fs::read_to_string(copy.dir().join("online.toml")).unwrap();
    let url = Address::for_tests(&bare).url().to_owned();
    assert!(text.contains(&url), "{text}");
    std::fs::write(
        kept("online.toml"),
        text.replace(&url, "file:///home/nora/shop.git"),
    )
    .unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

/// Wrote `kept/2/`. Never run it again either.
#[test]
#[ignore = "the examples are written once"]
fn write_the_second_examples() {
    let dir = temp("write-since");
    let give = |from: &Path, name: &str| {
        let to = kept_since(name);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(from, to).unwrap();
    };
    let paths = Paths::under(&dir, &dir);
    state_since().save(&paths.state).unwrap();
    give(&paths.state, "state.toml");
    settings_since().save(&paths).unwrap();
    give(&paths.settings, "config.toml");
    let mut asked = Launches::beside(&paths.state);
    for launch in launches().iter().rev() {
        asked.keep(launch).unwrap();
    }
    give(&dir.join("debug.json"), "debug.json");

    // A file the agent changed. The project is that of the demonstration.
    let shop = dir.join("shop");
    std::fs::create_dir_all(shop.join("src")).unwrap();
    let file = shop.join("src/café.rs");
    std::fs::write(&file, VERSION).unwrap();
    let store = dir.join("copies");
    let keeper = Keeper::new(store.clone(), &shop, "Ajoute un prix");
    let copied = keeper
        .before(&file, "src/café.rs", Doing::Change, false)
        .unwrap();
    std::fs::write(&file, TEXT).unwrap();
    keeper.did(Some(copied), "src/café.rs", Some(TEXT.as_bytes()));
    keeper.rest();
    let inside = |folder: &Path| {
        let found = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap());
        found.map(|e| e.path()).find(|p| p.is_dir()).unwrap()
    };
    let task = inside(&inside(&store));
    let text = std::fs::read_to_string(task.join("run.json")).unwrap();
    let here = shop.to_str().unwrap();
    assert!(text.contains(here), "{text}");
    std::fs::write(task.join("run.json"), text.replace(here, SHOP)).unwrap();
    for name in ["run.json", "entries.jsonl", "1"] {
        give(&task.join(name), &format!("agent-copies/{name}"));
    }

    // A project brought up to date, then one with some folders only.
    let bare = dir.join("shop.git");
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=Nora Petit",
                "-c",
                "user.email=nora@example.com",
            ])
            .args(["-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(&dir)
            .status()
            .unwrap();
        assert!(done.success());
    };
    git(&["init", "-q", "work"]);
    for name in ["a.txt", "app/b.txt", "docs/c.txt"] {
        let file = dir.join("work").join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "a\n").unwrap();
    }
    git(&["-C", "work", "add", "."]);
    git(&["-C", "work", "commit", "-q", "-m", "One"]);
    git(&["clone", "-q", "--bare", "work", "shop.git"]);
    git(&["-C", "shop.git", "config", "uploadpack.allowFilter", "true"]);
    let address = Address::for_tests(&bare);
    let give = |copy: &Copy, name: &str| {
        let text = std::fs::read_to_string(copy.dir().join("online.toml")).unwrap();
        assert!(text.contains(address.url()), "{text}");
        let text = text.replace(address.url(), "file:///home/nora/shop.git");
        std::fs::write(kept_since(name), text).unwrap();
    };
    let own = Access::Own;
    let mut copy = Copy::open(&paths.online, &address, "main", &own, &mut |_| true).unwrap();
    std::fs::write(dir.join("work/a.txt"), "b\n").unwrap();
    git(&["-C", "work", "commit", "-q", "-am", "Two"]);
    git(&["-C", "work", "push", "-q", "../shop.git", "main"]);
    let Look::New(incoming) = copy.look(None, &own, &mut |_| true).unwrap() else {
        panic!("nothing new");
    };
    let sides = Sides {
        mine: "mine".into(),
        before: "before".into(),
        online: "online".into(),
    };
    copy.take(incoming, &sides, &mut |_| true).unwrap();
    give(&copy, "online-2.toml");
    let light = dir.join("light");
    let folders = [path("app")];
    let copy = Copy::open_light(&light, &address, "main", &folders, &own, &mut |_| true);
    give(&copy.unwrap(), "online-3.toml");
    let _ = std::fs::remove_dir_all(dir);
}

/// Wrote `kept/4/`. Never run it again either.
#[test]
#[ignore = "the examples are written once"]
fn write_the_fourth_examples() {
    let dir = temp("write-who");
    let file = Path::new(SHOP).join("src/café.rs");
    record_at(&dir, &file, "saved", SAVED).unwrap();
    std::fs::create_dir_all(kept_who("history")).unwrap();
    for (text, origin) in WRITTEN {
        record(&dir, &file, text, origin).unwrap();
        let last = versions(&dir, &file).pop().unwrap().file;
        let name = last.file_name().unwrap().to_str().unwrap();
        let (_, mark) = name.split_once('.').unwrap();
        let to = kept_who(&format!("history/{}.{mark}", SAVED + 1));
        std::fs::copy(&last, to).unwrap();
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// None is there without a test that reads it, here or in the module that
/// writes it, and none is gone.
#[test]
fn every_example_is_there() {
    fn walk(dir: &Path, under: &str, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = format!("{under}{}", entry.file_name().to_string_lossy());
            if entry.path().is_dir() {
                walk(&entry.path(), &format!("{name}/"), out);
            } else {
                out.push(name);
            }
        }
    }
    let mut names = Vec::new();
    walk(&kept(""), "", &mut names);
    names.sort();
    assert_eq!(
        names,
        [
            "config.toml",
            "dependencies/project.json",
            "dictionary.txt",
            "embeddings/project.json",
            "extensions/state.toml",
            "health/project.jsonl",
            "history/1766500000000.txt",
            "history/path",
            "journal/2026-12.jsonl",
            "keys.toml",
            "memory.json",
            "online.toml",
            "refused.json",
            "state-first.toml",
            "state.toml",
            "test-radar/project.jsonl",
            "unsaved.json",
            "welcome.tour",
        ]
    );
    names.clear();
    walk(&kept_since(""), "", &mut names);
    names.sort();
    assert_eq!(
        names,
        [
            "agent-copies/1",
            "agent-copies/entries.jsonl",
            "agent-copies/run.json",
            "config.toml",
            "debug.json",
            "online-2.toml",
            "online-3.toml",
            "state.toml",
        ]
    );
    names.clear();
    walk(&kept_last(""), "", &mut names);
    assert_eq!(names, ["projects.json"]);
    names.clear();
    walk(&kept_who(""), "", &mut names);
    names.sort();
    assert_eq!(
        names,
        [
            "history/1766500000001.agent.txt",
            "history/1766500000001.before.txt",
            "history/1766500000001.tool.txt",
        ]
    );
    let mut names = Vec::new();
    walk(&kept_ends(""), "", &mut names);
    assert_eq!(names, ["journal/2026-12.jsonl"]);
}

/// A file that went through a tool of Windows, or a synchronised folder: the
/// tests of the files of text, once more.
#[test]
fn the_examples_are_read_with_the_ends_of_lines_of_windows() {
    WINDOWS.set(true);
    the_folders_and_the_tabs();
    the_settings();
    the_keys();
    the_journal();
    the_runs_of_the_tests();
    the_health_of_the_project();
    the_check_of_the_dependencies();
    the_extensions();
    the_memory_of_the_project();
    a_tour_of_the_code();
    an_online_project();
    the_programs_debugged();
    what_the_agent_changed();
    the_projects();
    WINDOWS.set(false);
}

#[test]
fn the_folders_and_the_tabs() {
    let dir = temp("state");
    let file = dir.join("state.toml");
    put("state.toml", &file);
    assert_eq!(State::load(&file), state());
    put_from(&kept_since("state.toml"), &file);
    assert_eq!(State::load(&file), state_since());
    put("state-first.toml", &file);
    let mut first = State::load(&file);
    assert_eq!(first, first_state());
    assert!(first.trust_known_folders(), "they were trusted before");
    assert!(first.trusts(Path::new(SHOP)));
    let _ = std::fs::remove_dir_all(dir);
}

/// With nothing it does not know, the file is as it was but for its version.
#[test]
fn the_folders_and_the_tabs_are_written_as_before() {
    let dir = temp("state-written");
    let file = dir.join("state.toml");
    let example = std::fs::read_to_string(kept_since("state.toml")).unwrap();
    let (first, rest) = example.split_once('\n').unwrap();
    let wanted = format!("{first}\nversion = 1\n{rest}");
    state_since().save(&file).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), wanted);
    // Read and written again, by both ways.
    let mut back = State::load(&file);
    back.save_but_git(&file).unwrap();
    back.change_git(&file, |_| {}).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), wanted);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_settings() {
    let dir = temp("settings");
    let paths = Paths::under(&dir, &dir);
    put("config.toml", &paths.settings);
    let loaded = Settings::load(&paths, None);
    assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
    assert_eq!(loaded.settings, settings());
    put_from(&kept_since("config.toml"), &paths.settings);
    let loaded = Settings::load(&paths, None);
    assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
    assert_eq!(loaded.settings, settings_since());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_keys() {
    let dir = temp("keys");
    let file = dir.join("keys.toml");
    put("keys.toml", &file);
    let key = Keys::load(&file).get("openai");
    assert_eq!(key.as_deref(), Some("words, not a key"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_dictionary() {
    let words = std::fs::read_to_string(kept("dictionary.txt")).unwrap();
    let words: Vec<&str> = words.lines().collect();
    assert_eq!(words, ["Vyron", "précâblé", "l'hacienda"]);
}

#[test]
fn the_journal() {
    let dir = temp("journal");
    put("journal/2026-12.jsonl", &dir.join("2026-12.jsonl"));
    assert_eq!(Journal::new(&dir).read(AT - 60, AT + 600), events());
    let _ = std::fs::remove_dir_all(dir);
}

/// The tasks run by a VYRON that writes how they ended.
fn tasks_ended() -> Vec<Event> {
    let line = |after, kind, run: &str, end| Event {
        at: AT + after,
        run: run.into(),
        end,
        ..Event::now(kind, SHOP, "", "cargo test")
    };
    let failed = End {
        how: How::Failed,
        code: Some(101),
        took: 2400,
    };
    let (one, two) = (
        "0f1e2d3c4b5a69788796a5b4c3d2e1f0",
        "f0e1d2c3b4a5968778695a4b3c2d1e0f",
    );
    vec![
        line(0, journal::Kind::Task, one, None),
        line(2, journal::Kind::Ended, one, Some(failed)),
        line(60, journal::Kind::Task, two, None),
    ]
}

/// Wrote `kept/5/`. Never run it again either.
#[test]
#[ignore = "the examples are written once"]
fn write_the_journal_with_its_ends() {
    let journal = Journal::new(kept_ends("journal"));
    tasks_ended()
        .iter()
        .for_each(|e| journal.append(e).unwrap());
}

#[test]
fn the_journal_with_its_ends() {
    let dir = temp("journal-ends");
    put_from(
        &kept_ends("journal/2026-12.jsonl"),
        &dir.join("2026-12.jsonl"),
    );
    let read = Journal::new(&dir).read(AT - 60, AT + 600);
    assert_eq!(read, tasks_ended());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_runs_of_the_tests() {
    let dir = temp("tests");
    let history = History::of(&dir, Path::new(SHOP));
    put("test-radar/project.jsonl", &history.file);
    assert_eq!(history.read().unwrap(), runs());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_health_of_the_project() {
    let dir = temp("health");
    let kept_days = Days::of(&dir, Path::new(SHOP));
    put("health/project.jsonl", &kept_days.file);
    assert_eq!(kept_days.read().unwrap(), days());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_check_of_the_dependencies() {
    let dir = temp("dependencies");
    let name = format!("{:016x}.json", fnv(SHOP.as_bytes()));
    put("dependencies/project.json", &dir.join(name));
    let read =
        LastCheck::of(&dir, Path::new(SHOP)).read(&dependencies(), &Whole::default(), AT + 60);
    assert_eq!(read, Some((findings(), AT)));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_vectors_of_the_code() {
    let dir = temp("vectors");
    let provider = embeddings();
    // The address of the model is in the file: that of this test is another.
    let text = std::fs::read_to_string(kept("embeddings/project.json")).unwrap();
    assert!(text.contains(&mark(ASKED)), "{text}");
    let file = dir.join("vectors.json");
    std::fs::write(&file, text.replace(&mark(ASKED), &mark(&provider.endpoint))).unwrap();
    assert_eq!(sent(&provider, &file), 0, "they are not asked again");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_extensions() {
    let dir = temp("extensions");
    for (manifest, id) in MANIFESTS.iter().zip(["test.on", "test.off"]) {
        let folder = dir.join(id);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("extension.toml"), manifest).unwrap();
        std::fs::write(folder.join("extension.wasm"), MODULE).unwrap();
    }
    put("extensions/state.toml", &dir.join("state.toml"));
    let library = Library::open(&dir);
    let on = library.get("test.on").unwrap();
    assert!(on.enabled && !on.modified);
    let off = library.get("test.off").unwrap();
    assert!(!off.enabled && !off.modified);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_memory_of_the_project() {
    let dir = temp("memory");
    put("memory.json", &memory::path(&dir));
    assert_eq!(Memory::load(&dir), Ok(project_memory()));
    // It is in the Git of the project: written again, not a byte changes.
    let mut door = Door::of_project(&dir, By::Person, None);
    let memory = Memory::load(&dir).unwrap();
    memory.save(&mut door, &dir).unwrap();
    assert_eq!(door.close().files.len(), 1);
    let written = std::fs::read(memory::path(&dir)).unwrap();
    assert!(written == std::fs::read(kept("memory.json")).unwrap());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_tour_of_the_code() {
    let dir = temp("tour");
    put("welcome.tour", &dir.join(".tours/welcome.tour"));
    let found = tours::load(&dir);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].tour, Ok(tour()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_versions_of_a_file() {
    let dir = temp("history");
    let file = Path::new(SHOP).join("src/café.rs");
    // Windows joins with its own mark: the path kept is a text.
    let file = PathBuf::from(file.to_string_lossy().replace('\\', "/"));
    let folder = vyron_filesystem::history::folder(&dir, &file);
    put("history/path", &folder.join("path"));
    put(
        "history/1766500000000.txt",
        &folder.join("1766500000000.txt"),
    );
    let versions = vyron_filesystem::history::versions(&dir, &file);
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].time, SAVED);
    assert_eq!(versions[0].origin, Origin::Saved);
    assert_eq!(versions[0].text().as_deref(), Some(VERSION));
    // The path kept is that of the file, and not only one that is ignored.
    let other = std::fs::read_to_string(folder.join("path")).unwrap();
    assert_eq!(other, "/home/nora/shop/src/café.rs");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_versions_that_say_who_wrote_them() {
    let dir = temp("who");
    let file = Path::new(SHOP).join("src/café.rs");
    let folder = vyron_filesystem::history::folder(&dir, &file);
    for (text, origin) in WRITTEN {
        let mark = format!("{origin:?}").to_lowercase();
        let name = format!("{}.{mark}.txt", SAVED + 1);
        put_from(&kept_who("history").join(&name), &folder.join(&name));
        let version = versions(&dir, &file).pop().unwrap();
        assert_eq!((version.time, version.origin), (SAVED + 1, origin));
        assert_eq!(version.text().as_deref(), Some(text));
        std::fs::remove_file(version.file).unwrap();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_programs_debugged() {
    let dir = temp("debug");
    put_from(&kept_since("debug.json"), &dir.join("debug.json"));
    let kept = Launches::beside(&dir.join("state.toml"));
    for launch in launches() {
        let read = kept.of(launch.project.as_deref(), &launch.program);
        assert_eq!(read, launch);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_the_agent_changed() {
    let dir = temp("agent-copies");
    let task = dir.join("0123456789abcdef/1766500000000-1-0");
    for name in ["run.json", "entries.jsonl"] {
        put_from(
            &kept_since(&format!("agent-copies/{name}")),
            &task.join(name),
        );
    }
    // The bytes of the file, whatever they are.
    std::fs::copy(kept_since("agent-copies/1"), task.join("1")).unwrap();
    let copies = Copies::new(dir.clone());
    let tasks = copies.tasks();
    assert_eq!(tasks.len(), 1);
    let task = &tasks[0];
    assert_eq!(task.root.as_deref(), Some(Path::new(SHOP)));
    assert_eq!(task.request, "Ajoute un prix");
    assert!(!task.newer && !task.working && task.unread == 0);
    assert_eq!(task.files.len(), 1);
    let file = &task.files[0];
    assert_eq!((file.path.as_str(), file.act), ("src/café.rs", Did::Change));
    assert!(file.done && file.kept);
    assert_eq!(copies.content(&file.id).unwrap(), VERSION.as_bytes());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_online_project() {
    let dir = temp("online");
    let examples = [
        ("one", kept("online.toml")),
        ("two", kept_since("online-2.toml")),
        ("three", kept_since("online-3.toml")),
    ];
    for (name, example) in examples {
        let root = dir.join(name);
        let place = root.join("shop-main");
        put_from(&example, &place.join("online.toml"));
        // What a copy has beside this file: without them it is not offered.
        std::fs::create_dir_all(place.join("shop")).unwrap();
        std::fs::create_dir_all(place.join("vyron-git")).unwrap();
        std::fs::write(place.join("vyron-git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let known = Copy::list(&root);
        assert_eq!(known.len(), 1, "{name}");
        assert_eq!(known[0].folder, place.join("shop"));
        assert_eq!(known[0].address.url(), "file:///home/nora/shop.git");
        assert_eq!(known[0].branch, "main");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_projects() {
    use serde_json::Value;
    use vyron_filesystem::projects::{Asked, REGISTER, Register};
    let dir = temp("projects");
    let file = dir.join(REGISTER);
    put_from(&kept_last("projects.json"), &file);
    let read = |file: &Path| -> Value {
        let text = std::fs::read_to_string(file).unwrap();
        serde_json::from_str(&text).unwrap()
    };
    let before = read(&file);
    let register = Register::beside(&dir.join("state.toml"));
    let answer = register.project_of(&Asked::of(Path::new(SHOP)));
    assert!(answer.trouble.is_none(), "{:?}", answer.trouble);
    let shop = answer.project.unwrap();
    assert_eq!(shop.id.to_string(), "3f1c0a9be27d46508c6d2b417e95fa03");
    assert_eq!(shop.former[0].folder(), Path::new("/home/nora/old shop"));

    // What is kept of a project is named after it: these names stay.
    let id = shop.id;
    let days = Days::of_project(&dir, &shop).file;
    assert_eq!(days, dir.join(format!("{id}.jsonl")));
    let runs = History::of_project(&dir, &shop).file;
    assert_eq!(runs, dir.join(format!("{id}.jsonl")));
    let check = format!("{:?}", LastCheck::of_project(&dir, &shop));
    assert!(check.contains(&format!("{id}.json")), "{check}");
    let vectors = vyron_agent::semantic::file_for(&dir, &shop, &embeddings());
    let vectors = vectors.file_name().unwrap().to_str().unwrap().to_owned();
    assert!(vectors.starts_with(&format!("{id}-")), "{vectors}");

    // Written again, it says the same, but for the day it was opened.
    let mut after = read(&file);
    assert_ne!(after["projects"][0]["seen"], before["projects"][0]["seen"]);
    after["projects"][0]["seen"] = before["projects"][0]["seen"].clone();
    assert_eq!(after, before);
    let _ = std::fs::remove_dir_all(dir);
}
