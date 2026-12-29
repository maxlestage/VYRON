//! Project Graph: which file of the project uses which. Read from the
//! code itself: `mod` and `use` in Rust (from one crate of a workspace to
//! another too), `import` and `require` in JavaScript and TypeScript,
//! `import` in Python, `use` in Rythme, the packages of the modules of the
//! project in Go, `#include "…"` in C and C++.

use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_filesystem::exclude::Exclude;
use vyron_filesystem::project::several;

/// A file of the graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// Relative to the root.
    pub file: PathBuf,
    /// Its lines.
    pub lines: usize,
}

/// The files and what each uses.
#[derive(Debug, Clone, Default)]
pub struct Graph {
    /// The files, sorted by path.
    pub nodes: Vec<Node>,
    /// `(a, b)`: the file `a` uses the file `b`. Each once.
    pub edges: Vec<(usize, usize)>,
    /// How many files were left out, past [`MOST_FILES`].
    pub left_out: usize,
}

impl Graph {
    /// The groups of files that use each other in a circle (each of more
    /// than one file): a change in one of them can break all the others.
    /// Not in Rust, where the modules of a crate may use each other
    /// freely: there, a circle is no trouble.
    pub fn cycles(&self) -> Vec<Vec<usize>> {
        let rust = |i: usize| self.nodes[i].file.extension().is_some_and(|e| e == "rs");
        let edges: Vec<(usize, usize)> = self
            .edges
            .iter()
            .copied()
            .filter(|&(a, b)| !rust(a) && !rust(b))
            .collect();
        tarjan(self.nodes.len(), &edges)
            .into_iter()
            .filter(|c| c.len() > 1)
            .collect()
    }

    /// The same graph with a node for each folder: `(folders, edges)`,
    /// and for each file the index of its folder.
    pub fn by_folder(&self) -> (Graph, Vec<usize>) {
        let mut folders: Vec<Node> = Vec::new();
        let mut index: HashMap<PathBuf, usize> = HashMap::new();
        let mut of = Vec::with_capacity(self.nodes.len());
        for n in &self.nodes {
            let dir = n.file.parent().map(Path::to_path_buf).unwrap_or_default();
            let i = *index.entry(dir.clone()).or_insert_with(|| {
                folders.push(Node {
                    file: dir,
                    lines: 0,
                });
                folders.len() - 1
            });
            folders[i].lines += n.lines;
            of.push(i);
        }
        let mut edges: Vec<(usize, usize)> = self
            .edges
            .iter()
            .map(|&(a, b)| (of[a], of[b]))
            .filter(|(a, b)| a != b)
            .collect();
        edges.sort_unstable();
        edges.dedup();
        (
            Graph {
                nodes: folders,
                edges,
                left_out: self.left_out,
            },
            of,
        )
    }
}

