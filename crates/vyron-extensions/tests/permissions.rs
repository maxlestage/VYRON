//! Each permission tried by an extension that does not have it: refused, and
//! counted. Then what one that has them did with each.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use vyron_extensions::service::{Answer, Ready, Trouble};
use vyron_extensions::{
    Library, Moment, Package, Permission, Reach, Reply, Request, RunError, Runner, Sandbox, Talk,
    Use, Uses,
};

/// A folder of its own for a test, empty, with a project.
fn place(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-rights-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("shop")).unwrap();
    std::fs::write(dir.join("shop/notes.md"), "milk").unwrap();
    std::fs::write(dir.join("shop/.env"), "KEY=1").unwrap();
    dir
}

/// Installs an extension with these permissions, whose commands each try one.
fn install(dir: &Path, version: &str, permissions: &[&str], more: &str) -> Library {
    let folder = dir.join("source");
    std::fs::create_dir_all(&folder).unwrap();
    let manifest = format!(
        "id = \"nora.tries\"\nname = \"Tries\"\nversion = \"{version}\"\napi = \"1.6\"\n\
         main = \"main.ry\"\npermissions = {permissions:?}\n{more}"
    );
    std::fs::write(folder.join("extension.toml"), manifest).unwrap();
    let program = "fn run(cx) = match cx.command\n  \
        \"see\" -> {notify: \"[{cx.selection}{cx.text}{cx.path}]\"}\n  \
        \"write\" -> {replace: \"new\"}\n  \
        \"file\" -> {notify: \"{cx.file(\"notes.txt\") cx.file(\"notes.md\") cx.file(\".env\")}\"}\n  \
        \"keep\" -> {notify: \"{cx.keep(\"name\" \"text\")}\"}\n  \
        \"panel\" -> {panel: {title: \"Tries\" items: []}}\n  \
        \"talk\" -> {notify: \"{cx.get(\"milk?token=1\")}\"}\n  \
        _ -> {notify: \"hello\"}\nend\n";
    // One string for a value of any kind.
    let program = program.replace(
        "cx.file(\"notes.txt\") cx.file(\"notes.md\") cx.file(\".env\")",
        "all(cx)",
    ) + "\nfn all(cx) = [\"notes.txt\" \"notes.md\" \".env\"] |> map(fn(name) = \"{cx.file(name)}\") |> join(\" \")\n";
    std::fs::write(folder.join("main.ry"), program).unwrap();
    let mut library = Library::open(&dir.join("extensions"));
    let package = Package::from_folder(&Sandbox::new(), &folder);
    library.install(&package.unwrap()).unwrap();
    library
}

const COMMANDS: &str = "\n[[commands]]\nid = \"go\"\ntitle = \"Go\"\n";

fn run(runner: &Runner, dir: &Path, command: &str) -> Result<Reply, RunError> {
    let request = Request {
        command: command.into(),
        language: "markdown".into(),
        locale: "en".into(),
        selection: Some("milk".into()),
        text: Some("milk".into()),
        path: Some("notes.md".into()),
        ..Request::default()
    };
    runner.run_logged(Some(&dir.join("shop")), request).0
}

/// What it did, as it is read once every runner is done.
fn uses(library: &mut Library) -> Uses {
    library.look_at_kept("nora.tries");
    library.get("nora.tries").unwrap().used.clone()
}

