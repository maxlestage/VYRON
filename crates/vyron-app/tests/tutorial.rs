//! « Your first extension », in each language, done as it is written: its files
//! are written, its commands are run by the program itself, and what it says
//! they answer is what they answer. From an empty folder to an extension
//! installed from a catalog.
//!
//! The program of a rehearsal of a release is not an editor: it does none of
//! this.

#![cfg(not(feature = "rehearsal"))]

use std::path::{Path, PathBuf};
use std::process::Command;
use vyron_extensions::{Index, Library, Package, Request, Sandbox, Signer};

/// A folder of its own, gone at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path =
            std::env::temp_dir().join(format!("vyron-tutorial-{name}-{}", std::process::id()));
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

/// The blocks of code of a guide: what follows the three signs, and the text.
fn blocks(guide: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    let mut open = false;
    for line in guide.lines() {
        match line.strip_prefix("```") {
            Some(_) if open => open = false,
            Some(said) => {
                found.push((said.to_owned(), String::new()));
                open = true;
            }
            None if open => {
                let (_, text) = found.last_mut().unwrap();
                text.push_str(line);
                text.push('\n');
            }
            None => {}
        }
    }
    found
}

/// Runs a line of the guide in this folder, which is home too: what it says,
/// the messages first.
fn run(here: &Path, line: &str) -> String {
    let args = line
        .strip_prefix("vyron ")
        .unwrap_or_else(|| panic!("only vyron is run by the guide: {line}"));
    let home = format!("{}/", here.display());
    let out = Command::new(env!("CARGO_BIN_EXE_vyron"))
        .args(args.split(' ').map(|one| one.replace("~/", &home)))
        .current_dir(here)
        .output()
        .unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap().replace("\r\n", "\n");
    let (said, beside) = (text(out.stdout), text(out.stderr));
    assert!(out.status.success(), "{line}: {beside}");
    beside + &said
}

/// Follows a guide to its end, and gives the folders it says: that of the
/// extension, and that of the catalog.
fn follow(here: &Path, guide: &str) -> (PathBuf, PathBuf) {
    let (mut last, mut lines, mut answers) = (String::new(), Vec::new(), 0);
    for (said, text) in blocks(guide) {
        match said.split_once(' ') {
            None if said == "sh" => {
                for line in text.lines() {
                    last = run(here, line);
                    lines.push(line.to_owned());
                }
            }
            None if said == "text" => {
                assert_eq!(last.trim_end(), text.trim_end(), "after {:?}", lines.last());
                answers += 1;
            }
            Some((_, path)) => std::fs::write(here.join(path), text).unwrap(),
            None => panic!("what to do with a block {said:?}?"),
        }
    }
    // It does all it is there for.
    for step in ["new", "build", "try", "sign", "publish"] {
        let step = format!("vyron --{step}-extension ");
        assert!(lines.iter().any(|line| line.starts_with(&step)), "{step}");
    }
    assert!(answers >= 2);
    let words: Vec<&str> = lines.last().unwrap().split(' ').collect();
    assert_eq!(words[1], "--publish-extension");
    (here.join(words[2]), here.join(words[3]))
}

/// What the command `order` answers once the extension is installed.
fn installed(package: &Package, library: &Path, sandbox: &Sandbox) -> String {
    let mut library = Library::open(library);
    library.install(package).expect("installed");
    let one = library.get(&package.manifest.id).expect("there");
    let request = Request {
        command: "order".into(),
        selection: Some("milk\nbread".into()),
        ..Request::default()
    };
    let out = one.runner(sandbox).run(None, request).expect("it ran");
    out.reply.replace_selection.unwrap_or_default()
}

fn the_guide_works(language: &str) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/guides");
    let guide = root.join(language).join("first-extension.md");
    let guide = std::fs::read_to_string(guide).unwrap();
    let here = Folder::new(language);
    let (extension, catalog) = follow(&here.0, &guide);
    let sandbox = Sandbox::new();

    // « Install from a folder ».
    let package = Package::from_folder(&sandbox, &extension).expect("an extension");
    assert!(matches!(package.signer, Signer::Author(_)));
    let answer = installed(&package, &here.0.join("one"), &sandbox);
    assert_eq!(answer, "bread\nmilk");

    // « Online », with the catalog on a website.
    let site = "https://nora.example.com/extensions/";
    let get = |url: &str, _: usize| {
        let path = url.strip_prefix(site).ok_or("elsewhere")?;
        std::fs::read(catalog.join(path)).map_err(|e| e.to_string())
    };
    let address = format!("{site}index.json");
    let index = Index::fetch(&address, &get).expect("a catalog");
    let [entry] = &index.extensions[..] else {
        panic!("one extension: {index:?}");
    };
    assert_eq!(entry.author, "Nora Petit");
    let online = entry
        .download(&sandbox, &address, &get)
        .expect("it is there");
    assert_eq!(online.signer, package.signer);
    let answer = installed(&online, &here.0.join("two"), &sandbox);
    assert_eq!(answer, "bread\nmilk");
}

#[test]
fn it_works_in_english() {
    the_guide_works("en");
}

#[test]
fn it_works_in_french() {
    the_guide_works("fr");
}

#[test]
fn it_works_in_spanish() {
    the_guide_works("es");
}