/// The strongly connected components (Tarjan), without recursion.
pub(crate) fn tarjan(n: usize, edges: &[(usize, usize)]) -> Vec<Vec<usize>> {
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(a, b) in edges {
        next[a].push(b);
    }
    let mut index = vec![usize::MAX; n];
    let mut low = vec![0; n];
    let mut on = vec![false; n];
    let mut stack = Vec::new();
    let mut out = Vec::new();
    let mut counter = 0;
    for start in 0..n {
        if index[start] != usize::MAX {
            continue;
        }
        // (node, next child to visit)
        let mut work = vec![(start, 0)];
        while let Some(&mut (v, ref mut child)) = work.last_mut() {
            if *child == 0 && index[v] == usize::MAX {
                index[v] = counter;
                low[v] = counter;
                counter += 1;
                stack.push(v);
                on[v] = true;
            }
            if let Some(&w) = next[v].get(*child) {
                *child += 1;
                if index[w] == usize::MAX {
                    work.push((w, 0));
                } else if on[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            work.pop();
            if let Some(&(parent, _)) = work.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if low[v] == index[v] {
                let mut component = Vec::new();
                while let Some(w) = stack.pop() {
                    on[w] = false;
                    component.push(w);
                    if w == v {
                        break;
                    }
                }
                component.sort_unstable();
                out.push(component);
            }
        }
    }
    out
}

/// The languages read.
const READ: &[&str] = &[
    "rs", "js", "jsx", "ts", "tsx", "mjs", "cjs", "vue", "svelte", "py", "ry", "go", "c", "h",
    "cc", "cpp", "hpp", "cxx",
];

/// Folders written by tools.
const NEVER_READ: &[&str] = &[
    ".git",
    "node_modules",
    ".venv",
    "venv",
    "__pycache__",
    "vendor",
    "dist",
    "build",
    "target",
];

/// The most files in a graph: read in a few seconds, with less than 2 GB of
/// memory for their functions.
pub const MOST_FILES: usize = 20_000;

/// Whether a file is one of the graph: of a language read, and not written by
/// a tool.
pub(crate) fn is_followed(file: &Path) -> bool {
    let ext = file.extension().and_then(|e| e.to_str());
    ext.is_some_and(|e| READ.contains(&e))
}

/// Reads the project in `root`: its files of code and what each uses.
/// Blocks: run it on a thread.
pub fn build(root: &Path, exclude: &Exclude, cancel: &AtomicBool) -> Graph {
    of_first(root, MOST_FILES, exclude, cancel)
}

/// The same, of its first files.
fn of_first(root: &Path, most: usize, exclude: &Exclude, cancel: &AtomicBool) -> Graph {
    let (files, _) = vyron_filesystem::project::list_files(root, exclude, cancel);
    let go_modules = crate::go::modules(root, &files);
    let rythme = rythme_projects(root, &files);
    let mut files: Vec<PathBuf> = files
        .into_iter()
        .filter(|f| {
            is_followed(f)
                && !f
                    .components()
                    .any(|c| NEVER_READ.contains(&c.as_os_str().to_string_lossy().as_ref()))
        })
        .collect();
    let left_out = files.len().saturating_sub(most);
    files.truncate(most);
    let packages = go_packages(&files);
    let set: HashSet<&Path> = files.iter().map(PathBuf::as_path).collect();
    let crates = rust_crates(root);
    let index: HashMap<&Path, usize> = files
        .iter()
        .enumerate()
        .map(|(i, f)| (f.as_path(), i))
        .collect();
    let read = several(&files, cancel, |rel| {
        let text = std::fs::read_to_string(root.join(rel)).unwrap_or_default();
        let ext = rel.extension().and_then(|e| e.to_str()).unwrap_or_default();
        let used: Vec<PathBuf> = match ext {
            "rs" => rust_uses(rel, &text, &crates, &set),
            "py" => python_uses(rel, &text, &set),
            "ry" => rythme_uses(rel, &text, &rythme, &set),
            "go" => go_uses(rel, &text, &go_modules, &packages),
            "c" | "h" | "cc" | "cpp" | "hpp" | "cxx" => c_uses(rel, &text, &set),
            _ => js_uses(rel, &text, &set),
        };
        let used = used.iter().filter_map(|u| index.get(u.as_path()).copied());
        let mut used: Vec<usize> = used.collect();
        used.sort_unstable();
        used.dedup();
        Some((text.lines().count(), used))
    });
    // Stopped, some of the files are missing: their numbers mean nothing.
    if cancel.load(Ordering::Relaxed) || read.len() != files.len() {
        return Graph::default();
    }
    let mut graph = Graph {
        left_out,
        ..Graph::default()
    };
    for (i, (file, (lines, used))) in files.iter().zip(read).enumerate() {
        let file = file.clone();
        graph.nodes.push(Node { file, lines });
        let used = used.into_iter().filter(|j| *j != i);
        graph.edges.extend(used.map(|j| (i, j)));
    }
    graph
}

/// `a/./b/../c` → `a/c`; `None` when it goes above the root.
fn normalize(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            other => out.push(other),
        }
    }
    Some(out)
}

fn first_existing(
    candidates: impl IntoIterator<Item = PathBuf>,
    set: &HashSet<&Path>,
) -> Option<PathBuf> {
    candidates
        .into_iter()
        .filter_map(|c| normalize(&c))
        .find(|c| set.contains(c.as_path()))
}

// ── Rust ────────────────────────────────────────────────────────────────

/// A crate of the project.
struct Crate {
    /// Its `src`, relative to the root.
    src: PathBuf,
    /// The names its root gives of other files (`pub use cart::Cart;`),
    /// each with its path.
    given: HashMap<String, Vec<String>>,
}

impl Crate {
    fn read(root: &Path, src: PathBuf) -> Crate {
        let text = std::fs::read_to_string(root.join(&src).join("lib.rs")).unwrap_or_default();
        let mut given = HashMap::new();
        for c in RUST_USE.captures_iter(&text) {
            if !c[0].trim_start().starts_with("pub use") {
                continue;
            }
            for (path, name) in expand_named(&c[1]) {
                let path: Vec<String> = path
                    .split("::")
                    .map(|s| s.trim().to_owned())
                    .skip_while(|s| s == "crate" || s == "self")
                    .collect();
                given.insert(name, path);
            }
        }
        Crate { src, given }
    }
}

/// The files `segments` names, in another crate of the project: the file
/// of the module, or the one its root takes the name from.
fn from_crate(
    segments: &[String],
    crates: &HashMap<String, Crate>,
    set: &HashSet<&Path>,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Some(found) = segments.first().and_then(|name| crates.get(name)) else {
        return out;
    };
    let rest = &segments[1..];
    let file = rust_file(&found.src, rest, set);
    let is_root = file.as_deref() == Some(&*found.src.join("lib.rs"));
    if is_root && let Some(path) = rest.first().and_then(|name| found.given.get(name)) {
        // One more crate at most: what it gives comes from it.
        let (src, path) = match path.first().and_then(|name| crates.get(name)) {
            Some(other) => (&other.src, &path[1..]),
            None => (&found.src, &path[..]),
        };
        out.extend(rust_file(src, path, set).filter(|f| Some(f) != file.as_ref()));
    }
    out.extend(file);
    out
}

/// The root of each crate of the project (its `lib.rs`), with its name.
pub(crate) fn crate_roots(root: &Path) -> Vec<(PathBuf, String)> {
    let crates = rust_crates(root).into_iter();
    crates
        .map(|(name, one)| (one.src.join("lib.rs"), name))
        .collect()
}

