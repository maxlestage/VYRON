//! The number of the next version, put in every file that says the one of now:
//! the manifests of the project, what its own parts ask of each other, and the
//! files of locks that repeat it. Nothing is run and nothing is written here.

use crate::pattern::fixed;
use crate::versions::{LOCKS, holds_version, name_of, of_tag, place_in, version_in};
use regex::{Captures, Regex};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// The largest file read: a file of locks may be long.
const MOST: u64 = 16 * 1024 * 1024;

/// The folders whose files are not the project: what it is tried with, and
/// what others wrote.
const APART: [&str; 9] = [
    "test",
    "tests",
    "testdata",
    "fixtures",
    "example",
    "examples",
    "vendor",
    "third_party",
    "node_modules",
];

/// A manifest and the version it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    /// The manifest, from the root of the project.
    pub rel: PathBuf,
    /// The line of the version, from 1.
    pub line: usize,
    /// The version.
    pub version: String,
}

/// The files of a project where a version is said, as they are on the disk.
#[derive(Debug, Clone, Default)]
pub struct Manifests {
    /// What each file holds.
    texts: BTreeMap<PathBuf, String>,
    /// The manifests that say a version, those of the root first.
    pub said: Vec<Said>,
}

/// What a file becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// The file, from the root of the project.
    pub rel: PathBuf,
    /// What it holds now.
    pub old: String,
    /// What it will hold.
    pub new: String,
}

impl Change {
    /// How many of its lines change.
    pub fn lines(&self) -> usize {
        let both = self.old.lines().zip(self.new.lines());
        both.filter(|(old, new)| old != new).count()
    }
}

impl Manifests {
    /// Reads those of the files `tracked`, whose paths start from `root`.
    pub fn read(root: &Path, tracked: impl IntoIterator<Item = PathBuf>) -> Manifests {
        let theirs = tracked
            .into_iter()
            .filter(|rel| holds_version(rel) || LOCKS.contains(&&*name_of(rel)))
            .filter_map(|rel| {
                let path = root.join(&rel);
                let kept = path.symlink_metadata().ok()?;
                let plain = kept.is_file() && kept.len() <= MOST;
                let text = plain.then(|| std::fs::read_to_string(path).ok())??;
                Some((rel, text))
            });
        Manifests::of(theirs)
    }

    /// Those of these files.
    pub fn of(texts: impl IntoIterator<Item = (PathBuf, String)>) -> Manifests {
        let texts: BTreeMap<PathBuf, String> = texts.into_iter().collect();
        let mut said: Vec<Said> = texts
            .iter()
            .filter(|(rel, _)| holds_version(rel))
            .filter_map(|(rel, text)| {
                let (line, version) = version_in(rel, text)?;
                let rel = rel.clone();
                Some(Said { rel, line, version })
            })
            .collect();
        said.sort_by_key(|s| s.rel.components().count());
        Manifests { texts, said }
    }

    /// Whether this file is one of them.
    pub fn has(&self, rel: &Path) -> bool {
        self.texts.contains_key(rel)
    }

    /// The version of now: that of the last tag when a file says it, else the
    /// one that the project says at its root, else the one said the most.
    pub fn current(&self, tag: Option<&str>) -> Option<String> {
        let tagged = tag.and_then(of_tag);
        let mut ours = self.said.iter().filter(|s| !is_apart(&s.rel));
        if let Some(tagged) = tagged
            && ours.clone().any(|s| s.version == tagged)
        {
            return Some(tagged);
        }
        if let Some(root) = ours.clone().find(|s| s.rel.components().count() == 1) {
            return Some(root.version.clone());
        }
        let first = ours.next()?;
        let mut most = (0, &first.version);
        for said in std::iter::once(first).chain(ours.clone()) {
            let times = self.said.iter().filter(|s| s.version == said.version);
            let times = times.count();
            if times > most.0 {
                most = (times, &said.version);
            }
        }
        Some(most.1.clone())
    }

    /// The manifests that follow the version `from`, unless the person says
    /// otherwise.
    pub fn follow(&self, from: &str) -> BTreeSet<PathBuf> {
        let theirs = self.said.iter();
        theirs
            .filter(|s| s.version == from && !is_apart(&s.rel))
            .map(|s| s.rel.clone())
            .collect()
    }

