//! A catalog of one's own: extensions put in a folder, and read as from a
//! website.

use std::path::{Path, PathBuf};
use vyron_extensions::publish::publish;
use vyron_extensions::{Index, Sandbox, signature};

/// A folder of its own, gone at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path =
            std::env::temp_dir().join(format!("vyron-publish-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        let here = Folder(path);
        for key in ["nora.key", "else.key"] {
            signature::new_key(&here.0.join(key)).unwrap();
        }
        here
    }

    /// An extension of this name and version, signed with this key.
    fn extension(&self, name: &str, version: &str, says: &str, key: &str) -> PathBuf {
        let folder = self.0.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let manifest = format!(
            "id = \"nora.{name}\"\nname = \"{name}\"\nversion = \"{version}\"\n\
             author = \"Nora Petit\"\napi = \"1.1\"\nmain = \"main.ry\"\npermissions = [\"notify\"]\n\n\
             [[commands]]\nid = \"go\"\ntitle = \"Go\"\n"
        );
        std::fs::write(folder.join("extension.toml"), manifest).unwrap();
        let program = format!("fn run(cx) = {{notify: \"{says}\"}}\n");
        std::fs::write(folder.join("main.ry"), program).unwrap();
        signature::sign_folder(&folder, &self.0.join(key)).unwrap();
        folder
    }

    fn catalog(&self) -> PathBuf {
        self.0.join("catalog")
    }

    fn publish(&self, extension: &Path) -> Result<(), String> {
        publish(&Sandbox::new(), extension, &self.catalog()).map(|_| ())
    }

    /// What the catalog offers: each id and its version.
    fn offers(&self) -> Vec<String> {
        let bytes = std::fs::read(self.catalog().join("index.json")).unwrap();
        let list = Index::parse(&bytes).unwrap().extensions;
        let one = |e: vyron_extensions::Entry| format!("{} {}", e.id, e.version);
        list.into_iter().map(one).collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn several_extensions_and_their_new_versions() {
    let here = Folder::new("several");
    let words = here.extension("words", "1.0.0", "one", "nora.key");
    here.publish(&words).unwrap();
    // The same once more: nothing changes.
    let before = std::fs::read(here.catalog().join("index.json")).unwrap();
    here.publish(&words).unwrap();
    let after = std::fs::read(here.catalog().join("index.json")).unwrap();
    assert_eq!(before, after);

    here.publish(&here.extension("lists", "0.1.0", "two", "else.key"))
        .unwrap();
    assert_eq!(here.offers(), ["nora.lists 0.1.0", "nora.words 1.0.0"]);
    here.publish(&here.extension("words", "1.1.0", "three", "nora.key"))
        .unwrap();
    assert_eq!(here.offers(), ["nora.lists 0.1.0", "nora.words 1.1.0"]);

    // What it says can be had, each file as it says.
    let catalog = here.catalog();
    let get =
        |path: &str, _: usize| std::fs::read(catalog.join(path)).map_err(|error| error.to_string());
    let index = Index::fetch("./index.json", &get).unwrap();
    for entry in &index.extensions {
        let package = entry
            .download(&Sandbox::new(), "./index.json", &get)
            .unwrap();
        assert_eq!(package.manifest.id, entry.id);
    }
    // Nothing of its own is left beside.
    let mut there: Vec<String> = std::fs::read_dir(&catalog)
        .unwrap()
        .map(|one| one.unwrap().file_name().into_string().unwrap())
        .collect();
    there.sort();
    assert_eq!(there, ["index.json", "nora.lists", "nora.words"]);
}

#[test]
fn what_would_be_refused_is_not_published() {
    let here = Folder::new("refused");
    let words = here.extension("words", "1.0.0", "one", "nora.key");
    here.publish(&words).unwrap();
    let before = std::fs::read(here.catalog().join("index.json")).unwrap();
    let refused = |extension: &Path, why: &str| {
        let said = here.publish(extension).unwrap_err();
        assert!(said.contains(why), "{said}");
        let after = std::fs::read(here.catalog().join("index.json")).unwrap();
        assert_eq!(before, after, "{why}");
    };
    // A version there does not change, nor goes back.
    refused(
        &here.extension("words", "1.0.0", "other", "nora.key"),
        "change its version",
    );
    refused(
        &here.extension("words", "0.9.0", "one", "nora.key"),
        "is older",
    );
    // Nobody else gives the next one.
    refused(
        &here.extension("words", "1.1.0", "one", "else.key"),
        "signed with another key",
    );
    // Changed after its signature, or with none.
    let words = here.extension("words", "1.1.0", "one", "nora.key");
    std::fs::write(words.join("main.ry"), "fn run(cx) = \"\"\n").unwrap();
    refused(&words, "one of them changed");
    std::fs::remove_file(words.join("extension.sig")).unwrap();
    refused(&words, "--sign-extension");
}

#[test]
fn only_a_catalog_is_written_in() {
    let here = Folder::new("only");
    let words = here.extension("words", "1.0.0", "one", "nora.key");
    std::fs::create_dir(here.catalog()).unwrap();
    std::fs::write(here.catalog().join("photo.png"), "mine").unwrap();
    let said = here.publish(&words).unwrap_err();
    assert!(said.contains("is not a catalog"), "{said}");
    assert_eq!(std::fs::read_dir(here.catalog()).unwrap().count(), 1);

    // One that is signed, like that of VYRON, is changed by who has its key.
    std::fs::remove_file(here.catalog().join("photo.png")).unwrap();
    here.publish(&words).unwrap();
    std::fs::write(here.catalog().join("index.json.sig"), "signed").unwrap();
    let said = here.publish(&words).unwrap_err();
    assert!(said.contains("is signed"), "{said}");
}