/// The name of the crate a `Cargo.toml` is of.
pub(crate) fn crate_name(manifest: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == "[package]";
        } else if in_package
            && let Some(value) = line.strip_prefix("name")
            && let Some(value) = value.trim_start().strip_prefix('=')
        {
            return Some(value.trim().trim_matches('"').to_owned());
        }
    }
    None
}

/// The crates of the project, by their name (with `_`).
fn rust_crates(root: &Path) -> HashMap<String, Crate> {
    let mut out = HashMap::new();
    let mut dirs = vec![(PathBuf::new(), 0)];
    while let Some((dir, depth)) = dirs.pop() {
        if let Ok(text) = std::fs::read_to_string(root.join(&dir).join("Cargo.toml"))
            && let Some(name) = crate_name(&text)
        {
            let name = name.replace('-', "_");
            out.insert(name, Crate::read(root, dir.join("src")));
        }
        if depth >= 3 {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(root.join(&dir)) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if e.file_type().is_ok_and(|t| t.is_dir())
                    && !name.starts_with('.')
                    && !NEVER_READ.contains(&name.as_str())
                {
                    dirs.push((dir.join(name), depth + 1));
                }
            }
        }
    }
    out
}

/// The `src` of the crate of a file, and the path of its module in it.
fn rust_module(rel: &Path) -> Option<(PathBuf, Vec<String>)> {
    let comps: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let s = comps.iter().rposition(|c| c == "src")?;
    let src: PathBuf = comps[..=s].iter().collect();
    let mut module: Vec<String> = comps[s + 1..].to_vec();
    let last = module.pop()?;
    let stem = last.trim_end_matches(".rs");
    if !matches!(stem, "mod" | "lib" | "main") || !module.is_empty() && stem != "mod" {
        module.push(stem.to_owned());
    }
    if module.first().is_some_and(|m| m == "bin") {
        module.clear();
    }
    Some((src, module))
}

/// The file of a module path in a crate: the longest prefix that is one.
fn rust_file(src: &Path, path: &[String], set: &HashSet<&Path>) -> Option<PathBuf> {
    for n in (0..=path.len()).rev() {
        let base: PathBuf = std::iter::once(src.to_path_buf())
            .chain(path[..n].iter().map(PathBuf::from))
            .collect();
        let candidates = if n == 0 {
            vec![src.join("lib.rs"), src.join("main.rs")]
        } else {
            vec![base.with_extension("rs"), base.join("mod.rs")]
        };
        if let Some(f) = first_existing(candidates, set) {
            return Some(f);
        }
    }
    None
}

/// `a::{b, c::{d, e}}` → `a::b`, `a::c::d`, `a::c::e`.
fn expand(tree: &str) -> Vec<String> {
    expand_named(tree)
        .into_iter()
        .map(|(path, _)| path)
        .collect()
}

/// The same, each path with the name it is given: `a::b as c` → `a::b`,
/// `c`.
fn expand_named(tree: &str) -> Vec<(String, String)> {
    let tree = tree.trim();
    let Some(open) = tree.find('{') else {
        let (path, name) = match tree.split_once(" as ") {
            Some((path, name)) => (path.trim(), name.trim()),
            None => (tree, tree.rsplit("::").next().unwrap_or(tree)),
        };
        return vec![(path.to_owned(), name.to_owned())];
    };
    let prefix = tree[..open].trim_end_matches("::").trim();
    let inner = tree[open + 1..].trim_end().trim_end_matches('}');
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0, 0);
    for (i, c) in inner.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&inner[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&inner[start..]);
    parts
        .into_iter()
        .filter(|p| !p.trim().is_empty())
        .flat_map(expand_named)
        .map(|(p, name)| {
            if p == "self" {
                let last = prefix.rsplit("::").next().unwrap_or(prefix);
                let name = if name == "self" {
                    last.to_owned()
                } else {
                    name
                };
                (prefix.to_owned(), name)
            } else if prefix.is_empty() {
                (p, name)
            } else {
                (format!("{prefix}::{p}"), name)
            }
        })
        .collect()
}

static RUST_MOD: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;")
});
static RUST_USE: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(r"(?s)(?:^|\n)\s*(?:pub(?:\([^)]*\))?\s+)?use\s+([^;]+);")
});

