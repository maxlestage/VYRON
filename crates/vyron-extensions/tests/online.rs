//! The catalog online: published with the website, downloaded only when
//! asked for, and installed only if each file is what its index says.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use vyron_extensions::api::MODULE;
use vyron_extensions::online::{File, MOST_FILE, signed};
use vyron_extensions::{
    API, Api, Index, InstallError, Library, OnlineError, Package, Request, Sandbox, catalog,
};

/// Where the catalog is published from.
fn published() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../site/public/catalog")
}

/// The address the tests read the catalog at.
const URL: &str = "https://catalog.example/vyron/index.json";

/// What a server does to a file on the way: by its path.
type Change = dyn Fn(&str, Vec<u8>) -> Vec<u8>;

/// A server of the published catalog, which remembers what it was asked.
struct Server {
    asked: RefCell<Vec<String>>,
    change: Box<Change>,
}

impl Server {
    fn new() -> Server {
        Server::changing(|_, bytes| bytes)
    }

    fn changing(change: impl Fn(&str, Vec<u8>) -> Vec<u8> + 'static) -> Server {
        Server {
            asked: RefCell::new(Vec::new()),
            change: Box::new(change),
        }
    }

    fn get(&self, url: &str, most: usize) -> Result<Vec<u8>, String> {
        self.asked.borrow_mut().push(url.to_owned());
        let path = url
            .strip_prefix("https://catalog.example/vyron/")
            .ok_or_else(|| format!("{url}: no such host"))?;
        let bytes =
            std::fs::read(published().join(path)).map_err(|_| format!("{url}: HTTP 404"))?;
        let bytes = (self.change)(path, bytes);
        // As the real one: never more than one byte past what is allowed.
        Ok(bytes.into_iter().take(most + 1).collect())
    }
}

/// Every extension of `extensions/`: those that come with VYRON, and those
/// only online.
fn every_extension(sandbox: &Sandbox) -> Vec<Package> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions");
    let mut folders: Vec<PathBuf> = std::fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.join("extension.toml").is_file())
        .collect();
    folders.sort();
    folders
        .iter()
        .map(|f| Package::from_folder(sandbox, f).unwrap())
        .collect()
}

/// Those the index published does not have yet: only the owner of its key can
/// sign another one. Empty this once it is published again:
///
///     VYRON_UPDATE_KEY=… cargo run -p vyron-extensions --example online-catalog
const NOT_SIGNED_YET: [&str; 1] = ["vyron.lists"];

/// The files of a folder, by their paths in it.
fn files(folder: &Path) -> Vec<String> {
    let mut list = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let relative = path.strip_prefix(folder).unwrap();
                list.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    list.sort();
    list
}

#[test]
fn the_catalog_published_is_that_of_the_extensions() {
    let sandbox = Sandbox::new();
    let mut packages = every_extension(&sandbox);
    let every = packages.len();
    packages.retain(|p| !NOT_SIGNED_YET.contains(&p.manifest.id.as_str()));
    assert_eq!(packages.len(), every - NOT_SIGNED_YET.len());
    let mut index = Index::of(&packages);
    let extensions = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions");
    let back = std::fs::read_to_string(extensions.join("withdrawn.toml")).unwrap();
    index.withdrawn = vyron_extensions::publish::withdrawn(&back).unwrap();
    for one in &index.withdrawn {
        for language in ["fr", "es"] {
            assert!(one.whys.contains_key(language), "{}: {language}", one.id);
        }
    }
    let written = std::fs::read(published().join("index.json")).unwrap();
    assert_eq!(
        Index::parse(&written),
        Ok(index.clone()),
        "run: cargo run -p vyron-extensions --example online-catalog -- site/public/catalog"
    );
    assert_eq!(String::from_utf8(written).unwrap(), index.to_json());

    // Signed by VYRON, and only as an index.
    let signature = std::fs::read_to_string(published().join("index.json.sig")).unwrap();
    let json = index.to_json();
    assert!(
        vyron_update::verify(
            &signed(json.as_bytes()),
            &signature,
            vyron_update::TRUSTED_KEYS
        ),
        "sign it: VYRON_UPDATE_KEY=… cargo run -p vyron-extensions --example online-catalog"
    );
    assert!(!vyron_update::verify(
        json.as_bytes(),
        &signature,
        vyron_update::TRUSTED_KEYS
    ));

    // Each file is there, as the index says, and nothing else.
    let mut listed = vec!["index.json".to_owned(), "index.json.sig".to_owned()];
    for entry in &index.extensions {
        assert!(entry.runs_here(), "{}", entry.id);
        // Made with the SDK, of the version it writes.
        assert_eq!(entry.api, MODULE);
        for file in [
            Some(&entry.manifest),
            Some(&entry.module),
            entry.readme.as_ref(),
            entry.signature.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            listed.push(file.path.clone());
        }
    }
    listed.sort();
    assert_eq!(files(&published()), listed);

    // More than comes with VYRON: what is only online is the point.
    let bundled: Vec<String> = catalog(&sandbox)
        .into_iter()
        .map(|p| p.unwrap().manifest.id)
        .collect();
    assert!(index.extensions.iter().any(|e| !bundled.contains(&e.id)));
    assert!(
        bundled
            .iter()
            .all(|id| index.extensions.iter().any(|e| &e.id == id)
                || NOT_SIGNED_YET.contains(&id.as_str()))
    );
}

