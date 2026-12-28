use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

/// An archive with these files, as `tar` writes it.
fn tar(files: &[(&str, &str)]) -> Vec<u8> {
    let mut all = Vec::new();
    for (name, text) in files {
        let mut header = [0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[100..107].copy_from_slice(b"0000755");
        header[124..135].copy_from_slice(format!("{:011o}", text.len()).as_bytes());
        header[156] = if name.ends_with('/') { b'5' } else { b'0' };
        header[257..263].copy_from_slice(b"ustar\0");
        header[148..156].fill(b' ');
        let sum: u32 = header.iter().map(|b| u32::from(*b)).sum();
        header[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        all.extend(header);
        all.extend(text.as_bytes());
        all.resize(all.len().next_multiple_of(512), 0);
    }
    all.resize(all.len() + 1024, 0);
    all
}

fn folded(bytes: &[u8]) -> Vec<u8> {
    let mut fold = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    fold.write_all(bytes).unwrap();
    fold.finish().unwrap()
}

fn tool() -> Vec<u8> {
    tar(&[
        ("./", ""),
        ("./install.sh", "echo hello\n"),
        ("./devcontainer-feature.json", r#"{ "id": "hello" }"#),
    ])
}

/// A registry of this computer with one tool, that asks for a key as the
/// public ones do. Gives its name, and what it was asked.
fn registry(layer: Vec<u8>) -> (String, String, Arc<std::sync::Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    let print = print_of(&layer);
    let manifest = serde_json::json!({
        "schemaVersion": 2,
        "layers": [
            { "mediaType": "text/plain", "digest": "sha256:0" },
            { "mediaType": LAYER, "digest": print },
        ],
    })
    .to_string();
    let whole = print_of(manifest.as_bytes());
    let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (heard, me, known) = (asked.clone(), host.clone(), whole.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let lines: Vec<String> = lines
                .map_while(Result::ok)
                .take_while(|l| !l.is_empty())
                .collect();
            let path = lines[0].split(' ').nth(1).unwrap().to_owned();
            let has_key = lines
                .iter()
                .any(|l| l.eq_ignore_ascii_case("authorization: Bearer k1"));
            heard.lock().unwrap().push(path.clone());
            let key = "/key?service=s&scope=repository%3At%2Fhello%3Apull";
            let (status, body) = match path.as_str() {
                p if p == key => ("200 OK", br#"{"token":"k1"}"#.to_vec()),
                _ if !has_key => ("401 Unauthorized", Vec::new()),
                "/v2/t/hello/manifests/1" => ("200 OK", manifest.clone().into_bytes()),
                p if p == format!("/v2/t/hello/manifests/{known}") => {
                    ("200 OK", manifest.clone().into_bytes())
                }
                p if p == format!("/v2/t/hello/blobs/{print}") => ("200 OK", layer.clone()),
                "/v2/t/closed/manifests/latest" => ("403 Forbidden", Vec::new()),
                _ => ("404 Not Found", Vec::new()),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\
                 WWW-Authenticate: Bearer realm=\"http://{me}/key\",service=\"s\",scope=\"repository:t/hello:pull\"\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    (host, whole, asked)
}

struct Project(std::path::PathBuf);

impl Project {
    fn new(files: &[(&str, &str)]) -> Project {
        let id = vyron_platform_core::TaskId::random().unwrap();
        let root = std::env::temp_dir().join(format!("vyron-bring-{id}"));
        for (file, text) in files {
            let path = root.join("shop").join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Project(root)
    }

    fn find(&self, name: &str) -> Result<Found, Refused> {
        let go_on = AtomicBool::new(false);
        let file = Path::new(".devcontainer").join("devcontainer.json");
        Finder::new(&self.0.join("shop"), &file, &go_on).find(name)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const NOTHING: &[(&str, &str)] = &[(".devcontainer/devcontainer.json", "{}")];

#[test]
fn a_tool_comes_from_a_registry_that_gives_its_key_to_anyone() {
    for layer in [tool(), folded(&tool())] {
        let (host, whole, asked) = registry(layer.clone());
        let project = Project::new(NOTHING);
        let found = project.find(&format!("{host}/t/Hello:1")).unwrap();
        assert_eq!(found.given["id"], "hello");
        assert_eq!(found.content, Content::Archive(Arc::new(layer)));
        assert_eq!(found.print, Some(whole.clone()));
        // Once the key is had, it is not asked again.
        assert_eq!(asked.lock().unwrap().len(), 4);
        // The same, by its print; and one that is not the one wanted.
        assert!(project.find(&format!("{host}/t/hello@{whole}")).is_ok());
        assert_eq!(
            project.find(&format!("{host}/t/closed")),
            Err(Refused::Account)
        );
        let none = project.find(&format!("{host}/t/none"));
        assert_eq!(none, Err(Refused::Answer(format!("{host}: 404"))));
    }
}

#[test]
fn the_versions_the_project_keeps_to_are_obeyed() {
    let (host, whole, asked) = registry(tool());
    let kept = |integrity: &str| {
        let lock = serde_json::json!({ "features": { format!("{host}/t/hello:9"): {
            "version": "1.0.0",
            "resolved": format!("{host}/t/hello@{whole}"),
            "integrity": integrity,
        } } });
        let lock = lock.to_string();
        Project::new(&[(".devcontainer/devcontainer-lock.json", lock.as_str())])
    };
    let name = format!("{host}/t/hello:9");
    assert!(kept(&whole).find(&name).is_ok());
    let last = asked.lock().unwrap()[0].clone();
    assert_eq!(last, format!("/v2/t/hello/manifests/{whole}"));
    let other = print_of(b"another");
    assert_eq!(kept(&other).find(&name), Err(Refused::Changed));
}

#[test]
fn a_tool_of_the_project_is_a_folder_in_it() {
    let project = Project::new(&[
        (".devcontainer/devcontainer.json", "{}"),
        (
            ".devcontainer/mine/devcontainer-feature.json",
            "{ \"id\": \"mine\" } // ours",
        ),
        (".devcontainer/mine/install.sh", "true"),
        (".devcontainer/half/devcontainer-feature.json", "{}"),
        ("../beside/devcontainer-feature.json", "{}"),
        ("../beside/install.sh", "true"),
    ]);
    let found = project.find("./mine").unwrap();
    assert_eq!(
        (found.given["id"].as_str(), found.print),
        (Some("mine"), None)
    );
    assert_eq!(
        project.find("./half"),
        Err(Refused::Broken("install.sh".into()))
    );
    assert_eq!(project.find("../../beside"), Err(Refused::Name));
    assert!(matches!(project.find("./none"), Err(Refused::Broken(_))));
}

#[test]
fn a_name_says_where_a_tool_is() {
    let registry = |host: &str, path: &str, wanted: &str| {
        let (host, path, wanted) = (host.into(), path.into(), wanted.into());
        Some(Place::Registry { host, path, wanted })
    };
    assert_eq!(
        place("ghcr.io/a/b/go"),
        registry("ghcr.io", "a/b/go", "latest")
    );
    assert_eq!(
        place("GHCR.io/a/b/Go:1.2"),
        registry("ghcr.io", "a/b/go", "1.2")
    );
    assert_eq!(
        place("localhost:5000/go:1"),
        registry("localhost:5000", "go", "1")
    );
    assert_eq!(base_of("localhost:5000/go").0, "localhost:5000/go");
    let print = print_of(b"");
    let name = format!("ghcr.io/a/go@{print}");
    assert_eq!(place(&name), registry("ghcr.io", "a/go", &print));
    // The older names, and what would lead elsewhere in the registry.
    for name in [
        "node",
        "owner/repo/go@v1",
        "http://x.io/go.tgz",
        "/etc",
        "x.io/../go",
        "x.io/a?b",
        "u:p@x.io/a/b",
        "",
    ] {
        assert_eq!(place(name), None, "{name}");
    }
}

#[test]
fn an_archive_that_is_none_is_refused() {
    let good = tool();
    assert!(file_of(&good, DESCRIBES).is_some());
    // Cut, empty, with a length that is none, or without the file.
    for bad in [&good[..700], &good[..0], b"not an archive"] {
        assert!(archive(bad.to_vec(), String::new()).is_err());
    }
    let mut long = good.clone();
    long[124..135].fill(b'7');
    assert_eq!(file_of(&long, DESCRIBES), None);
    let other = tar(&[("deep/devcontainer-feature.json", "{}")]);
    assert_eq!(file_of(&other, DESCRIBES), None);
}