fn rust_uses(
    rel: &Path,
    text: &str,
    crates: &HashMap<String, Crate>,
    set: &HashSet<&Path>,
) -> Vec<PathBuf> {
    // A test or an example is outside of the `src` of its crate: there,
    // `crate` is the file itself, and only the other crates are followed.
    let (src, module) = rust_module(rel).unzip();
    let mut out = Vec::new();
    // `mod x;`: a file next to this one, or in its folder.
    let dir = rel.parent().unwrap_or(Path::new(""));
    let stem = rel.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let child_dir = if matches!(stem, "mod" | "lib" | "main") {
        dir.to_path_buf()
    } else {
        dir.join(stem)
    };
    for line in text.lines() {
        if let Some(c) = RUST_MOD.captures(line) {
            let name = &c[1];
            if let Some(f) = first_existing(
                [
                    child_dir.join(format!("{name}.rs")),
                    child_dir.join(name).join("mod.rs"),
                ],
                set,
            ) {
                out.push(f);
            }
        }
    }
    for c in RUST_USE.captures_iter(text) {
        for path in expand(&c[1]) {
            let segments: Vec<String> = path.split("::").map(|s| s.trim().to_owned()).collect();
            let Some(first) = segments.first() else {
                continue;
            };
            let own = matches!(first.as_str(), "crate" | "self" | "super");
            if !own {
                out.extend(from_crate(&segments, crates, set));
                continue;
            }
            let (Some(src), Some(module)) = (&src, &module) else {
                continue;
            };
            let (base, rest): (PathBuf, Vec<String>) = match first.as_str() {
                "crate" => (src.clone(), segments[1..].to_vec()),
                "self" => (
                    src.clone(),
                    module
                        .iter()
                        .cloned()
                        .chain(segments[1..].iter().cloned())
                        .collect(),
                ),
                _ => {
                    let mut m = module.clone();
                    let mut rest = &segments[..];
                    while rest.first().is_some_and(|s| s == "super") {
                        m.pop();
                        rest = &rest[1..];
                    }
                    (
                        src.clone(),
                        m.into_iter().chain(rest.iter().cloned()).collect(),
                    )
                }
            };
            if let Some(f) = rust_file(&base, &rest, set) {
                out.push(f);
            }
        }
    }
    out
}

// ── JavaScript and TypeScript ───────────────────────────────────────────

static JS_IMPORT: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(r#"(?:\bfrom\s*|\bimport\s*\(?\s*|\brequire\s*\(\s*)["']([^"'\n]+)["']"#)
});

fn js_uses(rel: &Path, text: &str, set: &HashSet<&Path>) -> Vec<PathBuf> {
    let dir = rel.parent().unwrap_or(Path::new(""));
    let mut out = Vec::new();
    for c in JS_IMPORT.captures_iter(text) {
        let spec = &c[1];
        let base = if spec.starts_with("./") || spec.starts_with("../") {
            dir.join(spec)
        } else if let Some(rest) = spec.strip_prefix("@/").or_else(|| spec.strip_prefix("~/")) {
            PathBuf::from("src").join(rest)
        } else {
            continue; // A package.
        };
        let exts = ["ts", "tsx", "js", "jsx", "mjs", "cjs", "vue", "svelte"];
        let mut candidates = vec![base.clone()];
        candidates.extend(
            exts.iter()
                .map(|e| PathBuf::from(format!("{}.{e}", base.display()))),
        );
        candidates.extend(exts.iter().map(|e| base.join(format!("index.{e}"))));
        // `./x.js` written for a `./x.ts`.
        if let Some(stem) = base
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| matches!(*e, "js" | "mjs" | "cjs"))
        {
            let _ = stem;
            candidates.extend(["ts", "tsx"].iter().map(|e| base.with_extension(e)));
        }
        if let Some(f) = first_existing(candidates, set) {
            out.push(f);
        }
    }
    out
}

// ── Rythme ──────────────────────────────────────────────────────────────

/// `use shapes/circle as round`, `use "My Tools.ry" as tools`: a path from
/// the folder of the file.
static RYTHME_USE: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r##"(?m)^use\s+(?:"([^"\n]+)"|([^\s"#]+))"##));

/// A project of Rythme: what its `rythme.toml` says.
#[derive(Default)]
struct RythmeProject {
    /// Its folder, relative to the root.
    dir: PathBuf,
    name: String,
    /// The program that `use name` gives.
    entry: Option<String>,
    /// The packages taken from a folder, each with its own.
    packages: Vec<(String, PathBuf)>,
}

/// `name = "shop"`, `tools = { path = "../tools" }`.
static RYTHME_KEY: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(r#"^\s*"?([\w-]+)"?\s*=\s*(?:\{.*\bpath\s*=\s*)?["']([^"']*)["']"#)
});

/// The projects of Rythme among `files`, the deepest first.
fn rythme_projects(root: &Path, files: &[PathBuf]) -> Vec<RythmeProject> {
    let mut out: Vec<RythmeProject> = files
        .iter()
        .filter(|f| f.file_name().is_some_and(|name| name == "rythme.toml"))
        .map(|f| {
            let text = std::fs::read_to_string(root.join(f)).unwrap_or_default();
            let mut p = RythmeProject {
                dir: f.parent().unwrap_or(Path::new("")).to_path_buf(),
                ..RythmeProject::default()
            };
            let mut table = "";
            for line in text.lines() {
                if let Some(name) = line.trim().strip_prefix('[') {
                    table = name.split(']').next().unwrap_or_default().trim();
                    continue;
                }
                let Some(c) = RYTHME_KEY.captures(line) else {
                    continue;
                };
                let (key, value) = (&c[1], &c[2]);
                match (table, key) {
                    ("", "name") => p.name = value.to_owned(),
                    ("", "entry") => p.entry = Some(value.to_owned()),
                    ("dependencies", _) if c[0].contains('{') => {
                        let dir = normalize(&p.dir.join(value));
                        p.packages.extend(dir.map(|dir| (key.to_owned(), dir)));
                    }
                    _ => {}
                }
            }
            p
        })
        .collect();
    out.sort_by_key(|p| std::cmp::Reverse(p.dir.components().count()));
    out
}

