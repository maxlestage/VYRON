//! The layers of the architecture, checked on the `Cargo.toml` files.
//!
//! A crate depends only on the layers below its own, as drawn in
//! `docs/architecture-cible.md`; inside a layer, only through the links
//! listed here. What does not follow the rule yet is in `EXCEPTIONS`, a
//! list that may only get shorter.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The links accepted inside a layer, and why.
const SAME_LAYER: &[(&str, &str, &str)] = &[
    ("vyron-app", "vyron-ui", "the program opens the window"),
    ("vyron-core", "vyron-platform-core", "the identity of a run"),
    ("vyron-ai", "vyron-net", "the only HTTP client"),
    ("vyron-update", "vyron-net", "the only HTTP client"),
    (
        "vyron-event-bus",
        "vyron-platform-core",
        "the identity of the project an event is about",
    ),
    (
        "vyron-security",
        "vyron-filesystem",
        "the files of the project",
    ),
    (
        "vyron-understand",
        "vyron-filesystem",
        "the files of the project",
    ),
    (
        "vyron-agent",
        "vyron-filesystem",
        "the files of the project",
    ),
    (
        "vyron-understand",
        "vyron-deps",
        "the health of the project",
    ),
    (
        "vyron-understand",
        "vyron-security",
        "the secrets Code Radar finds",
    ),
    ("vyron-agent", "vyron-security", "secrets are masked"),
    (
        "vyron-agent",
        "vyron-acp",
        "the agents that are programs of their own",
    ),
    (
        "vyron-agent",
        "vyron-understand",
        "the brief, the memory and the tests of the project",
    ),
    ("vyron-markdown", "vyron-panel", "colors and icons"),
    (
        "vyron-editor-view",
        "vyron-panel",
        "colors, icons and background tasks",
    ),
    ("vyron-editor-view", "vyron-markdown", "the preview"),
];

/// The links that break the rule, and the point of the roadmap that removes
/// them: none since B-10. Never add one: move the code instead.
const EXCEPTIONS: &[(&str, &str, &str)] = &[];

/// The dependencies of each crate on the others.
type Links = BTreeMap<String, BTreeSet<String>>;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The layer of each crate, read from the drawing of the document: a line
/// that starts with a digit starts a layer, those under it go on with it.
fn layers(document: &str) -> BTreeMap<String, u32> {
    let mut found = BTreeMap::new();
    let drawing = document
        .split("```")
        .skip(1)
        .step_by(2)
        .find(|block| block.trim_start().starts_with("4  assemblage"))
        .expect("the drawing of the layers is in docs/architecture-cible.md");
    let mut layer = None;
    for line in drawing.lines() {
        if let Some(digit) = line.chars().next().and_then(|c| c.to_digit(10)) {
            layer = Some(digit);
        }
        let names = line
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .filter(|word| word.starts_with("vyron-"));
        for name in names {
            let layer = layer.expect("a layer starts with its number");
            let before = found.insert(name.to_owned(), layer);
            assert_eq!(before, None, "{name} is drawn twice");
        }
    }
    found
}

/// The crates of VYRON a manifest depends on: to run, to build, to test,
/// and on one system only. A dependency may have another name than its crate.
fn dependencies(manifest: &toml::Table, workspace: &toml::Table) -> BTreeSet<String> {
    const KINDS: [&str; 3] = ["dependencies", "build-dependencies", "dev-dependencies"];
    let renamed = |value: &toml::Value| {
        let package = value.get("package").and_then(toml::Value::as_str);
        package.map(str::to_owned)
    };
    let mut tables = vec![manifest];
    if let Some(targets) = manifest.get("target").and_then(toml::Value::as_table) {
        tables.extend(targets.values().filter_map(toml::Value::as_table));
    }
    tables
        .into_iter()
        .flat_map(|table| KINDS.iter().filter_map(|kind| table.get(*kind)))
        .filter_map(toml::Value::as_table)
        .flatten()
        .map(|(name, value)| {
            renamed(value)
                .or_else(|| workspace.get(name).and_then(renamed))
                .unwrap_or_else(|| name.clone())
        })
        .filter(|name| name.starts_with("vyron-"))
        .collect()
}

/// The crates of the repository, and what each depends on.
fn links() -> Links {
    let read = |path: PathBuf| -> toml::Table {
        let text = std::fs::read_to_string(&path).unwrap();
        text.parse()
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    };
    let workspace = read(root().join("Cargo.toml"));
    let shared = workspace["workspace"]["dependencies"].as_table().unwrap();
    std::fs::read_dir(root().join("crates"))
        .unwrap()
        .map(|entry| entry.unwrap().path().join("Cargo.toml"))
        .filter(|path| path.is_file())
        .map(|path| {
            let manifest = read(path);
            let name = manifest["package"]["name"].as_str().unwrap().to_owned();
            let on = dependencies(&manifest, shared);
            (name, on)
        })
        .collect()
}