#[test]
fn a_permission_it_does_not_have_is_refused() {
    let dir = place("none");
    let mut library = install(&dir, "1.0.0", &[], COMMANDS);
    // The message a command answers is the only thing to read: `notify` is
    // granted for the attempts of the others.
    let mut speaking = install(&place("notify"), "1.0.0", &["notify"], COMMANDS);
    let silent = library.get("nora.tries").unwrap().runner(&library.sandbox);
    let speaks = (speaking.get("nora.tries").unwrap()).runner(&speaking.sandbox);
    // What the program says, or why VYRON stopped it.
    let said = |command: &str| match run(&speaks, &dir, command) {
        Ok(reply) => reply.notify.unwrap(),
        Err(why) => why.to_string(),
    };
    for permission in Permission::ALL {
        match permission {
            Permission::EditorRead => assert_eq!(said("see"), "[]"),
            Permission::EditorWrite => {
                let refused = Err(RunError::Refused(permission));
                assert_eq!(run(&silent, &dir, "write"), refused);
            }
            Permission::ProjectRead => {
                let said = said("file");
                assert!(said.contains("no permission project.read"), "{said}");
            }
            Permission::Notify => {
                let refused = Err(RunError::Refused(permission));
                assert_eq!(run(&silent, &dir, "hello"), refused);
            }
            Permission::Storage => {
                let said = said("keep");
                assert!(said.contains("no permission storage"), "{said}");
                assert_eq!(speaking.get("nora.tries").unwrap().kept, 0);
            }
            // They are refused before it is installed: VYRON runs only what
            // the manifest says.
            Permission::OnOpen | Permission::OnSave => {
                let on = match permission {
                    Permission::OnOpen => "open",
                    _ => "save",
                };
                let more = format!("{COMMANDS}on = [\"{on}\"]\n");
                assert!(refused(&more).contains(permission.key()), "{more}");
            }
            Permission::Panel => {
                assert!(run(&silent, &dir, "panel").is_err());
            }
            Permission::Service => {
                let said = said("talk");
                assert!(said.contains("no permission service"), "{said}");
                let more = "\n[service]\naddress = \"https://example.com/\"\n";
                let more = format!("{more}{COMMANDS}");
                assert!(refused(&more).contains(permission.key()), "{more}");
            }
        }
    }
    drop((silent, speaks));
    // What was tried is counted, and nothing was done.
    let (silent, spoke) = (uses(&mut library), uses(&mut speaking));
    let refused = |uses: &Uses, p| uses.of(p).map_or((0, 0), |u| (u.times, u.refused));
    assert_eq!(refused(&silent, Permission::EditorWrite), (0, 1));
    assert_eq!(refused(&silent, Permission::Notify), (0, 1));
    assert_eq!(refused(&silent, Permission::Panel), (0, 1));
    assert_eq!(refused(&spoke, Permission::ProjectRead), (0, 3));
    assert_eq!(refused(&spoke, Permission::Storage), (0, 1));
    assert_eq!(refused(&spoke, Permission::Service), (0, 1));
    assert_eq!(refused(&spoke, Permission::EditorRead), (0, 0));
    assert_eq!((silent.refused(), spoke.refused()), (3, 5));
}

/// Why a manifest without any permission is not one.
fn refused(more: &str) -> String {
    let manifest = format!(
        "id = \"nora.tries\"\nname = \"Tries\"\nversion = \"1.0.0\"\napi = \"1.6\"\n{more}"
    );
    let refused = vyron_extensions::Manifest::parse(&manifest);
    refused.expect_err("no permission").to_string()
}

/// The file of what it did, as the first VYRON that counted wrote it, and what
/// a newer one may add.
const WRITTEN: &str = r#"
since = 1766400000
later = "kept"

[permissions."project.read"]
times = 3
at = 1766500000
last = "src/café.rs"
refused = 1

[permissions."camera"]
times = 9
"#;