/// The file `written` names in a package: the project itself, or one it
/// takes from a folder. Those downloaded are not in the folder read.
fn rythme_package(
    rel: &Path,
    written: &str,
    projects: &[RythmeProject],
    set: &HashSet<&Path>,
) -> Option<PathBuf> {
    let project = projects.iter().find(|p| rel.starts_with(&p.dir))?;
    let (package, file) = match written.split_once('/') {
        Some((package, file)) => (package, Some(file)),
        None => (written, None),
    };
    let dir = if package == project.name {
        &project.dir
    } else {
        &project.packages.iter().find(|(n, _)| n == package)?.1
    };
    let Some(file) = file else {
        let own = projects.iter().find(|p| p.dir == *dir)?;
        let entry = own.entry.as_deref().unwrap_or("src/main.ry");
        return first_existing([dir.join(entry)], set);
    };
    let base = dir.join("src").join(file);
    let named = PathBuf::from(format!("{}.ry", base.display()));
    first_existing([base, named], set)
}

fn rythme_uses(
    rel: &Path,
    text: &str,
    projects: &[RythmeProject],
    set: &HashSet<&Path>,
) -> Vec<PathBuf> {
    let dir = rel.parent().unwrap_or(Path::new(""));
    RYTHME_USE
        .captures_iter(text)
        .filter_map(|c| {
            let written = c.get(1).or_else(|| c.get(2))?.as_str();
            let base = dir.join(written);
            let named = PathBuf::from(format!("{}.ry", base.display()));
            // Beside the file first, as Rythme does.
            first_existing([base, named], set)
                .or_else(|| rythme_package(rel, written, projects, set))
        })
        .collect()
}

// ── Python ──────────────────────────────────────────────────────────────

// The names come after `import` up to the end of the line, or between
// parentheses over several ones, where a comment may follow each.
static PY_FROM: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(
        r"(?m)^[ \t]*from[ \t]+(\.*)[ \t]*([\w.]*)[ \t]+import[ \t]*(\((?:[^)#]|#[^\n]*)*\)|(?:[^\n\\#(;]|\\\r?\n)+)",
    )
});
static PY_IMPORT: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"(?m)^[ \t]*import[ \t]+([\w., \t]+)"));

/// The names in what [`PY_FROM`] took after `import`, without their `as`.
fn python_names(list: &str) -> Vec<&str> {
    list.trim()
        .trim_matches(['(', ')'])
        .lines()
        .map(|line| line.split('#').next().unwrap_or(line))
        .flat_map(|line| line.split(','))
        .filter_map(|name| name.split_whitespace().find(|word| *word != "\\"))
        .filter(|name| *name != "*")
        .collect()
}

/// Where Python looks for the modules a file names: beside its package (the
/// folder of a script is one such place), then in the folders above it, up
/// to the project; in each, its `src` too.
fn python_roots(rel: &Path, set: &HashSet<&Path>) -> Vec<PathBuf> {
    let mut top = rel.parent().unwrap_or(Path::new(""));
    while set.contains(top.join("__init__.py").as_path())
        && let Some(above) = top.parent()
    {
        top = above;
    }
    top.ancestors()
        .flat_map(|dir| [dir.to_path_buf(), dir.join("src")])
        .collect()
}

fn python_uses(rel: &Path, text: &str, set: &HashSet<&Path>) -> Vec<PathBuf> {
    let dir = rel.parent().unwrap_or(Path::new(""));
    let module = |base: PathBuf, dotted: &str| -> Option<PathBuf> {
        let path: PathBuf = std::iter::once(base)
            .chain(
                dotted
                    .split('.')
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from),
            )
            .collect();
        first_existing([path.with_extension("py"), path.join("__init__.py")], set)
    };
    let roots = python_roots(rel, set);
    let mut out = Vec::new();
    for c in PY_FROM.captures_iter(text) {
        let dots = c[1].len();
        let name = &c[2];
        let bases: Vec<PathBuf> = if dots > 0 {
            let mut b = dir.to_path_buf();
            for _ in 1..dots {
                b.push("..");
            }
            vec![b]
        } else {
            roots.clone()
        };
        for base in bases {
            // `from . import x` and `from a import b`: b may be a module.
            let before = out.len();
            for item in python_names(&c[3]) {
                out.extend(module(base.clone(), &format!("{name}.{item}")));
            }
            if out.len() == before {
                out.extend(module(base, name));
            }
            if out.len() > before {
                break;
            }
        }
    }
    for c in PY_IMPORT.captures_iter(text) {
        for name in c[1].split(',') {
            let name = name.split_whitespace().next().unwrap_or("");
            out.extend(roots.iter().find_map(|base| module(base.clone(), name)));
        }
    }
    out
}

// ── Go ──────────────────────────────────────────────────────────────────

