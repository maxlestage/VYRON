//! What is checked of an extension someone proposes, before a person reads it.

use std::path::{Path, PathBuf};
use vyron_extensions::proposed::{check, folders};
use vyron_extensions::publish::publish;
use vyron_extensions::{Sandbox, signature};

/// A folder of its own, gone at the end.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const MANIFEST: &str = "id = \"nora.words\"\nname = \"Words\"\nversion = \"1.0.0\"\n\
author = \"Nora Petit\"\ndescription = \"Puts words in order.\"\napi = \"1.1\"\nmain = \"main.ry\"\n\
permissions = [\"editor.read\", \"editor.write\"]\n\n[[commands]]\nid = \"order\"\ntitle = \"Order\"\n";
const PROGRAM: &str = "fn run(cx) = lines(cx.selection) |> sort |> join(\"\\n\")\n";
const README: &str = "# Words\n\nPuts the lines of the selection in order, and does nothing else. It needs no other extension.\n";

impl Folder {
    /// A proposal that is ready, and two keys beside it.
    fn new(name: &str) -> Folder {
        let path =
            std::env::temp_dir().join(format!("vyron-proposed-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(path.join("nora.words")).unwrap();
        let here = Folder(path);
        for key in ["nora.key", "else.key"] {
            signature::new_key(&here.0.join(key)).unwrap();
        }
        here.write("extension.toml", MANIFEST);
        here.write("main.ry", PROGRAM);
        here.write("README.md", README);
        here.write("LICENSE", "Do what you want with it.\n");
        here.sign("nora.key");
        here
    }

    fn extension(&self) -> PathBuf {
        self.0.join("nora.words")
    }

    fn catalog(&self) -> PathBuf {
        self.0.join("catalog")
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.extension().join(name), text).unwrap();
    }

    fn sign(&self, key: &str) {
        signature::sign_folder(&self.extension(), &self.0.join(key)).unwrap();
    }

    /// What is wrong with it, and what is left to a person.
    fn seen(&self, catalog: Option<&Path>) -> (Vec<String>, Vec<String>) {
        let report = check(&Sandbox::new(), &self.extension(), catalog);
        assert_eq!(report.is_ready(), report.faults.is_empty());
        (report.faults, report.remarks)
    }

    /// The one thing that is wrong with it.
    fn fault(&self, says: &str) {
        let (faults, _) = self.seen(None);
        let [only] = &faults[..] else {
            panic!("{says}: {faults:?}");
        };
        assert!(only.contains(says), "{says}: {only}");
    }
}

#[test]
fn a_proposal_that_is_ready_says_what_to_look_at() {
    let here = Folder::new("ready");
    let (faults, remarks) = here.seen(None);
    assert_eq!(faults, [""; 0]);
    assert_eq!(remarks, ["it may: editor.read editor.write"]);
}

/// Each thing that keeps a proposal out, one at a time: the others are right.
#[test]
fn what_would_mislead_is_refused() {
    let named = |from: &str, to: &str, says: &str| {
        let here = Folder::new("names");
        here.write("extension.toml", &MANIFEST.replace(from, to));
        here.sign("nora.key");
        here.fault(says);
    };
    named(
        "nora.words",
        "nora.others",
        "its folder is to be named nora.others",
    );
    named(
        "\"Words\"",
        "\"V Y-RON Words\"",
        "would pass for one of its own",
    );
    named("Nora Petit", "Vyron", "would pass for one of its own");
    named("Puts words in order.", " ", "no description");
    named("Puts words", "Puts\u{202e} words", "U+202E");
    named(
        "id = \"order\"",
        "id = \"order\"\n# \u{200b}",
        "extension.toml:12",
    );

    let changed = |name: &str, text: &str, says: &str| {
        let here = Folder::new("files");
        here.write(name, text);
        here.sign("nora.key");
        here.fault(says);
    };
    changed("README.md", "# Words\n", "does not say what it does");
    changed("notes.txt", "mine", "not part of it: notes.txt");
    changed(".env", "KEY=1", "not part of it: .env");
    let program = "fn run(cx) = join([1 / 0] \"\")\n";
    let here = Folder::new("fails");
    here.write("main.ry", program);
    here.sign("nora.key");
    let (faults, remarks) = here.seen(None);
    assert_eq!(faults, [""; 0], "it says why it does nothing");
    assert!(
        remarks[0].contains("its command order did nothing here"),
        "{remarks:?}"
    );

    let here = Folder::new("license");
    std::fs::remove_file(here.extension().join("LICENSE")).unwrap();
    here.fault("no LICENSE");
    let here = Folder::new("unsigned");
    std::fs::remove_file(here.extension().join("extension.sig")).unwrap();
    here.fault("not signed");
    // Changed after it was signed.
    let here = Folder::new("late");
    here.write("main.ry", &format!("{PROGRAM}# more\n"));
    here.fault("sign it again");
}

/// One that never ends is stopped, and not taken.
#[test]
fn a_command_that_never_ends_is_refused() {
    let here = Folder::new("endless");
    let program = "fn run(cx)\n  n = 0\n  while true do n += 1\n  \"\"\nend\n";
    here.write("main.ry", program);
    here.sign("nora.key");
    here.fault("its command order fails: it worked too long");
}

#[test]
fn it_takes_the_place_of_nobody_in_the_catalog() {
    let here = Folder::new("beside");
    let catalog = here.catalog();
    publish(&Sandbox::new(), &here.extension(), &catalog).unwrap();
    let (faults, remarks) = here.seen(Some(&catalog));
    assert_eq!(faults, [""; 0]);
    assert!(remarks.iter().any(|r| r.contains("already")), "{remarks:?}");

    // The next version, by the same author, then by another.
    here.write("extension.toml", &MANIFEST.replace("1.0.0", "1.1.0"));
    here.sign("nora.key");
    assert_eq!(here.seen(Some(&catalog)).0, [""; 0]);
    here.sign("else.key");
    let (faults, _) = here.seen(Some(&catalog));
    assert!(faults[0].contains("signed with another key"), "{faults:?}");

    // The same name under another id, and one it needs that is not there.
    let to = here.0.join("else.words");
    std::fs::rename(here.extension(), &to).unwrap();
    let manifest = MANIFEST
        .replace("nora.words", "else.words")
        .replace("1.1\"", "1.7\"");
    let manifest = format!("{manifest}\n[needs]\n\"nora.none\" = \">=1.0\"\n");
    std::fs::write(to.join("extension.toml"), manifest).unwrap();
    signature::sign_folder(&to, &here.0.join("else.key")).unwrap();
    let faults = check(&Sandbox::new(), &to, Some(&catalog)).faults;
    assert_eq!(faults.len(), 2, "{faults:?}");
    assert!(faults[0].contains("nora.words is called so already"));
    assert!(faults[1].contains("it needs nora.none"));
}

/// Nobody reads a module: its source is to be found.
#[test]
fn a_module_says_where_its_source_is() {
    let here = Folder::new("module");
    here.write(
        "extension.toml",
        &MANIFEST.replace("main.ry", "extension.wasm"),
    );
    std::fs::remove_file(here.extension().join("main.ry")).unwrap();
    let module = wat::parse_str(
        r#"(module
  (memory (export "memory") 1)
  (func (export "vyron_api") (result i32) (i32.const 65537))
  (func (export "vyron_alloc") (param i32) (result i32) (i32.const 1024))
  (func (export "vyron_run") (param i32 i32) (result i64) (i64.const 0)))"#,
    )
    .unwrap();
    std::fs::write(here.extension().join("extension.wasm"), module).unwrap();
    here.sign("nora.key");
    here.fault("no https:// link to its source");
    let readme = format!("{README}\nSource: <https://example.com/nora/words>.\n");
    here.write("README.md", &readme);
    here.sign("nora.key");
    let (faults, remarks) = here.seen(None);
    assert_eq!(faults, [""; 0]);
    assert!(
        remarks[0].contains("(https://example.com/nora/words)"),
        "{remarks:?}"
    );
}

/// Each proposal of the repository, at every push and every pull request.
#[test]
fn what_is_proposed_here_is_ready() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sandbox = Sandbox::new();
    let catalog = root.join("site/public/catalog");
    for folder in folders(&root.join("extensions/community")).unwrap() {
        let report = check(&sandbox, &folder, Some(&catalog));
        for remark in &report.remarks {
            println!("{}: {remark}", folder.display());
        }
        assert!(
            report.is_ready(),
            "{}: {:#?}",
            folder.display(),
            report.faults
        );
    }
}