#[test]
fn a_count_written_before_goes_on_and_a_damaged_one_starts_again() {
    let dir = place("written");
    let mut library = install(&dir, "1.0.0", &["notify", "project.read"], COMMANDS);
    let file = dir.join("extensions-used/nora.tries/used.toml");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, WRITTEN).unwrap();
    let before = uses(&mut library);
    let read = before.of(Permission::ProjectRead).unwrap();
    assert_eq!((read.times, read.refused, read.at), (3, 1, 1_766_500_000));
    assert_eq!(read.last, "src/café.rs");
    let runner = library.get("nora.tries").unwrap().runner(&library.sandbox);
    run(&runner, &dir, "hello").unwrap();
    drop(runner);
    let after = uses(&mut library);
    assert_eq!(after.since, 1_766_400_000);
    assert_eq!(
        after.of(Permission::ProjectRead),
        before.of(Permission::ProjectRead)
    );
    assert_eq!(after.of(Permission::Notify).unwrap().times, 1);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("camera") && text.contains("later"), "{text}");

    std::fs::write(&file, "times = [").unwrap();
    std::fs::remove_file(file.with_added_extension("previous")).unwrap();
    assert_eq!(uses(&mut library), Uses::default());
    let runner = library.get("nora.tries").unwrap().runner(&library.sandbox);
    run(&runner, &dir, "hello").unwrap();
    drop(runner);
    assert_eq!(uses(&mut library).of(Permission::Notify).unwrap().times, 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A service that answers the same to everything.
struct Same;

impl Reach for Same {
    fn call(&self, _: &Ready, _: Duration) -> Result<Answer, Trouble> {
        Ok(Answer {
            status: "200".into(),
            kind: "text/plain".into(),
            body: "12".into(),
        })
    }
}

#[test]
fn what_it_did_with_each_permission_is_counted_and_goes_with_it() {
    let dir = place("all");
    let all: Vec<&str> = Permission::ALL.iter().map(|p| p.key()).collect();
    let more = format!(
        "panel = \"go\"\n\n[service]\naddress = \"https://stock.example.com/v1/\"\n{COMMANDS}on = [\"open\", \"save\"]\n"
    );
    let mut library = install(&dir, "1.0.0", &all, &more);
    assert_eq!(uses(&mut library), Uses::default());

    let runner = library.get("nora.tries").unwrap().runner(&library.sandbox);
    let talk = Talk {
        key: None,
        reach: Arc::new(Same),
    };
    let asked = runner.clone().talking(talk);
    for command in ["see", "write", "file", "keep", "panel", "talk"] {
        run(&asked, &dir, command).unwrap();
    }
    // Nothing leaves when it runs by itself, and it is said.
    run(&runner.clone().alone(Moment::Save), &dir, "talk").unwrap();
    // A step of a workflow writes nothing of what it answers.
    run(&runner.clone().looking(), &dir, "write").unwrap();
    drop((asked, runner));

    let used = uses(&mut library);
    assert!(used.since > 0);
    let of = |permission| {
        let Use {
            times,
            last,
            refused,
            at,
        } = used.of(permission).cloned().unwrap_or_default();
        assert_eq!(at > 0, times > 0);
        (times, last, refused)
    };
    let one = |last: &str| (1, last.to_owned(), 0);
    assert_eq!(of(Permission::EditorRead), (8, "notes.md".into(), 0));
    assert_eq!(of(Permission::EditorWrite), one("notes.md"));
    // `notes.txt` is not there, `.env` is not given to one that talks.
    assert_eq!(of(Permission::ProjectRead), (1, "notes.md".into(), 1));
    assert_eq!(of(Permission::Notify), (5, String::new(), 0));
    assert_eq!(of(Permission::Storage), one(""));
    assert_eq!(of(Permission::OnOpen), (0, String::new(), 0));
    assert_eq!(of(Permission::OnSave), one("notes.md"));
    assert_eq!(of(Permission::Panel), one(""));
    // Never what follows `?`.
    let address = "https://stock.example.com/v1/milk";
    assert_eq!(of(Permission::Service), (1, address.into(), 1));

    // An update keeps the count, and what is removed takes it away.
    let mut library = install(&dir, "1.1.0", &all, &more);
    assert_eq!(uses(&mut library), used);
    library.uninstall("nora.tries").unwrap();
    assert!(!dir.join("extensions-used/nora.tries").exists());
    let mut library = install(&dir, "1.1.0", &all, &more);
    assert_eq!(uses(&mut library), Uses::default());
    // Removed while it runs, it leaves nothing behind.
    let runner = library.get("nora.tries").unwrap().runner(&library.sandbox);
    library.uninstall("nora.tries").unwrap();
    run(&runner, &dir, "see").unwrap_err();
    drop(runner);
    assert!(!dir.join("extensions-used/nora.tries").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}
