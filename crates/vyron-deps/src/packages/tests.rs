use super::*;

struct Folder(PathBuf);

impl Folder {
    fn with(name: &str, files: &[(&str, &str)]) -> Folder {
        let folder =
            std::env::temp_dir().join(format!("vyron-packages-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for (name, text) in files {
            let path = folder.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Folder(folder)
    }

    fn told(&self) -> Vec<Package> {
        packages(&self.0)
    }

    fn names(&self) -> Vec<String> {
        self.told().into_iter().map(|one| one.name).collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_crates_of_a_workspace_come_after_those_they_use() {
    let folder = Folder::with(
        "crates",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"a\", \"z\", \"p\", \"q\"]\n\
                 [workspace.package]\nversion = \"1.6.0\"\npublish = false\n",
            ),
            (
                "a/Cargo.toml",
                "[package]\nname = \"boutique\"\nversion.workspace = true\n\
                 [dependencies]\ncore = { package = \"boutique-coeur\", path = \"../z\" }\n",
            ),
            (
                "z/Cargo.toml",
                "[package]\nname = \"boutique-coeur\"\nversion = \"0.2.0\"\n",
            ),
            (
                "p/Cargo.toml",
                "[package]\nname = \"outils\"\nversion.workspace = true\npublish.workspace = true\n",
            ),
            (
                "q/Cargo.toml",
                "[package]\nname = \"interne\"\nversion = \"1.6.0\"\npublish = [\"maison\"]\n",
            ),
            ("r/Cargo.toml", "[package]\nname = \"rien\"\npublish = []\n"),
        ],
    );
    let told = folder.told();
    assert_eq!(folder.names(), ["boutique-coeur", "boutique", "interne"]);
    let versions: Vec<_> = told.iter().map(|one| one.version.as_deref()).collect();
    assert_eq!(versions, [Some("0.2.0"), Some("1.6.0"), Some("1.6.0")]);
    assert!(told.iter().all(|one| one.whole == folder.0));
    let places: Vec<_> = told.iter().map(|one| one.place.as_deref()).collect();
    assert_eq!(places, [None, None, Some("maison")]);
}

#[test]
fn a_crate_that_may_go_to_crates_io_goes_there() {
    let one =
        "[package]\nname = \"a\"\nversion = \"1.0.0\"\npublish = [\"maison\", \"crates-io\"]\n";
    let folder = Folder::with("two", &[("Cargo.toml", one)]);
    assert_eq!(folder.told()[0].place, None);
}

#[test]
fn a_private_package_of_npm_is_not_told() {
    let folder = Folder::with(
        "npm",
        &[
            (
                "package.json",
                r#"{"name": "tout", "version": "1.6.0", "private": true}"#,
            ),
            (
                "packages/a/package.json",
                r#"{"name": "@nora/a", "version": "1.6.0", "dependencies": {"@nora/b": "workspace:*"},
                    "publishConfig": {"registry": "https://un.example.com/", "tag": "neuf",
                                      "@nora:registry": "https://npm.example.com/"},
                    "scripts": {"prepublishOnly": "tsc"}}"#,
            ),
            (
                "packages/b/package.json",
                r#"{"name": "@nora/b", "version": "1.6.0", "private": false}"#,
            ),
            ("packages/c/package.json", r#"{"name": "sans-version"}"#),
        ],
    );
    assert_eq!(folder.names(), ["@nora/b", "@nora/a"]);
    let [b, a] = &folder.told()[..] else {
        panic!("two packages");
    };
    assert_eq!(a.place.as_deref(), Some("https://npm.example.com/"));
    assert!(a.prepares && a.tagged);
    assert!(!b.prepares && !b.tagged && b.place.is_none());
}

#[test]
fn a_program_of_python_is_not_a_package() {
    let made = "[build-system]\nrequires = [\"hatchling\"]\n";
    let one = |project: &str| format!("{project}\n{made}");
    let folder = Folder::with(
        "python",
        &[
            (
                "a/pyproject.toml",
                &one("[project]\nname = \"boutique\"\nversion = \"1.6.0\""),
            ),
            (
                "b/pyproject.toml",
                &one("[project]\nname = \"du-tag\"\ndynamic = [\"version\"]"),
            ),
            (
                "c/pyproject.toml",
                "[project]\nname = \"programme\"\nversion = \"1.6.0\"\n",
            ),
            (
                "d/pyproject.toml",
                &one("[project]\nname = \"a-nous\"\nversion = \"1.6.0\"\n\
                     classifiers = [\"Private :: Do Not Upload\"]"),
            ),
            (
                "e/pyproject.toml",
                &one("[tool.poetry]\nname = \"poeme\"\nversion = \"1.6.0\""),
            ),
            (
                "f/pyproject.toml",
                &one("[tool.poetry]\nname = \"muet\"\nversion = \"1.6.0\"\npackage-mode = false"),
            ),
        ],
    );
    assert_eq!(folder.names(), ["boutique", "du-tag", "poeme"]);
    assert_eq!(folder.told()[1].version, None);
    assert_eq!(in_a_file("Du-Tag.x"), "du_tag_x");
}

#[test]
fn two_packages_that_use_each_other_are_both_told() {
    let one = |name: &str, other: &str| {
        format!(
            r#"{{"name": "{name}", "version": "1.0.0", "peerDependencies": {{"{other}": "1"}}}}"#
        )
    };
    let folder = Folder::with(
        "ring",
        &[
            ("x/package.json", &one("x", "y")),
            ("y/package.json", &one("y", "x")),
        ],
    );
    assert_eq!(folder.names(), ["x", "y"]);
}
