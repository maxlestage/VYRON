//! The whole way of someone who writes an extension, by the program itself,
//! with what the guides say and nothing else: from no folder to an extension
//! VYRON installs.
//!
//! The program of a rehearsal of a release is not an editor: it does none of
//! this.

#![cfg(not(feature = "rehearsal"))]

use std::path::{Path, PathBuf};
use std::process::Command;
use vyron_extensions::{Library, Package, Request, SIGNATURE, Sandbox, Signer};

/// A folder of its own, gone at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("vyron-author-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }

    /// What VYRON says when it is run here: whether it did it, its answer, and
    /// what it says beside.
    fn vyron(&self, args: &[&str]) -> (bool, String, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_vyron"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap();
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap().replace("\r\n", "\n");
        (out.status.success(), text(out.stdout), text(out.stderr))
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Installs the extension of a folder, and runs a command of it.
fn installed(folder: &Path, library: &Path, command: &str, text: &str) -> (Signer, String) {
    let sandbox = Sandbox::new();
    let package = Package::from_folder(&sandbox, folder).expect("an extension");
    let mut library = Library::open(library);
    library.install(&package).expect("installed");
    let one = library.get(&package.manifest.id).expect("there");
    let request = Request {
        command: command.into(),
        selection: Some(text.into()),
        text: Some(text.into()),
        path: Some("a.txt".into()),
        ..Request::default()
    };
    let out = one.runner(&sandbox).run(None, request).expect("it ran");
    let answer = out.reply.replace_selection.unwrap_or_default();
    (package.signer, answer)
}

#[test]
fn from_nothing_to_an_extension_installed() {
    let here = Folder::new("rythme");
    here.write("names.txt", "nora petit\nada king\n");
    let (done, said, wrong) = here.vyron(&["--new-extension", "my-words"]);
    assert!(done, "{wrong}");
    // What it says to do next is what works.
    for next in ["--build-extension my-words", "--try-extension my-words"] {
        assert!(said.contains(next), "{said}");
    }

    let (done, said, wrong) = here.vyron(&["--build-extension", "my-words"]);
    assert!(done, "{wrong}");
    let expected = "My words 0.1.0 (me.my-words), extension API 1.1: ready";
    assert!(said.starts_with(expected), "{said}");
    assert!(said.contains("not signed"), "{said}");
    assert!(
        said.contains("editor.read") && said.contains("capitals"),
        "{said}"
    );

    let (done, said, _) = here.vyron(&["--try-extension", "my-words"]);
    assert!(
        done && said.ends_with("  count  Count the words\n"),
        "{said}"
    );
    let tried = here.vyron(&["--try-extension", "my-words", "capitals", "names.txt"]);
    assert_eq!(tried, (true, "Nora Petit\nAda King".into(), "".into()));
    let tried = here.vyron(&["--try-extension", "my-words", "count", "names.txt"]);
    assert_eq!(tried, (true, "".into(), "message: 4 words\n".into()));
    // The file is as it was.
    let there = std::fs::read_to_string(here.0.join("names.txt")).unwrap();
    assert_eq!(there, "nora petit\nada king\n");

    // Signed, then changed: it is said, and signed again.
    assert!(here.vyron(&["--new-extension-key", "nora.key"]).0);
    let sign = ["--sign-extension", "my-words", "nora.key"];
    assert!(here.vyron(&sign).0);
    let (_, said, _) = here.vyron(&["--build-extension", "my-words"]);
    assert!(!said.contains("sign"), "{said}");
    let main = here.0.join("my-words/main.ry");
    let program = std::fs::read_to_string(&main).unwrap();
    std::fs::write(&main, program.replace(" words\"", " words here\"")).unwrap();
    let (done, said, _) = here.vyron(&["--build-extension", "my-words"]);
    assert!(done && said.contains("sign it again"), "{said}");
    assert!(here.vyron(&sign).0);

    let (signer, answer) = installed(
        &here.0.join("my-words"),
        &here.0.join("extensions"),
        "capitals",
        "nora petit",
    );
    assert!(matches!(signer, Signer::Author(_)));
    assert_eq!(answer, "Nora Petit");
}

#[test]
fn what_does_not_work_is_said_and_nothing_is_written_over() {
    let here = Folder::new("wrong");
    assert!(here.vyron(&["--new-extension", "words"]).0);
    let (done, _, wrong) = here.vyron(&["--new-extension", "words"]);
    assert!(!done && wrong.contains("is not empty"), "{wrong}");
    let (done, _, wrong) = here.vyron(&["--new-extension", "été"]);
    assert!(
        !done && wrong.contains("cannot name an extension"),
        "{wrong}"
    );
    assert!(!here.0.join("été").exists());

    let (done, said, wrong) = here.vyron(&["--try-extension", "words", "nothing"]);
    assert!(!done && said.is_empty(), "{said}");
    assert!(wrong.contains("no command \"nothing\""), "{wrong}");
    assert!(wrong.contains("capitals"), "{wrong}");

    // An error of the program is said where it is.
    here.write("words/main.ry", "fn run(cx) = nobody(cx)\n");
    for args in [
        &["--build-extension", "words"][..],
        &["--try-extension", "words", "count"],
    ] {
        let (done, _, wrong) = here.vyron(args);
        assert!(!done && wrong.contains("main.ry:1"), "{args:?}: {wrong}");
    }
    let (done, _, wrong) = here.vyron(&["--build-extension", "elsewhere"]);
    assert!(!done && wrong.contains("no extension.toml"), "{wrong}");
}

/// A command that keeps something finds it again in VYRON; tried, it starts
/// from nothing each time and leaves nothing.
#[test]
fn what_is_tried_leaves_nothing() {
    let here = Folder::new("keeps");
    assert!(here.vyron(&["--new-extension", "notes"]).0);
    let manifest = here.0.join("notes/extension.toml");
    let text = std::fs::read_to_string(&manifest).unwrap();
    let text = text
        .replace("api = \"1.1\"", "api = \"1.2\"")
        .replace("\"notify\"]", "\"notify\", \"storage\"]");
    std::fs::write(&manifest, text).unwrap();
    here.write(
        "notes/main.ry",
        "fn run(cx) = match cx.kept(\"seen\")\n  None -> do\n    cx.keep(\"seen\" \"yes\")?\n    {notify: \"first\"}\n  end\n  Some(_) -> {notify: \"again\"}\nend\n",
    );
    for _ in 0..2 {
        let tried = here.vyron(&["--try-extension", "notes", "count"]);
        assert_eq!(tried, (true, "".into(), "message: first\n".into()));
    }
    let mut there: Vec<_> = std::fs::read_dir(here.0.join("notes")).unwrap().collect();
    assert_eq!(there.drain(..).count(), 2);
}

/// The same in Rust, with the SDK of these sources. Needs the target
/// `wasm32-unknown-unknown`: the CI has it.
#[test]
#[ignore = "builds a crate for WebAssembly"]
fn an_extension_in_rust_is_built_and_tried() {
    let here = Folder::new("rust");
    here.write("a.txt", "nora");
    assert!(here.vyron(&["--new-rust-extension", "shout"]).0);
    // What was written is what is built, but for where the SDK is.
    let cargo = here.0.join("shout/Cargo.toml");
    let text = std::fs::read_to_string(&cargo).unwrap();
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vyron-extension-sdk");
    let local = format!("path = {:?}", sdk.canonicalize().unwrap());
    let online = "git = \"https://github.com/maxlestage/VYRON\"";
    assert!(text.contains(online), "{text}");
    std::fs::write(&cargo, text.replace(online, &local)).unwrap();

    let (done, said, wrong) = here.vyron(&["--build-extension", "shout"]);
    assert!(done, "{wrong}");
    assert!(said.contains("extension.wasm"), "{said}");
    let (done, said, wrong) = here.vyron(&["--try-extension", "shout", "upper", "a.txt"]);
    assert!(done, "{wrong}");
    assert_eq!(said, "NORA");
    assert!(!here.0.join("shout").join(SIGNATURE).exists());
    let (_, answer) = installed(&here.0.join("shout"), &here.0.join("e"), "upper", "ada");
    assert_eq!(answer, "ADA");

    // An error of the compiler is said as it says it, and the module there
    // stays.
    here.write("shout/src/lib.rs", "fn run() -> u8 { \"no\" }\n");
    let (done, _, wrong) = here.vyron(&["--build-extension", "shout"]);
    assert!(!done && wrong.contains("mismatched types"), "{wrong}");
    assert!(here.0.join("shout/extension.wasm").exists());
}

/// The same in Go, with the SDK of these sources.
#[test]
#[ignore = "needs Go"]
fn an_extension_in_go_is_built_and_tried() {
    let here = Folder::new("go");
    here.write("a.txt", "nora");
    assert!(here.vyron(&["--new-go-extension", "shout"]).0);
    // What was written is what is built, but for where the SDK is.
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sdk/go/vyron");
    let sdk = sdk.canonicalize().unwrap();
    let name = "github.com/maxlestage/VYRON/sdk/go/vyron";
    let module = std::fs::read_to_string(here.0.join("shout/go.mod")).unwrap();
    let here_too = format!("{module}\nreplace {name} => {}\n", sdk.display());
    here.write("shout/go.mod", &here_too);

    let (done, said, wrong) = here.vyron(&["--build-extension", "shout"]);
    assert!(done, "{wrong}");
    let expected = "Shout 0.1.0 (me.shout), extension API 1.8: ready, extension.wasm";
    assert!(said.starts_with(expected), "{said}");
    let (done, said, wrong) = here.vyron(&["--try-extension", "shout", "upper", "a.txt"]);
    assert!(done, "{wrong}");
    assert_eq!(said, "NORA");
    let (_, answer) = installed(&here.0.join("shout"), &here.0.join("e"), "upper", "ada");
    assert_eq!(answer, "ADA");

    // An error of the compiler is said as it says it.
    here.write(
        "shout/main.go",
        "package main\n\nfunc main() { nobody() }\n",
    );
    let (done, _, wrong) = here.vyron(&["--build-extension", "shout"]);
    assert!(!done && wrong.contains("undefined: nobody"), "{wrong}");
}
