use super::*;
use std::io::Write;
use std::sync::atomic::Ordering;

/// A tar of these files, each after the headers that are given with it.
fn tar(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut all = Vec::new();
    let mut one = |name: &str, kind: u8, text: &[u8]| {
        let mut head = [0u8; 512];
        head[..name.len()].copy_from_slice(name.as_bytes());
        head[124..135].copy_from_slice(format!("{:011o}", text.len()).as_bytes());
        head[156] = kind;
        head[257..265].copy_from_slice(b"ustar\x0000");
        all.extend(head);
        all.extend(text);
        all.resize(all.len().next_multiple_of(512), 0);
    };
    one("package/", b'5', b"");
    for (name, text) in files {
        if name.len() < 60 {
            one(name, b'0', text);
        } else {
            let record = format!(" path={name}\n");
            let long = record.len() + 3;
            one("beside", b'x', format!("{long}{record}").as_bytes());
            one("short", b'0', text);
        }
    }
    all.resize(all.len() + 1024, 0);
    all
}

fn packed(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    out.write_all(&tar(files)).unwrap();
    out.finish().unwrap()
}

/// The list that a zip ends with, for files of these names.
fn zipped(files: &[(&str, u32)]) -> Vec<u8> {
    let mut all = b"what they hold".to_vec();
    let from = all.len() as u32;
    for (name, size) in files {
        let mut one = [0u8; 46];
        one[..4].copy_from_slice(b"PK\x01\x02");
        one[24..28].copy_from_slice(&size.to_le_bytes());
        one[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
        one[30..32].copy_from_slice(&3u16.to_le_bytes());
        all.extend(one);
        all.extend(name.as_bytes());
        all.extend(b"abc");
    }
    let size = all.len() as u32 - from;
    let mut end = [0u8; 22];
    end[..4].copy_from_slice(b"PK\x05\x06");
    end[10..12].copy_from_slice(&(files.len() as u16).to_le_bytes());
    end[12..16].copy_from_slice(&size.to_le_bytes());
    end[16..20].copy_from_slice(&from.to_le_bytes());
    all.extend(end);
    all
}

fn read(name: &str, bytes: &[u8]) -> io::Result<Vec<(String, u64)>> {
    let aside = Aside::new("archive")?;
    let path = aside.folder().join(name);
    std::fs::write(&path, bytes)?;
    let mut told = Vec::new();
    archive::read(&path, &mut |name, size, _| {
        told.push((name.to_owned(), size))
    })?;
    Ok(told)
}

#[test]
fn an_archive_says_what_it_holds() {
    let deep = format!("package/{}/page.md", "dossier/".repeat(12));
    let files = [
        ("package/a.js", &b"1"[..]),
        (&deep, b"22"),
        ("package/b", b""),
    ];
    let told = read("a.tgz", &packed(&files)).unwrap();
    let expected = [
        ("package/a.js".into(), 1),
        (deep, 2),
        ("package/b".into(), 0),
    ];
    assert_eq!(told, expected);
    let wheel = [
        ("boutique/__init__.py", 12),
        ("boutique-1.6.0.dist-info/RECORD", 90),
    ];
    let told = read("a.whl", &zipped(&wheel)).unwrap();
    let names: Vec<_> = told.iter().map(|(name, size)| (&**name, *size)).collect();
    assert_eq!(names, wheel.map(|(name, size)| (name, u64::from(size))));
}

#[test]
fn a_broken_archive_is_refused() {
    let good = packed(&[("package/a.js", &[b'a'; 3000])]);
    let whole = tar(&[("package/a.js", &[b'a'; 3000])]);
    let mut cut = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    cut.write_all(&whole[..1600]).unwrap();
    for bytes in [&good[..40], &cut.finish().unwrap(), b"", b"text"] {
        assert!(read("a.tgz", bytes).is_err());
    }
    let mut zip = zipped(&[("a", 1)]);
    assert!(read("a.whl", &zip[20..]).is_err());
    let end = zip.len() - 6;
    zip[end] = 0xff;
    assert!(read("a.whl", &zip).is_err());
    assert!(read("a.whl", b"PK").is_err());
}

#[test]
fn an_archive_of_python_is_of_the_version_or_not() {
    let yes = [
        ("boutique-1.6.0.tar.gz", "Boutique", "1.6.0"),
        ("boutique-1.6.0-py3-none-any.whl", "boutique", "1.6.0"),
        ("ma_boutique-1.6.0b1.tar.gz", "ma.boutique", "1.6.0-beta.1"),
        ("ma-boutique-1.6.0rc0.tar.gz", "ma-boutique", "1.6.0-rc"),
    ];
    for (file, name, version) in yes {
        assert!(is_of(file, name, version), "{file}");
    }
    assert!(!is_of("boutique-1.6.1.tar.gz", "boutique", "1.6.0"));
    assert!(!is_of("autre-1.6.0-py3-none-any.whl", "boutique", "1.6.0"));
}

#[test]
fn an_address_that_holds_a_password_is_not_a_registry() {
    let place = |address| place_of(address);
    assert_eq!(
        place("https://registry.npmjs.org/").unwrap(),
        "registry.npmjs.org"
    );
    assert_eq!(
        place("http://127.0.0.1:4873/a/b").unwrap(),
        "127.0.0.1:4873"
    );
    for wrong in [
        "https://nora:mot@npm.example.com/",
        "https://npm.example.com/$(id)",
        "https://npm.example.com/ --tag",
        "file:///etc",
        "https:///",
        "",
    ] {
        assert_eq!(place(wrong), None, "{wrong}");
    }
}

#[cfg(unix)]
fn ready(registry: Registry, name: &str, version: &str, how: How) -> Ready {
    Ready {
        package: Package {
            registry,
            name: name.into(),
            version: Some(version.into()),
            folder: "/p".into(),
            whole: "/p".into(),
            place: None,
            uses: Default::default(),
            prepares: false,
            tagged: false,
        },
        version: version.into(),
        place: String::new(),
        archives: Vec::new(),
        private: Vec::new(),
        secrets: Vec::new(),
        how,
    }
}

#[cfg(unix)]
#[test]
fn the_crates_of_a_workspace_leave_together() {
    let cargo = || How::Cargo("crates-io".into());
    let npm = || {
        How::Npm(
            "/t/un deux.tgz".into(),
            "--registry=https://a.example.com/".into(),
        )
    };
    let python = |by: Option<&str>| How::Python(vec!["/t/a.whl".into()], by.map(str::to_owned));
    let all = [
        ready(Registry::Crates, "coeur", "1.6.0", cargo()),
        ready(Registry::Crates, "boutique", "1.6.0", cargo()),
        ready(Registry::Npm, "a", "1.6.0", npm()),
        ready(Registry::Npm, "a", "1.6.0-beta.1", npm()),
        ready(Registry::PyPi, "a", "1.6.0", python(None)),
        ready(
            Registry::PyPi,
            "a",
            "1.6.0",
            python(Some(".venv/bin/python")),
        ),
    ];
    assert_eq!(
        commands(&all),
        [
            "cargo publish --registry crates-io --manifest-path /p/Cargo.toml \
             -p \"coeur@1.6.0\" -p \"boutique@1.6.0\"",
            "npm publish \"/t/un deux.tgz\" \"--registry=https://a.example.com/\"",
            "npm publish \"/t/un deux.tgz\" \"--registry=https://a.example.com/\" --tag next",
            "uv publish --publish-url https://upload.pypi.org/legacy/ /t/a.whl",
            ".venv/bin/python -m twine upload --repository-url https://upload.pypi.org/legacy/ \
             /t/a.whl",
        ]
    );
}

/// A project made of these files.
fn project(files: &[(&str, &str)]) -> Aside {
    let project = Aside::new("project").unwrap();
    for (name, text) in files {
        let path = project.folder().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    project
}

fn made(project: &Aside, version: &str) -> Vec<Result<Ready, NotReady>> {
    let root = &real(project.folder());
    let aside = Aside::new("made").unwrap();
    // The archives are not sent in these tests.
    let stop = AtomicBool::new(false);
    of_version(root, version)
        .iter()
        .map(|one| make_ready(one, version, root, &aside, &|| true, &stop))
        .collect()
}

fn names(ready: &Ready) -> Vec<&str> {
    let files = ready.archives.iter().flat_map(|archive| &archive.files);
    files.map(|file| &*file.name).collect()
}

#[test]
fn a_crate_shows_what_would_leave() {
    // Built here, so that this file holds no real-looking token.
    let token = format!("const T: &str = \"ghp_{}\";\n", "A1b2C3d4E5".repeat(4));
    let folder = project(&[
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"a\"]\nresolver = \"3\"\n",
        ),
        (
            "a/Cargo.toml",
            "[package]\nname = \"boutique-coeur\"\nversion = \"1.6.0\"\nedition = \"2024\"\n",
        ),
        ("a/src/lib.rs", &format!("//! Un.\n{token}")),
        ("a/cle.pem", "rien\n"),
        (
            "examples/b/Cargo.toml",
            "[package]\nname = \"b\"\nversion = \"1.6.0\"\n",
        ),
    ]);
    let all = made(&folder, "1.6.0");
    let [Ok(ready)] = &all[..] else {
        panic!("one package: {all:?}");
    };
    assert_eq!(ready.place, "crates.io");
    assert_eq!(ready.archives[0].name, "boutique-coeur-1.6.0.crate");
    let names = names(ready);
    for name in ["cle.pem", "Cargo.toml", "Cargo.toml.orig", "src/lib.rs"] {
        assert!(names.contains(&name), "{names:?}");
    }
    assert!(names.iter().all(|name| !name.contains(' ')), "{names:?}");
    assert_eq!(ready.private, ["cle.pem"]);
    assert_eq!(ready.secrets, [("src/lib.rs".to_owned(), 2)]);
    // Looking leaves nothing in the project.
    assert!(!folder.folder().join("target").exists());
    // Another version has nothing to give.
    assert!(made(&folder, "1.5.0").is_empty());
}

#[test]
fn a_crate_that_cannot_be_packed_says_why() {
    let folder = project(&[(
        "Cargo.toml",
        "[package]\nname = \"boutique\"\nversion = \"1.6.0\"\nedition = \"2024\"\n",
    )]);
    let all = made(&folder, "1.6.0");
    assert!(
        matches!(&all[..], [Err(NotReady::Failed(why))] if why.contains("lib.rs")),
        "{all:?}"
    );
}

#[test]
fn a_package_of_npm_is_sent_as_it_was_shown() {
    if process::which(NPM).is_none() {
        return;
    }
    let folder = project(&[
        (
            "package.json",
            r#"{"name": "@nora/panier", "version": "1.6.0", "main": "fait.js",
                "scripts": {"prepublishOnly": "node fais.js"},
                "publishConfig": {"registry": "http://127.0.0.1:1/npm/"}}"#,
        ),
        ("fais.js", "require('fs').writeFileSync('fait.js', '1')"),
        ("cle.pem", "rien"),
    ]);
    let all = made(&folder, "1.6.0");
    let [Ok(ready)] = &all[..] else {
        panic!("one package: {all:?}");
    };
    assert_eq!(
        names(ready),
        ["cle.pem", "fais.js", "fait.js", "package.json"]
    );
    assert_eq!(ready.private, ["cle.pem"]);
    assert_eq!(ready.place, "127.0.0.1:1");
    let [command] = &commands(std::slice::from_ref(ready))[..] else {
        panic!("one command");
    };
    assert!(command.starts_with("npm publish "), "{command}");
    assert!(command.contains("nora-panier-1.6.0.tgz"), "{command}");
    assert!(
        command.contains("--@nora:registry=http://127.0.0.1:1/npm/"),
        "{command}"
    );
}