static GO_IMPORT: LazyLock<Regex> = LazyLock::new(|| crate::pattern::fixed(r#""([^"\n]+)""#));

/// The files of each package of Go, by its folder, without those of its
/// tests.
fn go_packages(files: &[PathBuf]) -> HashMap<&Path, Vec<&PathBuf>> {
    let mut packages: HashMap<&Path, Vec<&PathBuf>> = HashMap::new();
    for file in files {
        let go = file.extension().is_some_and(|e| e == "go");
        if go && !file.to_string_lossy().ends_with("_test.go") {
            let folder = file.parent().unwrap_or(Path::new(""));
            packages.entry(folder).or_default().push(file);
        }
    }
    packages
}

fn go_uses(
    rel: &Path,
    text: &str,
    modules: &[crate::go::Module],
    packages: &HashMap<&Path, Vec<&PathBuf>>,
) -> Vec<PathBuf> {
    // The import lines: `import "x"` and the block `import ( … )`.
    let mut specs = Vec::new();
    let mut block = false;
    for line in text.lines() {
        // An import kept in a comment is not one. No path holds `//`.
        let l = line.split("//").next().unwrap_or(line).trim();
        if block {
            if l.starts_with(')') {
                block = false;
                continue;
            }
            specs.extend(GO_IMPORT.captures_iter(l).map(|c| c[1].to_owned()));
        } else if let Some(rest) = l.strip_prefix("import") {
            if rest.trim_start().starts_with('(') {
                block = true;
            } else {
                specs.extend(GO_IMPORT.captures_iter(rest).map(|c| c[1].to_owned()));
            }
        }
    }
    let own_dir = rel.parent().unwrap_or(Path::new(""));
    let mut out = Vec::new();
    for spec in specs {
        let Some(dir) = crate::go::folder_of(&spec, modules) else {
            continue;
        };
        if dir == own_dir {
            continue;
        }
        let package = packages.get(dir.as_path()).into_iter().flatten();
        out.extend(package.map(|file| (*file).clone()));
    }
    out
}

// ── C and C++ ───────────────────────────────────────────────────────────

static C_INCLUDE: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r#"(?m)^\s*#\s*include\s*"([^"]+)""#));

fn c_uses(rel: &Path, text: &str, set: &HashSet<&Path>) -> Vec<PathBuf> {
    let dir = rel.parent().unwrap_or(Path::new(""));
    C_INCLUDE
        .captures_iter(text)
        .filter_map(|c| {
            let spec = &c[1];
            first_existing(
                [
                    dir.join(spec),
                    PathBuf::from(spec),
                    Path::new("include").join(spec),
                    Path::new("src").join(spec),
                ],
                set,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("vyron-graph-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (path, text) in files {
            let p = root.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        root
    }

    fn edges(g: &Graph) -> Vec<(String, String)> {
        g.edges
            .iter()
            .map(|&(a, b)| {
                (
                    g.nodes[a].file.to_string_lossy().replace('\\', "/"),
                    g.nodes[b].file.to_string_lossy().replace('\\', "/"),
                )
            })
            .collect()
    }

    fn has(g: &Graph, a: &str, b: &str) -> bool {
        edges(g).contains(&(a.to_owned(), b.to_owned()))
    }

    #[test]
    fn expands_the_use_trees() {
        assert_eq!(
            expand("crate::a::{b, c::{d, e as f}, self}"),
            [
                "crate::a::b",
                "crate::a::c::d",
                "crate::a::c::e",
                "crate::a"
            ]
        );
        assert_eq!(expand("std::io"), ["std::io"]);
    }

    #[test]
    fn the_tests_of_a_rust_crate_use_its_files() {
        let root = project(&[
            ("core/Cargo.toml", "[package]\nname = \"my-core\"\n"),
            (
                "core/src/lib.rs",
                "mod cart;\npub mod text;\npub use cart::{Cart, total as sum};\n",
            ),
            ("core/src/cart.rs", "pub struct Cart;\n"),
            ("core/src/text.rs", "pub fn plain() {}\n"),
            ("core/tests/cart.rs", "use my_core::{Cart, sum};\n"),
            (
                "core/tests/all/main.rs",
                "mod common;\nuse my_core::text;\n",
            ),
            ("core/tests/all/common.rs", "use crate::other;\n"),
            ("app/Cargo.toml", "[package]\nname = \"app\"\n"),
            ("app/src/lib.rs", "pub use my_core::text as words;\n"),
            ("app/examples/show.rs", "use app::words;\n"),
        ]);
        let g = build(&root, &Exclude::default(), &AtomicBool::new(false));
        // By the name the root of the crate gives, and by the module.
        assert!(has(&g, "core/tests/cart.rs", "core/src/cart.rs"));
        assert!(has(&g, "core/tests/cart.rs", "core/src/lib.rs"));
        assert!(has(&g, "core/tests/all/main.rs", "core/src/text.rs"));
        assert!(has(
            &g,
            "core/tests/all/main.rs",
            "core/tests/all/common.rs"
        ));
        assert!(!has(&g, "core/tests/all/main.rs", "core/src/cart.rs"));
        // What a crate gives of another comes from it.
        assert!(has(&g, "app/examples/show.rs", "core/src/text.rs"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_project_too_big_says_how_many_files_are_left_out() {
        let root = project(&[
            ("a.py", "import c\nimport b\nimport d\n"),
            ("b.py", ""),
            ("c.py", "import b\n"),
            ("d.py", ""),
            ("notes.md", "not code\n"),
        ]);
        let read = |most| of_first(&root, most, &Exclude::default(), &AtomicBool::new(false));
        let whole = read(4);
        assert_eq!((whole.nodes.len(), whole.left_out), (4, 0));
        assert_eq!(whole.edges, [(0, 1), (0, 2), (0, 3), (2, 1)]);
        let cut = read(3);
        assert_eq!((cut.nodes.len(), cut.left_out), (3, 1));
        assert_eq!(cut.edges, [(0, 1), (0, 2), (2, 1)]);
        assert_eq!(cut.by_folder().0.left_out, 1);
        // Stopped, it gives nothing rather than wrong numbers.
        let stopped = build(&root, &Exclude::default(), &AtomicBool::new(true));
        assert!(stopped.nodes.is_empty() && stopped.edges.is_empty());
    }

    #[test]
    fn reads_a_rust_workspace() {
        let root = project(&[
            ("Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n"),
            ("crates/core/Cargo.toml", "[package]\nname = \"my-core\"\n"),
            ("crates/core/src/lib.rs", "pub mod text;\nmod util;\n"),
            (
                "crates/core/src/text.rs",
                "use crate::util::clean;\nuse super::util;\n",
            ),
            (
                "crates/core/src/util/mod.rs",
                "pub fn clean() {}\nmod deep;\n",
            ),
            ("crates/core/src/util/deep.rs", "use crate::{text, util};\n"),
            ("crates/app/Cargo.toml", "[package]\nname = \"app\"\n"),
            (
                "crates/app/src/main.rs",
                "use my_core::text::Text;\nuse std::io;\n",
            ),
        ]);
        let g = build(&root, &Exclude::default(), &AtomicBool::new(false));
        assert!(has(&g, "crates/core/src/lib.rs", "crates/core/src/text.rs"));
        assert!(has(
            &g,
            "crates/core/src/lib.rs",
            "crates/core/src/util/mod.rs"
        ));
        assert!(has(
            &g,
            "crates/core/src/text.rs",
            "crates/core/src/util/mod.rs"
        ));
        assert!(has(
            &g,
            "crates/core/src/util/mod.rs",
            "crates/core/src/util/deep.rs"
        ));
        assert!(has(
            &g,
            "crates/core/src/util/deep.rs",
            "crates/core/src/text.rs"
        ));
        assert!(has(&g, "crates/app/src/main.rs", "crates/core/src/text.rs"));
        // text → util → deep → text: a circle, but in Rust that is fine.
        assert!(g.cycles().is_empty(), "{:?}", edges(&g));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_rythme() {
        let root = project(&[
            (
                "src/main.ry",
                "use shapes/circle as round\nuse ../lib/tools # tools\nuse \"My Tools.ry\" as mine\nuse \"old\"\nprint(\"use nothing\")\n",
            ),
            ("src/shapes/circle.ry", "fn area(r) = r\n"),
            ("src/My Tools.ry", "x = 1\n"),
            ("src/old.ry", "y = 1\n"),
            ("src/nothing.ry", "z = 1\n"),
            ("lib/tools.ry", "t = 1\n"),
        ]);
        let g = build(&root, &Exclude::default(), &AtomicBool::new(false));
        for b in [
            "src/shapes/circle.ry",
            "src/My Tools.ry",
            "src/old.ry",
            "lib/tools.ry",
        ] {
            assert!(has(&g, "src/main.ry", b), "{b}: {:?}", edges(&g));
        }
        assert_eq!(g.edges.len(), 4);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rythme_reaches_the_files_of_its_project_and_of_its_packages() {
        let root = project(&[
            (
                "shop/rythme.toml",
                "name = \"shop\" # ours\nversion = \"0.1.0\"\n\n[dependencies]\ntools = { path = \"../tools\" }\nplot = { version = \"^1.2.0\" }\nwords = { path = \"../words\" }\n",
            ),
            ("shop/src/main.ry", "use cart\nuse tools\nuse plot/draw\n"),
            (
                "shop/src/cart.ry",
                "use tools/round/up as up\nuse words/names\n",
            ),
            // Beside the file comes first.
            ("shop/tests/cart_test.ry", "use shop/cart\nuse helper\n"),
            ("shop/tests/helper.ry", "x = 1\n"),
            (
                "tools/rythme.toml",
                "name = \"tools\"\nentry = \"tools.ry\"\n",
            ),
            ("tools/tools.ry", "t = 1\n"),
            ("tools/src/round/up.ry", "fn up(x) = x\n"),
            ("words/src/names.ry", "n = 1\n"),
        ]);
        let g = build(&root, &Exclude::default(), &AtomicBool::new(false));
        for (a, b) in [
            ("shop/src/main.ry", "shop/src/cart.ry"),
            ("shop/src/main.ry", "tools/tools.ry"),
            ("shop/src/cart.ry", "tools/src/round/up.ry"),
            ("shop/src/cart.ry", "words/src/names.ry"),
            ("shop/tests/cart_test.ry", "shop/src/cart.ry"),
            ("shop/tests/cart_test.ry", "shop/tests/helper.ry"),
        ] {
            assert!(has(&g, a, b), "{a} -> {b}: {:?}", edges(&g));
        }
        assert_eq!(g.edges.len(), 6, "{:?}", edges(&g));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_javascript_python_go_and_c() {
        let root = project(&[
            (
                "src/app.ts",
                "import { a } from './lib/a';\nimport b from \"../shared/b.js\";\nconst c = require('./c');\nimport React from 'react';\nimport('@/lazy');\n",
            ),
            ("src/lib/a.ts", "export const a = 1;\n"),
            ("shared/b.ts", "export default 2;\n"),
            ("src/c/index.js", "module.exports = 3;\n"),
            ("src/lazy.tsx", "export {};\n"),
            ("pkg/__init__.py", ""),
            (
                "pkg/core.py",
                "from . import util\nfrom .models import User\nimport os\n",
            ),
            ("pkg/util.py", ""),
            ("pkg/models.py", ""),
            (
                "main.py",
                "from pkg.core import run\nimport pkg.util as u\n",
            ),
            ("go.mod", "module example.com/shop\n\ngo 1.23\n"),
            (
                "cmd/main.go",
                "package main\n\nimport (\n\t\"fmt\"\n\tdb \"example.com/shop/internal/db\"\n)\n",
            ),
            ("internal/db/db.go", "package db\n"),
            ("internal/db/db_test.go", "package db\n"),
            // A module of its own, in a folder: each may use the other.
            (
                "tools/go.mod",
                "module \"example.com/shop/tools\" // the tools\n\ngo 1.23\n",
            ),
            (
                "tools/list/list.go",
                "package list\n\nimport (\n\t// \"example.com/shop/old\"\n\t\"example.com/shop/internal/db\"\n)\n",
            ),
            (
                "tools/main.go",
                "package main\n\nimport \"example.com/shop/tools/list\"\n",
            ),
            ("old/old.go", "package old\n"),
            ("src/x.c", "#include \"x.h\"\n#include <stdio.h>\n"),
            ("src/x.h", ""),
        ]);
        let g = build(&root, &Exclude::default(), &AtomicBool::new(false));
        for (a, b) in [
            ("src/app.ts", "src/lib/a.ts"),
            ("src/app.ts", "shared/b.ts"),
            ("src/app.ts", "src/c/index.js"),
            ("src/app.ts", "src/lazy.tsx"),
            ("pkg/core.py", "pkg/util.py"),
            ("pkg/core.py", "pkg/models.py"),
            ("main.py", "pkg/core.py"),
            ("main.py", "pkg/util.py"),
            ("cmd/main.go", "internal/db/db.go"),
            ("tools/main.go", "tools/list/list.go"),
            ("tools/list/list.go", "internal/db/db.go"),
            ("src/x.c", "src/x.h"),
        ] {
            assert!(has(&g, a, b), "{a} → {b}: {:?}", edges(&g));
        }
        assert!(!has(&g, "cmd/main.go", "internal/db/db_test.go"));
        assert!(!has(&g, "tools/list/list.go", "old/old.go"));
        assert!(g.cycles().is_empty());
        let (folders, of) = g.by_folder();
        // In JavaScript, a circle is one.
        let root2 = project(&[
            ("a.js", "import './b';\n"),
            ("b.js", "import './c.js';\n"),
            ("c.js", "import './a.js';\n"),
            ("d.js", "import './a.js';\n"),
        ]);
        let g2 = build(&root2, &Exclude::default(), &AtomicBool::new(false));
        assert_eq!(g2.cycles().len(), 1, "{:?}", edges(&g2));
        assert_eq!(g2.cycles()[0].len(), 3);
        let _ = std::fs::remove_dir_all(&root2);
        assert_eq!(of.len(), g.nodes.len());
        assert!(folders.nodes.iter().any(|n| n.file == Path::new("pkg")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn python_finds_what_a_person_and_its_formatter_write() {
        let root = project(&[
            ("shop/__init__.py", ""),
            ("shop/cart.py", ""),
            ("shop/price.py", ""),
            ("shop/stock/__init__.py", ""),
            (
                "shop/stock/count.py",
                "from .. import (  # two of them (and no more)\n    cart,\n    price as p,  # the price (in euros)\n)\nfrom ..cart import Cart, \\\n    total\n",
            ),
            // The folder of a script comes first, before that of the project.
            ("scripts/report.py", "import helper\nimport os, helper\n"),
            ("scripts/helper.py", "from shop import cart\n"),
            ("helper.py", ""),
            // A service with its own packages, in a bigger project.
            (
                "services/api/tests/test_app.py",
                "from app.routes import home\nfrom shared import tools\n",
            ),
            ("services/api/app/routes.py", ""),
            ("services/api/src/shared/tools.py", ""),
        ]);
        let g = build(&root, &Exclude::default(), &AtomicBool::new(false));
        let mut wanted: Vec<(String, String)> = [
            ("shop/stock/count.py", "shop/cart.py"),
            ("shop/stock/count.py", "shop/price.py"),
            ("scripts/report.py", "scripts/helper.py"),
            ("scripts/helper.py", "shop/cart.py"),
            (
                "services/api/tests/test_app.py",
                "services/api/app/routes.py",
            ),
            (
                "services/api/tests/test_app.py",
                "services/api/src/shared/tools.py",
            ),
        ]
        .map(|(a, b)| (a.to_owned(), b.to_owned()))
        .into();
        let mut found = edges(&g);
        wanted.sort();
        found.sort();
        assert_eq!(found, wanted);
        let _ = std::fs::remove_dir_all(&root);
    }
}
