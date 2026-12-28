//! Who answers for an extension: signed by its author, by VYRON, by nobody;
//! and that nobody takes the place of another.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use vyron_extensions::online::{CATALOG_URL, signed};
use vyron_extensions::signature::{new_key, sign_folder};
use vyron_extensions::{
    AuthorKey, Change, Index, InstallError, Library, OnlineError, Package, SIGNATURE, Sandbox,
    Signer, catalog,
};

const MODULE: &str = r#"(module
  (memory (export "memory") 1)
  (func (export "vyron_alloc") (param i32) (result i32) (i32.const 1024))
  (func (export "vyron_run") (param i32 i32)))"#;

/// A place for a test: extensions being written, the keys of their authors,
/// and the extensions installed.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let dir = std::env::temp_dir().join(format!("vyron-sig-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Place(dir)
    }

    /// The folder of an extension of Nora, at a version.
    fn written(&self, version: &str) -> PathBuf {
        let folder = self.0.join(format!("sort-{version}"));
        std::fs::create_dir_all(&folder).unwrap();
        let manifest = format!(
            "id = \"nora.sort\"\nname = \"Sort\"\nversion = \"{version}\"\napi = \"1.0\"\nauthor = \"Nora Petit\"\n\n[[commands]]\nid = \"go\"\ntitle = \"Go\"\n"
        );
        std::fs::write(folder.join("extension.toml"), manifest).unwrap();
        let module = wat::parse_str(MODULE).unwrap();
        std::fs::write(folder.join("extension.wasm"), module).unwrap();
        std::fs::write(folder.join("README.md"), "# Sort\n").unwrap();
        folder
    }

    /// The key of an author, made the first time.
    fn key(&self, author: &str) -> PathBuf {
        let path = self.0.join(format!("{author}.key"));
        if !path.exists() {
            new_key(&path).unwrap();
        }
        path
    }

    /// The extension at a version, signed by an author, or by nobody.
    fn made(&self, version: &str, author: Option<&str>) -> Package {
        let folder = self.written(version);
        match author {
            Some(author) => drop(sign_folder(&folder, &self.key(author)).unwrap()),
            None => drop(std::fs::remove_file(folder.join(SIGNATURE))),
        }
        Package::from_folder(&Sandbox::new(), &folder).unwrap()
    }

    fn library(&self) -> Library {
        Library::open(&self.0.join("extensions"))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn author(package: &Package) -> &AuthorKey {
    match &package.signer {
        Signer::Author(key) => key,
        other => panic!("signed by {other:?}"),
    }
}

#[test]
fn an_update_is_from_whoever_made_the_first() {
    let place = Place::new("update");
    let mut library = place.library();
    let first = place.made("1.0.0", Some("nora"));
    assert_eq!(library.install(&first), Ok(Change::Installed));

    // Another one, or nobody, with the same id: refused, and nothing changed.
    for other in [Some("mallory"), None] {
        let theirs = place.made("2.0.0", other);
        let refused = InstallError::Another {
            there: first.signer.clone(),
            new: theirs.signer.clone(),
        };
        assert_eq!(library.may_install(&theirs), Err(refused.clone()));
        assert_eq!(library.install(&theirs), Err(refused.clone()));
        // Nor after VYRON was closed, nor from a window that did not see it.
        assert_eq!(place.library().install(&theirs), Err(refused));
    }
    let there = place.library();
    let there = there.get("nora.sort").unwrap();
    assert_eq!(there.manifest.version.to_string(), "1.0.0");
    assert_eq!(there.signer, first.signer);
    assert!(there.enabled && !there.modified);

    // Hers is not.
    let next = place.made("2.0.0", Some("nora"));
    let from = semver::Version::new(1, 0, 0);
    assert_eq!(library.install(&next), Ok(Change::Updated(from)));

    // Removed, it is forgotten: the name is whose has it next.
    library.uninstall("nora.sort").unwrap();
    let theirs = place.made("2.0.0", Some("mallory"));
    assert_eq!(library.install(&theirs), Ok(Change::Installed));
    assert_ne!(author(&theirs), author(&next));
}

#[test]
fn one_changed_on_the_disk_is_still_whose_it_was() {
    let place = Place::new("changed");
    let mut library = place.library();
    library.install(&place.made("1.0.0", Some("nora"))).unwrap();
    let main = library
        .get("nora.sort")
        .unwrap()
        .folder
        .join("extension.wasm");
    std::fs::write(main, b"something else").unwrap();
    // Even its own `extension.sig` thrown away.
    let folder = library.get("nora.sort").unwrap().folder.clone();
    std::fs::remove_file(folder.join(SIGNATURE)).unwrap();

    let mut library = place.library();
    assert!(library.get("nora.sort").unwrap().modified);
    let theirs = place.made("1.0.0", Some("mallory"));
    let refused = library.install(&theirs);
    assert!(
        matches!(refused, Err(InstallError::Another { .. })),
        "{refused:?}"
    );
    let hers = place.made("1.0.0", Some("nora"));
    assert_eq!(library.install(&hers), Ok(Change::Reinstalled));
}

#[test]
fn one_without_a_signature_may_get_one_and_keeps_it() {
    let place = Place::new("later");
    let mut library = place.library();
    library.install(&place.made("1.0.0", None)).unwrap();
    assert_eq!(library.get("nora.sort").unwrap().signer, Signer::Nobody);
    library.install(&place.made("1.0.1", None)).unwrap();
    library.install(&place.made("1.1.0", Some("nora"))).unwrap();
    let refused = library.install(&place.made("1.2.0", None));
    assert!(
        matches!(refused, Err(InstallError::Another { .. })),
        "{refused:?}"
    );
}

#[test]
fn what_changed_since_it_was_signed_is_refused() {
    let place = Place::new("tampered");
    let folder = place.written("1.0.0");
    sign_folder(&folder, &place.key("nora")).unwrap();
    let sandbox = Sandbox::new();
    assert!(Package::from_folder(&sandbox, &folder).is_ok());
    for (name, more) in [
        ("extension.toml", "permissions = [\"project.read\"]\n"),
        ("README.md", "Ask nora@example.com for the key.\n"),
        ("extension.sig", "more"),
    ] {
        let before = std::fs::read(folder.join(name)).unwrap();
        let after = [more.as_bytes(), &before].concat();
        std::fs::write(folder.join(name), after).unwrap();
        let refused = Package::from_folder(&sandbox, &folder);
        assert!(
            matches!(refused, Err(InstallError::Signature(_))),
            "{name}: {refused:?}"
        );
        std::fs::write(folder.join(name), before).unwrap();
    }
    // One of its files gone.
    std::fs::remove_file(folder.join("README.md")).unwrap();
    let refused = Package::from_folder(&sandbox, &folder);
    assert!(
        matches!(refused, Err(InstallError::Signature(_))),
        "{refused:?}"
    );
    // Its author signs it again.
    sign_folder(&folder, &place.key("nora")).unwrap();
    assert!(Package::from_folder(&sandbox, &folder).is_ok());
}

#[test]
fn a_key_stays_with_its_author() {
    let place = Place::new("key");
    let path = place.key("nora");
    let before = std::fs::read(&path).unwrap();
    // Never over another.
    assert!(new_key(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // Never in what is given away.
    let folder = place.written("1.0.0");
    let refused = new_key(&folder.join("nora.key")).unwrap_err();
    assert!(refused.contains("the folder of an extension"), "{refused}");
    assert!(!folder.join("nora.key").exists());
    // What is not a key is said, and nothing is written.
    let refused = sign_folder(&folder, &folder.join("README.md")).unwrap_err();
    assert!(refused.contains("README.md"), "{refused}");
    assert!(!folder.join(SIGNATURE).exists());
    // The key is not in what it signs.
    sign_folder(&folder, &path).unwrap();
    let text = std::fs::read_to_string(folder.join(SIGNATURE)).unwrap();
    assert!(!text.contains(String::from_utf8(before).unwrap().trim()));
}

#[test]
fn vyron_answers_for_what_comes_with_it() {
    let place = Place::new("vyron");
    let ours = catalog(&Sandbox::new()).remove(0).unwrap();
    assert_eq!((&ours.signer, ours.vouched), (&Signer::Vyron, true));
    let mut library = place.library();
    library.install(&ours).unwrap();
    // One of the same name, from a folder.
    let mut theirs = place.made("9.0.0", Some("mallory"));
    theirs.manifest.id = ours.manifest.id.clone();
    let refused = library.install(&theirs);
    assert!(
        matches!(refused, Err(InstallError::Another { .. })),
        "{refused:?}"
    );

    // One installed by a VYRON that did not keep who answers for it.
    let state = place.0.join("extensions/state.toml");
    let text = std::fs::read_to_string(&state).unwrap();
    let before = text.replace("signer = \"vyron\"\n", "");
    assert_ne!(text, before);
    std::fs::write(&state, &before).unwrap();
    let copy = place.0.join("extensions/state.toml.previous");
    std::fs::write(copy, &before).unwrap();
    let mut library = place.library();
    let there = library.get(&ours.manifest.id).unwrap();
    assert_eq!((&there.signer, there.modified), (&Signer::Vyron, false));
    let refused = library.install(&theirs);
    assert!(
        matches!(refused, Err(InstallError::Another { .. })),
        "{refused:?}"
    );
}

/// A catalog of one extension, as a server gives it.
fn served(package: &Package, url: &str, key: Option<&str>) -> HashMap<String, Vec<u8>> {
    let index = Index::of(std::slice::from_ref(package));
    let entry = &index.extensions[0];
    let folder = url.rsplit_once('/').unwrap().0;
    let mut files = HashMap::new();
    let mut put = |path: &str, bytes: &[u8]| {
        files.insert(format!("{folder}/{path}"), bytes.to_vec());
    };
    put(&entry.manifest.path, package.manifest_text.as_bytes());
    put(&entry.module.path, &package.wasm);
    if let (Some(file), Some(readme)) = (&entry.readme, &package.readme) {
        put(&file.path, readme.as_bytes());
    }
    if let (Some(file), Some(signature)) = (&entry.signature, &package.signature) {
        put(&file.path, signature.as_bytes());
    }
    let json = index.to_json();
    if let Some(key) = key {
        let signature = vyron_update::sign(&signed(json.as_bytes()), key).unwrap();
        put("index.json.sig", signature.as_bytes());
    }
    put("index.json", json.as_bytes());
    files
}

#[test]
fn an_extension_online_says_whose_it_is() {
    let place = Place::new("online");
    let sandbox = Sandbox::new();
    let (private, public) = vyron_update::new_key().unwrap();
    let fetch = |package: &Package, key: Option<&str>| {
        let files = served(package, CATALOG_URL, key);
        let get = |url: &str, _: usize| files.get(url).cloned().ok_or("HTTP 404".to_owned());
        let index = Index::fetch_signed(CATALOG_URL, &get, &[&public], false)?;
        index.extensions[0].download(&sandbox, CATALOG_URL, &get)
    };
    let signed = place.made("1.0.0", Some("nora"));
    let plain = place.made("1.0.0", None);
    let who = |got: Result<Package, OnlineError>| got.map(|p| (p.signer, p.vouched));
    // In the catalog of VYRON: its author still is the one who signed it.
    assert_eq!(
        who(fetch(&signed, Some(&private))),
        Ok((signed.signer.clone(), true))
    );
    assert_eq!(
        who(fetch(&plain, Some(&private))),
        Ok((Signer::Vyron, true))
    );
    // In that of another: VYRON answers for nothing, whatever it says.
    assert_eq!(
        who(fetch(&signed, None)),
        Ok((signed.signer.clone(), false))
    );
    assert_eq!(who(fetch(&plain, None)), Ok((Signer::Nobody, false)));
    let mut json: serde_json::Value =
        serde_json::from_str(&Index::of(std::slice::from_ref(&plain)).to_json()).unwrap();
    json["extensions"][0]["vouched"] = true.into();
    let said = Index::parse(json.to_string().as_bytes()).unwrap();
    assert!(!said.extensions[0].vouched);

    // The signature of another put in its place.
    let mut mixed = signed.clone();
    mixed.manifest_text.push('\n');
    let refused = fetch(&mixed, Some(&private));
    let Err(OnlineError::Install(InstallError::Signature(_))) = refused else {
        panic!("{refused:?}");
    };
}

#[test]
fn the_folder_of_an_author_is_not_given_by_its_path_alone() {
    let place = Place::new("none");
    let missing = Path::new("nowhere/at/all");
    let refused = sign_folder(missing, &place.key("nora")).unwrap_err();
    assert!(refused.contains("extension.toml"), "{refused}");
}