#[test]
fn a_package_that_says_another_version_once_made_is_not_ready() {
    if process::which(NPM).is_none() {
        return;
    }
    let change = "const f = require('fs'); const t = f.readFileSync('package.json', 'utf8');\n\
                  f.writeFileSync('package.json', t.replace('1.6.0', '1.6.1'))";
    let folder = project(&[
        (
            "package.json",
            r#"{"name": "panier", "version": "1.6.0", "scripts": {"prepublishOnly": "node x.js"},
                "publishConfig": {"registry": "http://127.0.0.1:1/"}}"#,
        ),
        ("x.js", change),
    ]);
    let all = made(&folder, "1.6.0");
    assert_eq!(all, [Err(NotReady::Other("panier 1.6.1".into()))]);
}

#[test]
fn nothing_starts_once_the_person_stopped() {
    let folder = project(&[(
        "Cargo.toml",
        "[package]\nname = \"boutique\"\nversion = \"1.6.0\"\nedition = \"2024\"\n",
    )]);
    let root = &real(folder.folder());
    let aside = Aside::new("made").unwrap();
    let stop = AtomicBool::new(false);
    stop.store(true, Ordering::Relaxed);
    let package = &of_version(root, "1.6.0")[0];
    let said = make_ready(package, "1.6.0", root, &aside, &|| true, &stop);
    assert_eq!(said, Err(NotReady::Stopped));
}