    /// What changes for these manifests to say `to` where they say `from`:
    /// them, what the parts of the project ask of each other, and the files of
    /// locks.
    pub fn changes(&self, follow: &BTreeSet<PathBuf>, from: &str, to: &str) -> Vec<Change> {
        let ours: BTreeSet<String> = follow
            .iter()
            .filter_map(|rel| self.texts.get(rel).map(|text| (rel, text)))
            .flat_map(|(rel, text)| self.names(rel, text))
            .collect();
        let all = self.texts.iter();
        all.filter_map(|(rel, old)| {
            let mut new = old.clone();
            if follow.contains(rel)
                && let Some((_, place)) = place_in(rel, old)
                && &old[place.clone()] == from
            {
                new.replace_range(place, to);
            }
            // A file apart from the project follows only when it is asked.
            if follow.contains(rel) || !is_apart(rel) {
                new = in_uses(rel, &new, &ours, from, to);
            }
            (new != *old).then(|| Change {
                rel: rel.clone(),
                old: old.clone(),
                new,
            })
        })
        .collect()
    }

    /// The names of the packages whose version is said by this manifest: for a
    /// workspace of Cargo, all of those that take it from it.
    fn names(&self, rel: &Path, text: &str) -> Vec<String> {
        let own = own_name(rel, text);
        if name_of(rel) != "cargo.toml" || !text.contains("[workspace.package]") {
            return own.into_iter().collect();
        }
        let folder = rel.parent().unwrap_or(Path::new(""));
        let members = self.texts.iter().filter(|(member, text)| {
            name_of(member) == "cargo.toml"
                && member.starts_with(folder)
                && FROM_WORKSPACE.is_match(text)
        });
        let named = members.filter_map(|(member, text)| own_name(member, text));
        own.into_iter().chain(named).collect()
    }
}

/// Whether a file is in a folder that is not the project itself.
pub(crate) fn is_apart(rel: &Path) -> bool {
    let folders = rel.parent().into_iter().flat_map(Path::components);
    folders
        .map(|part| part.as_os_str().to_string_lossy().to_ascii_lowercase())
        .any(|part| APART.contains(&&*part))
}

/// A version taken from the workspace.
static FROM_WORKSPACE: LazyLock<Regex> = LazyLock::new(|| {
    fixed(r"(?m)^version(?:\.workspace\s*=\s*true|\s*=\s*\{\s*workspace\s*=\s*true)")
});