#[test]
fn an_extension_online_is_downloaded_checked_and_runs() {
    let sandbox = Sandbox::new();
    let server = Server::new();
    let get = |url: &str, most: usize| server.get(url, most);
    let index = Index::fetch(URL, &get).unwrap();
    let lorem = index
        .extensions
        .iter()
        .find(|e| e.id == "vyron.lorem")
        .unwrap();
    assert_eq!(lorem.name_in("fr"), "Lorem ipsum");
    assert!(
        lorem
            .description_in("es")
            .starts_with("Escribe un texto de relleno")
    );
    assert_eq!(lorem.semver(), Some(semver::Version::new(1, 0, 0)));

    let package = lorem.download(&sandbox, URL, &get).unwrap();
    assert_eq!(package.manifest.id, "vyron.lorem");
    // Only the index, its signature, and what it lists were asked for:
    // nothing is sent but that.
    assert_eq!(
        *server.asked.borrow(),
        [
            URL,
            "https://catalog.example/vyron/index.json.sig",
            "https://catalog.example/vyron/vyron.lorem/1.0.0/extension.toml",
            "https://catalog.example/vyron/vyron.lorem/1.0.0/extension.wasm",
        ]
    );

    let dir = std::env::temp_dir().join(format!("vyron-online-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut library = Library::open(&dir);
    library.install(&package).unwrap();
    let library = Library::open(&dir);
    let runner = library.get("vyron.lorem").unwrap().runner(&library.sandbox);
    let out = runner
        .run(
            None,
            Request {
                command: "sentence".into(),
                locale: "fr".into(),
                ..Request::default()
            },
        )
        .unwrap();
    assert!(
        out.reply
            .replace_selection
            .unwrap()
            .starts_with("Lorem ipsum dolor sit amet")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn what_is_not_what_the_index_says_is_not_installed() {
    let sandbox = Sandbox::new();
    let module = "vyron.lorem/1.0.0/extension.wasm";
    let lorem = |server: &Server| {
        let get = |url: &str, most: usize| server.get(url, most);
        let index = Index::fetch(URL, &get).unwrap();
        let entry = index
            .extensions
            .into_iter()
            .find(|e| e.id == "vyron.lorem")
            .unwrap();
        entry.download(&sandbox, URL, &get).map(|p| p.manifest.id)
    };

    // One byte changed on the way.
    let changed = Server::changing(move |path, mut bytes| {
        if path == module {
            let last = bytes.len() - 1;
            bytes[last] ^= 1;
        }
        bytes
    });
    assert_eq!(lorem(&changed), Err(OnlineError::Tampered(module.into())));
    // More than it should be.
    let longer = Server::changing(move |path, mut bytes| {
        if path == module {
            bytes.extend_from_slice(b"more");
        }
        bytes
    });
    assert_eq!(lorem(&longer), Err(OnlineError::TooBig(module.into())));
    // Less.
    let shorter = Server::changing(move |path, mut bytes| {
        if path == module {
            bytes.pop();
        }
        bytes
    });
    assert_eq!(lorem(&shorter), Err(OnlineError::Tampered(module.into())));

    // An index that leads elsewhere, or says what cannot be.
    let server = Server::new();
    let get = |url: &str, most: usize| server.get(url, most);
    let index = Index::fetch(URL, &get).unwrap();
    let entry = index
        .extensions
        .iter()
        .find(|e| e.id == "vyron.lorem")
        .unwrap();
    for path in [
        "../../etc/passwd",
        "/etc/passwd",
        "https://elsewhere.example/x.wasm",
    ] {
        let mut outside = entry.clone();
        outside.module.path = path.into();
        assert_eq!(
            outside.download(&sandbox, URL, &get).map(|p| p.manifest.id),
            Err(OnlineError::BadPath(path.into()))
        );
    }
    let mut huge = entry.clone();
    huge.module = File {
        size: MOST_FILE as u64 + 1,
        ..entry.module.clone()
    };
    assert_eq!(
        huge.download(&sandbox, URL, &get).map(|p| p.manifest.id),
        Err(OnlineError::TooBig(module.into()))
    );
    // The files of another extension, as the index says them.
    let case = index
        .extensions
        .iter()
        .find(|e| e.id == "vyron.case")
        .unwrap();
    let mut other = case.clone();
    other.id = "vyron.lorem".into();
    assert_eq!(
        other.download(&sandbox, URL, &get).map(|p| p.manifest.id),
        Err(OnlineError::NotTheOne)
    );
    // Another index, with other fingerprints: refused before anything.
    let forged = Server::changing(|path, bytes| {
        if path == "index.json" {
            String::from_utf8(bytes)
                .unwrap()
                .replacen("\"sha256\": \"", "\"sha256\": \"00", 1)
                .into_bytes()
        } else {
            bytes
        }
    });
    let get_forged = |url: &str, most: usize| forged.get(url, most);
    assert_eq!(Index::fetch(URL, &get_forged), Err(OnlineError::Unsigned));
    assert_eq!(
        forged.asked.borrow().len(),
        2,
        "the index and its signature only"
    );
    // That of VYRON is not read without its signature; a catalog of
    // one's own may have none.
    let unsigned = |url: &str, most: usize| {
        if url.ends_with(".sig") {
            Err(format!("{url}: HTTP 404"))
        } else {
            server.get(url, most)
        }
    };
    let keys = vyron_update::TRUSTED_KEYS;
    assert_eq!(
        Index::fetch_signed(URL, &unsigned, keys, true),
        Err(OnlineError::Unsigned)
    );
    assert!(Index::fetch(URL, &unsigned).is_ok());
    assert!(Index::fetch_signed(URL, &get, keys, true).is_ok());
    // No catalog there.
    let nowhere =
        |url: &str, _: usize| -> Result<Vec<u8>, String> { Err(format!("{url}: no route")) };
    assert_eq!(
        Index::fetch(URL, &nowhere),
        Err(OnlineError::Network(format!("{URL}: no route")))
    );
}

#[test]
fn an_extension_for_another_interface_is_listed_and_refused() {
    let sandbox = Sandbox::new();
    let next = Api {
        major: API.major + 1,
        minor: 0,
    };
    // Its manifest says so: the index says the same.
    let server = Server::changing(move |path, bytes| {
        if path == "vyron.lorem/1.0.0/extension.toml" {
            let text = String::from_utf8(bytes).unwrap();
            text.replace("api = \"1.0\"", &format!("api = \"{next}\""))
                .into_bytes()
        } else {
            bytes
        }
    });
    let get = |url: &str, most: usize| server.get(url, most);
    let index = Index::fetch(URL, &get).unwrap();
    let mut entry = index
        .extensions
        .into_iter()
        .find(|e| e.id == "vyron.lorem")
        .unwrap();
    entry.api = next;
    let text = String::from_utf8(
        get(
            &format!("https://catalog.example/vyron/{}", entry.manifest.path),
            MOST_FILE,
        )
        .unwrap(),
    )
    .unwrap();
    entry.manifest.sha256 = vyron_extensions::library::fingerprint(text.as_bytes());
    entry.manifest.size = text.len() as u64;
    assert!(!entry.runs_here());
    let refused = entry.download(&sandbox, URL, &get).unwrap_err();
    assert!(matches!(
        refused,
        OnlineError::Install(InstallError::Manifest(_))
    ));
    assert!(refused.to_string().ends_with("update VYRON"), "{refused}");
}

/// A catalog of somebody else: its extensions say where they are from, none is
/// of VYRON, and no signature is asked for.
#[test]
fn a_catalog_that_was_added_answers_only_for_itself() {
    let server = Server::new();
    let get = |url: &str, most: usize| server.get(url, most);
    let index = Index::fetch_added(URL, &get).unwrap();
    assert_eq!(*server.asked.borrow(), [URL]);
    assert!(
        index.extensions.is_empty(),
        "all of them have names of VYRON"
    );
    assert!(index.withdrawn.is_empty());

    let renamed = Server::changing(|path, bytes| match path {
        "index.json" => {
            let text = String::from_utf8(bytes).unwrap();
            let text = text.replace("\"vyron.lorem\"", "\"nora.lorem\"");
            text.into_bytes()
        }
        _ => bytes,
    });
    let get = |url: &str, most: usize| renamed.get(url, most);
    let index = Index::fetch_added(URL, &get).unwrap();
    let ids: Vec<&str> = index.extensions.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["nora.lorem"]);
    assert_eq!(index.extensions[0].from.as_deref(), Some(URL));
    assert!(!index.extensions[0].vouched);
    // Where it was read is never written.
    assert!(!index.to_json().contains("https://catalog.example"));
}

/// What came from a catalog has its newer versions from there, unless its
/// author signs them.
#[test]
fn another_catalog_does_not_replace_an_extension_that_nobody_signed() {
    let folder = std::env::temp_dir().join(format!("vyron-from-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/lorem");
    let mut package = Package::from_folder(&Sandbox::new(), &source).unwrap();
    let nora = "https://nora.example/index.json".to_owned();
    package.from = Some(nora.clone());
    Library::open(&folder).install(&package).unwrap();

    // Kept from one launch to the next.
    let library = Library::open(&folder);
    let there = library.get("vyron.lorem").unwrap();
    assert_eq!(there.from.as_deref(), Some(nora.as_str()));
    let mut entry = Index::of(&[package]).extensions.remove(0);
    assert_eq!(entry.from, None);
    assert!(!entry.may_replace(there));
    entry.from = Some("https://other.example/index.json".into());
    assert!(!entry.may_replace(there));
    entry.from = Some(nora);
    assert!(entry.may_replace(there));
    std::fs::remove_dir_all(folder).unwrap();
}
