//! What an extension needs of the others: said before it is installed, and
//! when one of them leaves.

use std::path::{Path, PathBuf};
use vyron_extensions::{
    Category, InstallError, Library, Manifest, ManifestError, Package, Sandbox, Unmet,
};

/// A folder of its own for a test, empty.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-needs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The manifest of an extension that needs these.
fn manifest(id: &str, version: &str, needs: &[(&str, &str)]) -> String {
    let needs = needs
        .iter()
        .map(|(id, wants)| format!("\"{id}\" = \"{wants}\"\n"));
    format!(
        "id = \"{id}\"\nname = \"{id}\"\nversion = \"{version}\"\napi = \"1.7\"\n\
         main = \"main.ry\"\npermissions = [\"notify\"]\n\n\
         [[commands]]\nid = \"go\"\ntitle = \"Go\"\n\n[needs]\n{}",
        needs.collect::<String>()
    )
}

fn package(dir: &Path, id: &str, version: &str, needs: &[(&str, &str)]) -> Package {
    let source = dir.join("source");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(source.join("extension.toml"), manifest(id, version, needs)).unwrap();
    std::fs::write(source.join("main.ry"), "fn run(cx) = {notify: \"ok\"}\n").unwrap();
    Package::from_folder(&Sandbox::new(), &source).unwrap()
}

fn wants(text: &str) -> semver::VersionReq {
    semver::VersionReq::parse(text).unwrap()
}

#[test]
fn what_is_missing_too_old_or_off_is_said_before_and_nothing_is_installed() {
    let dir = folder("missing");
    let mut library = Library::open(&dir.join("extensions"));
    let book = package(&dir, "nora.book", "1.0.0", &[("nora.lists", ">=1.2")]);
    let missing = |library: &mut Library| match library.install(&book) {
        Err(InstallError::Needs(list)) => list,
        other => panic!("{other:?}"),
    };
    let absent = Unmet::Absent {
        id: "nora.lists".into(),
        wants: wants(">=1.2"),
    };
    assert_eq!(missing(&mut library), [absent]);
    assert!(library.list.is_empty() && !dir.join("extensions/nora.book").exists());

    library
        .install(&package(&dir, "nora.lists", "1.1.0", &[]))
        .unwrap();
    let old = Unmet::Version {
        id: "nora.lists".into(),
        wants: wants(">=1.2"),
        has: semver::Version::new(1, 1, 0),
    };
    assert_eq!(missing(&mut library), [old]);

    library
        .install(&package(&dir, "nora.lists", "1.2.0", &[]))
        .unwrap();
    library.set_enabled("nora.lists", false).unwrap();
    let off = Unmet::Off {
        id: "nora.lists".into(),
    };
    assert_eq!(missing(&mut library), [off]);
    library.set_enabled("nora.lists", true).unwrap();
    library.install(&book).unwrap();

    // Who needs it is known, and says what it misses once it is gone.
    let needed = |library: &Library| -> Vec<String> {
        let by = library.needed_by("nora.lists");
        by.map(|e| e.manifest.id.clone()).collect()
    };
    assert_eq!(needed(&library), ["nora.book"]);
    library.uninstall("nora.lists").unwrap();
    let library = Library::open(&dir.join("extensions"));
    let book = library.get("nora.book").unwrap();
    assert!(book.enabled);
    assert_eq!(library.unmet(&book.manifest, &[]).len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn extensions_that_need_each_other_are_told_by_their_names() {
    let dir = folder("loop");
    let mut library = Library::open(&dir.join("extensions"));
    let one = |version: &str, needs: &[(&str, &str)]| package(&dir, "nora.one", version, needs);
    library.install(&one("1.0.0", &[])).unwrap();
    library
        .install(&package(&dir, "nora.two", "1.0.0", &[("nora.one", "1")]))
        .unwrap();
    library
        .install(&package(&dir, "nora.three", "1.0.0", &[("nora.two", "1")]))
        .unwrap();
    // A new version that closes the circle: the one there stays.
    let round = one("1.1.0", &[("nora.three", "1")]);
    let ids = ["nora.one", "nora.three", "nora.two", "nora.one"];
    let ids: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
    let refused = Err(InstallError::Needs(vec![Unmet::Loop(ids)]));
    assert_eq!(library.install(&round), refused);
    let there = &library.get("nora.one").unwrap().manifest;
    assert_eq!(there.version, semver::Version::new(1, 0, 0));

    // One not installed is known by what a catalog offers: neither can come
    // first, and it is said at once.
    let four = Manifest::parse(&manifest("nora.four", "1.0.0", &[("nora.five", "1")])).unwrap();
    let five = Manifest::parse(&manifest("nora.five", "1.0.0", &[("nora.four", "1")])).unwrap();
    assert!(matches!(
        &library.unmet(&four, &[])[..],
        [Unmet::Absent { .. }]
    ));
    let said = library.unmet(&four, &[&five]);
    assert_eq!(
        said[0].to_string(),
        "they need each other: nora.four → nora.five → nora.four"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn needs_and_a_category_ask_for_the_api_that_has_them() {
    let parse = |text: &str| Manifest::parse(text);
    let good = manifest("nora.book", "1.0.0", &[("nora.lists", ">=1.2")]);
    assert_eq!(parse(&good).unwrap().category(), Category::Engine);
    let old = good.replace("api = \"1.7\"", "api = \"1.6\"");
    assert!(matches!(parse(&old), Err(ManifestError::NoNeeds(_))));
    let own = manifest("nora.book", "1.0.0", &[("nora.book", "1")]);
    assert_eq!(parse(&own), Err(ManifestError::BadNeed("nora.book".into())));
    let bad = manifest("nora.book", "1.0.0", &[("../book", "1")]);
    assert_eq!(parse(&bad), Err(ManifestError::BadNeed("../book".into())));
    let versions = manifest("nora.book", "1.0.0", &[("nora.lists", "soon")]);
    assert!(matches!(
        parse(&versions),
        Err(ManifestError::Unreadable(_))
    ));

    // What it says, or else what it may do.
    let plain = manifest("nora.book", "1.0.0", &[]);
    let said = |word: &str| plain.replacen('\n', &format!("\ncategory = \"{word}\"\n"), 1);
    for (word, category) in [
        ("ui", Category::Ui),
        ("engine", Category::Engine),
        ("platform", Category::Platform),
    ] {
        assert_eq!(parse(&said(word)).unwrap().category(), category);
    }
    assert!(parse(&said("games")).is_err());
    let shows = plain.replace("[\"notify\"]", "[\"panel\"]\npanel = \"go\"");
    assert_eq!(parse(&shows).unwrap().category(), Category::Ui);
    let talks = plain.replace("[\"notify\"]", "[\"service\"]")
        + "\n[service]\naddress = \"https://example.com/\"\n";
    assert_eq!(parse(&talks).unwrap().category(), Category::Platform);
}