/// `name = "shop"`, at the start of a line.
static NAME: LazyLock<Regex> = LazyLock::new(|| fixed(r#"^name\s*=\s*["']([^"']+)["']"#));

/// The name a manifest gives to its package.
fn own_name(rel: &Path, text: &str) -> Option<String> {
    let name = name_of(rel);
    if name == "package.json" {
        let read: serde_json::Value = serde_json::from_str(text).ok()?;
        return Some(read.get("name")?.as_str()?.to_owned());
    }
    if !name.ends_with(".toml") {
        return None;
    }
    let mut table = "";
    for line in text.lines() {
        if line.trim_start().starts_with('[') {
            table = line.trim();
        }
        if matches!(table, "[package]" | "[project]" | "[tool.poetry]")
            && let Some(found) = NAME.captures(line)
        {
            return Some(found[1].to_owned());
        }
    }
    None
}

/// The same name for all the ways PyPI and Cargo let it be written.
fn flat(name: &str) -> String {
    name.to_ascii_lowercase().replace(['_', '.'], "-")
}

/// A file with the version asked of the packages of the project changed.
fn in_uses(rel: &Path, text: &str, ours: &BTreeSet<String>, from: &str, to: &str) -> String {
    if ours.is_empty() || !text.contains(from) {
        return text.to_owned();
    }
    match &*name_of(rel) {
        "cargo.toml" => in_cargo(text, from, to),
        "package.json" => in_npm(text, ours, from, to),
        "cargo.lock" | "uv.lock" => in_blocks(text, ours, from, to),
        "package-lock.json" | "npm-shrinkwrap.json" => {
            let own = in_npm_lock(text, ours, from, to);
            in_npm(&own, ours, from, to)
        }
        _ => text.to_owned(),
    }
}

/// `version = "1.2.0"`, with or without what goes before the number.
static ASKED: LazyLock<Regex> =
    LazyLock::new(|| fixed(r#"(\bversion\s*=\s*"[=^~]?\s*)([^"\s]+)(")"#));

/// The packages of the project that a manifest of Cargo takes by their path:
/// Cargo refuses them when the version asked is no longer theirs.
fn in_cargo(text: &str, from: &str, to: &str) -> String {
    let put = |line: &str| {
        ASKED
            .replace(line, |found: &Captures<'_>| {
                let number = if &found[2] == from { to } else { &found[2] };
                format!("{}{number}{}", &found[1], &found[3])
            })
            .into_owned()
    };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut new = String::with_capacity(text.len() + 16);
    let mut table = "";
    // Whether the table read now is a dependency taken by its path.
    let mut by_path = false;
    for (at, line) in lines.iter().enumerate() {
        let start = line.trim_start();
        if start.starts_with('[') {
            table = start.trim();
            let of_one = table.contains("dependencies.");
            let theirs = lines[at + 1..].iter().map(|l| l.trim_start());
            let mut theirs = theirs.take_while(|l| !l.starts_with('['));
            by_path = of_one && theirs.any(|l| PATH.is_match(l));
        }
        let inline = table.contains("dependencies") && start.contains('{') && PATH.is_match(start);
        let said = inline || (by_path && start.starts_with("version"));
        new.push_str(&if said { put(line) } else { (*line).to_owned() });
    }
    new
}

/// The key `path` of a dependency.
static PATH: LazyLock<Regex> = LazyLock::new(|| fixed(r"(?:^|[{,]\s*)path\s*="));

/// `"shop-core": "^1.2.0"`, for the packages of the project.
static NPM: LazyLock<Regex> =
    LazyLock::new(|| fixed(r#"("([^"]+)"\s*:\s*"(?:workspace:)?[=^~]?)([^"]+)(")"#));

fn in_npm(text: &str, ours: &BTreeSet<String>, from: &str, to: &str) -> String {
    NPM.replace_all(text, |found: &Captures<'_>| {
        let told = &found[3] == from && ours.contains(&found[2]);
        let number = if told { to } else { &found[3] };
        format!("{}{number}{}", &found[1], &found[4])
    })
    .into_owned()
}

/// `[[package]]` after `[[package]]`: those of the project have no source, or
/// one that is a folder.
fn in_blocks(text: &str, ours: &BTreeSet<String>, from: &str, to: &str) -> String {
    let ours: BTreeSet<String> = ours.iter().map(|name| flat(name)).collect();
    let mut new = String::with_capacity(text.len() + 64);
    let mut block: Vec<&str> = Vec::new();
    let mut put = |block: &[&str]| {
        let name = block.iter().find_map(|l| NAME.captures(l));
        let source = block.iter().find(|l| l.starts_with("source"));
        let here = source.is_none_or(|l| {
            let folder = ["editable", "virtual", "directory"];
            folder.iter().any(|kind| l.contains(kind))
        });
        let own = here && name.is_some_and(|name| ours.contains(&flat(&name[1])));
        for line in block {
            if own && line.starts_with("version") {
                new.push_str(&line.replacen(&format!("\"{from}\""), &format!("\"{to}\""), 1));
            } else {
                new.push_str(line);
            }
        }
    };
    for line in text.split_inclusive('\n') {
        if line.starts_with("[[") {
            put(&block);
            block.clear();
        }
        block.push(line);
    }
    put(&block);
    // Cargo adds the number where two versions of a name are used.
    let mut named = String::with_capacity(new.len());
    for line in new.split_inclusive('\n') {
        let word = line.trim().trim_matches([',', '"']);
        let told = word
            .split_once(' ')
            .is_some_and(|(name, number)| number == from && ours.contains(&flat(name)));
        if told && line.starts_with(' ') {
            named.push_str(&line.replacen(from, to, 1));
        } else {
            named.push_str(line);
        }
    }
    named
}

/// The version at the top of a lock of npm, and that of the packages it lists
/// which are folders of the project.
fn in_npm_lock(text: &str, ours: &BTreeSet<String>, from: &str, to: &str) -> String {
    let read: Option<serde_json::Value> = serde_json::from_str(text).ok();
    let Some(read) = read else {
        return text.to_owned();
    };
    let is_ours = |value: Option<&serde_json::Value>| {
        let name = value.and_then(|v| v.get("name")?.as_str());
        name.is_some_and(|name| ours.contains(name))
    };
    let whole = is_ours(Some(&read));
    let packages = read.get("packages");
    let indent = |line: &str| line.len() - line.trim_start().len();
    // One step, as this file writes it.
    let step = text.lines().map(indent).find(|n| *n > 0).unwrap_or(2);
    let said = format!("\"version\": \"{from}\"");
    let mut own = false;
    let mut new = String::with_capacity(text.len() + 16);
    for line in text.split_inclusive('\n') {
        let depth = indent(line) / step;
        let start = line.trim();
        if depth == 2
            && let Some(key) = start.strip_suffix(": {")
        {
            let key = serde_json::from_str::<String>(key).unwrap_or_default();
            let theirs = packages.and_then(|all| all.get(&key));
            let folder = !key.contains("node_modules/");
            // npm leaves out the name of a folder that has the same.
            let named = key.rsplit('/').next().unwrap_or_default();
            let unnamed = theirs.is_some_and(|v| v.get("name").is_none());
            own = folder && (is_ours(theirs) || unnamed && ours.contains(named));
            own |= key.is_empty() && whole;
        }
        let told = depth == 1 && whole || depth == 3 && own;
        if told && start.starts_with(&said) {
            new.push_str(&line.replacen(from, to, 1));
        } else {
            new.push_str(line);
        }
    }
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> Manifests {
        let files = files.iter();
        Manifests::of(files.map(|(rel, text)| (PathBuf::from(rel), (*text).to_owned())))
    }

    /// Each file changed, and its new text.
    fn next(project: &Manifests, from: &str, to: &str) -> Vec<(String, String)> {
        let changes = project.changes(&project.follow(from), from, to);
        let told = changes.into_iter();
        told.map(|c| (c.rel.to_string_lossy().replace('\\', "/"), c.new))
            .collect()
    }

    #[test]
    fn a_workspace_of_cargo_changes_with_its_parts_and_its_lock() {
        let root = "[workspace.package]\nversion = \"1.2.0\"\n\n[workspace.dependencies]\nshop-core = { path = \"core\", version = \"1.2.0\" }\nserde = \"1.2.0\"\n";
        let core = "[package]\nname = \"shop-core\"\nversion.workspace = true\n";
        let tool = "[package]\nname = \"tool\"\nversion = \"0.3.0\"\n\n[dependencies.shop-core]\nversion = \"^1.2.0\"\npath = \"../core\"\n\n[dependencies.serde]\nversion = \"1.2.0\"\n";
        let lock = "[[package]]\nname = \"serde\"\nversion = \"1.2.0\"\nsource = \"registry+x\"\n\n[[package]]\nname = \"shop-core\"\nversion = \"1.2.0\"\n\n[[package]]\nname = \"tool\"\nversion = \"0.3.0\"\ndependencies = [\n \"serde 1.2.0\",\n \"shop-core 1.2.0\",\n]\n";
        let shop = project(&[
            ("Cargo.toml", root),
            ("core/Cargo.toml", core),
            ("tool/Cargo.toml", tool),
            ("Cargo.lock", lock),
        ]);
        assert_eq!(shop.current(Some("v1.2.0")).as_deref(), Some("1.2.0"));
        let changed = next(&shop, "1.2.0", "2.0.0");
        let of = |name: &str| {
            let found = changed.iter().find(|(rel, _)| rel == name);
            found.map(|(_, text)| text.as_str())
        };
        assert_eq!(changed.len(), 3);
        assert_eq!(
            of("Cargo.toml").unwrap(),
            root.replacen("1.2.0", "2.0.0", 2)
        );
        assert_eq!(
            of("tool/Cargo.toml").unwrap(),
            tool.replacen("^1.2.0", "^2.0.0", 1)
        );
        assert_eq!(
            of("Cargo.lock").unwrap(),
            lock.replace(
                "\"shop-core\"\nversion = \"1.2.0\"",
                "\"shop-core\"\nversion = \"2.0.0\""
            )
            .replace("shop-core 1.2.0", "shop-core 2.0.0")
        );
    }

    #[test]
    fn a_project_of_npm_changes_with_its_folders_and_its_lock() {
        let root = "{\n  \"name\": \"shop\",\n  \"version\": \"1.2.0\",\n  \"dependencies\": {\n    \"left\": \"1.2.0\"\n  }\n}\n";
        let web = "{\n  \"name\": \"web\",\n  \"version\": \"1.2.0\",\n  \"dependencies\": {\n    \"shop\": \"^1.2.0\"\n  }\n}\n";
        let lock = "{\n  \"name\": \"shop\",\n  \"version\": \"1.2.0\",\n  \"packages\": {\n    \"\": {\n      \"name\": \"shop\",\n      \"version\": \"1.2.0\",\n      \"dependencies\": {\n        \"left\": \"1.2.0\"\n      }\n    },\n    \"node_modules/left\": {\n      \"version\": \"1.2.0\"\n    },\n    \"web\": {\n      \"version\": \"1.2.0\",\n      \"dependencies\": {\n        \"shop\": \"^1.2.0\"\n      }\n    }\n  }\n}\n";
        let shop = project(&[
            ("package.json", root),
            ("web/package.json", web),
            ("package-lock.json", lock),
        ]);
        let changed = next(&shop, "1.2.0", "1.3.0");
        let left = |text: &str| text.matches("1.2.0").count();
        assert_eq!(changed.len(), 3);
        for (name, text) in &changed {
            let kept = match &**name {
                "package.json" => 1,
                "web/package.json" => 0,
                _ => 2,
            };
            assert_eq!(left(text), kept, "{name}: {text}");
        }
        let lock = &changed.iter().find(|(n, _)| n.contains("lock")).unwrap().1;
        assert!(lock.contains("\"node_modules/left\": {\n      \"version\": \"1.2.0\""));
    }

    #[test]
    fn a_lock_of_uv_says_the_version_of_its_project_only() {
        let toml = "[project]\nname = \"My_Shop\"\nversion = \"1.2.0\"\n";
        let lock = "version = 1\n\n[[package]]\nname = \"left\"\nversion = \"1.2.0\"\nsource = { registry = \"x\" }\n\n[[package]]\nname = \"my-shop\"\nversion = \"1.2.0\"\nsource = { editable = \".\" }\n";
        let shop = project(&[("pyproject.toml", toml), ("uv.lock", lock)]);
        let changed = next(&shop, "1.2.0", "1.2.1");
        assert_eq!(changed.len(), 2);
        assert!(changed[1].1.contains("\"my-shop\"\nversion = \"1.2.1\""));
        assert!(changed[1].1.contains("\"left\"\nversion = \"1.2.0\""));
    }

    #[test]
    fn what_is_apart_or_of_another_version_stays() {
        let of = |v: &str| format!("{{\"name\": \"a\", \"version\": \"{v}\"}}");
        let (one, two) = (of("1.0.0"), of("2.0.0"));
        let shop = project(&[
            ("package.json", &one),
            ("tests/kept/package.json", &one),
            ("other/package.json", &two),
            ("VERSION", "v1.0.0\r\n"),
        ]);
        // No file says the version of the tag: that of the root is taken.
        assert_eq!(shop.current(Some("v0.9.0")).as_deref(), Some("1.0.0"));
        let changed = next(&shop, "1.0.0", "1.1.0");
        let names: Vec<&str> = changed.iter().map(|(n, _)| &**n).collect();
        assert_eq!(names, ["VERSION", "package.json"]);
        assert_eq!(changed[0].1, "v1.1.0\r\n");
        let mut asked = shop.follow("1.0.0");
        asked.insert("tests/kept/package.json".into());
        assert_eq!(shop.changes(&asked, "1.0.0", "1.1.0").len(), 3);
        assert_eq!(shop.changes(&asked, "1.0.0", "1.1.0")[0].lines(), 1);
    }

    #[test]
    fn without_a_root_the_version_said_the_most_is_the_one_of_now() {
        let of = |n: &str, v: &str| format!("[package]\nname = \"{n}\"\nversion = \"{v}\"\n");
        let shop = project(&[
            ("a/Cargo.toml", &of("a", "0.1.0")),
            ("b/Cargo.toml", &of("b", "0.2.0")),
            ("c/Cargo.toml", &of("c", "0.2.0")),
        ]);
        assert_eq!(shop.current(None).as_deref(), Some("0.2.0"));
        assert_eq!(project(&[]).current(None), None);
    }
}