/// What does not follow the rule, in sentences.
fn faults(layers: &BTreeMap<String, u32>, links: &Links) -> Vec<String> {
    let listed = |list: &[(&str, &str, &str)], from: &str, to: &str| {
        list.iter().any(|(a, b, _)| *a == from && *b == to)
    };
    let mut out = Vec::new();
    for name in links.keys().filter(|name| !layers.contains_key(*name)) {
        out.push(format!("{name} has no layer in docs/architecture-cible.md"));
    }
    for name in layers.keys().filter(|name| !links.contains_key(*name)) {
        out.push(format!("{name} is drawn, but is not in crates/"));
    }
    for (from, on) in links {
        for to in on {
            let (Some(a), Some(b)) = (layers.get(from), layers.get(to)) else {
                continue;
            };
            if listed(EXCEPTIONS, from, to) {
                continue;
            }
            if b > a {
                out.push(format!(
                    "{from} (layer {a}) depends on {to} (layer {b}), above it"
                ));
            } else if a == b && !listed(SAME_LAYER, from, to) {
                out.push(format!(
                    "{from} depends on {to}, of the same layer, and SAME_LAYER does not say why"
                ));
            }
        }
    }
    // A link that is gone leaves the lists too: it cannot come back unseen.
    for (from, to, _) in SAME_LAYER.iter().chain(EXCEPTIONS) {
        if !links.get(*from).is_some_and(|on| on.contains(*to)) {
            out.push(format!(
                "{from} no longer depends on {to}: remove it from the lists"
            ));
        }
    }
    for (from, to, _) in SAME_LAYER {
        if layers.get(*from) != layers.get(*to) {
            out.push(format!("{from} and {to} are not in the same layer"));
        }
    }
    out
}

fn drawn() -> BTreeMap<String, u32> {
    layers(&std::fs::read_to_string(root().join("docs/architecture-cible.md")).unwrap())
}

#[test]
fn every_crate_depends_only_on_the_layers_below() {
    let faults = faults(&drawn(), &links());
    assert!(faults.is_empty(), "\n{}", faults.join("\n"));
}

#[test]
fn a_link_that_goes_up_or_sideways_is_refused() {
    let (layers, links) = (drawn(), links());
    let with = |from: &str, to: &str| {
        let mut links = links.clone();
        links.get_mut(from).unwrap().insert(to.to_owned());
        faults(&layers, &links)
    };
    assert_eq!(
        with("vyron-core", "vyron-ui"),
        ["vyron-core (layer 0) depends on vyron-ui (layer 4), above it"]
    );
    assert_eq!(with("vyron-lsp", "vyron-panel").len(), 1);
    assert_eq!(with("vyron-git", "vyron-core").len(), 1);
    // Down, whatever the distance, is fine.
    assert!(with("vyron-app", "vyron-net").is_empty());
}

#[test]
fn a_link_that_is_gone_leaves_the_lists_and_a_new_crate_has_a_layer() {
    let (layers, links) = (drawn(), links());
    let mut without = links.clone();
    without
        .get_mut("vyron-agent")
        .unwrap()
        .remove("vyron-security");
    assert_eq!(
        faults(&layers, &without),
        ["vyron-agent no longer depends on vyron-security: remove it from the lists"]
    );
    let mut more = links;
    more.insert("vyron-new".to_owned(), BTreeSet::new());
    assert_eq!(
        faults(&layers, &more),
        ["vyron-new has no layer in docs/architecture-cible.md"]
    );
}

#[test]
fn every_kind_of_dependency_is_read() {
    let manifest = "[dependencies]\nvyron-a.workspace = true\nregex = \"1\"\n\
        [dev-dependencies]\nvyron-b = { path = \"../b\" }\n\
        [build-dependencies]\nshort = { path = \"../c\", package = \"vyron-c\" }\n\
        [target.'cfg(unix)'.dependencies]\nalias.workspace = true\n";
    let shared = "alias = { path = \"crates/d\", package = \"vyron-d\" }\n";
    let found = dependencies(&manifest.parse().unwrap(), &shared.parse().unwrap());
    assert_eq!(
        found.into_iter().collect::<Vec<_>>(),
        ["vyron-a", "vyron-b", "vyron-c", "vyron-d"]
    );
}
