//! Repo Weight: what makes a Git repository heavy, its whole history
//! counted — the files that weigh the most on disk, those deleted long ago
//! that every clone still downloads, the build folders committed by
//! mistake, the binaries that would be better in Git LFS — and what to do
//! about each.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_git::Repo;

/// A file, every version of it the history keeps.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    /// Its path from the root of the repository.
    pub path: String,
    /// How many different versions the history keeps.
    pub versions: usize,
    /// Their size once unpacked, all together.
    pub size: u64,
    /// What they take in `.git`, compressed and delta-packed.
    pub disk: u64,
    /// The biggest version.
    pub biggest: u64,
    /// Its size now, when it is still in HEAD.
    pub now: Option<u64>,
    /// Whether it is not text.
    pub binary: bool,
    /// Whether it is built or downloaded rather than written (a
    /// `node_modules`, `target`, `dist` folder, a `.pyc`…).
    pub generated: bool,
    /// Whether `.gitignore` says to leave it out though it is tracked.
    pub ignored: bool,
    /// Whether Git LFS keeps it.
    pub lfs: bool,
    /// The commit that brought it in, for the heaviest files.
    pub added: Option<Event>,
    /// The commit that deleted it, for the heaviest files gone.
    pub removed: Option<Event>,
}

/// A commit, said briefly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// Its short hash.
    pub short: String,
    /// Who wrote it.
    pub author: String,
    /// When, in seconds since 1970.
    pub at: i64,
    /// Its first line.
    pub subject: String,
}

/// The weight of a kind of file or of a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Share {
    /// `.png`, `assets/`…
    pub name: String,
    /// How many files.
    pub files: usize,
    /// What they take in `.git`.
    pub disk: u64,
    /// What is still in HEAD, unpacked.
    pub now: u64,
}

/// Something that could make the repository lighter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Advice {
    /// Files deleted from the code that the history still holds.
    Gone {
        /// Their paths, the heaviest first.
        paths: Vec<String>,
        /// What they take.
        disk: u64,
    },
    /// A build or dependency folder that was committed.
    Generated {
        /// The folder (`web/node_modules`).
        folder: String,
        /// What it takes.
        disk: u64,
        /// Whether it is still tracked.
        now: bool,
    },
    /// Big binaries of one kind that Git LFS would keep better.
    Lfs {
        /// Their extension, without the dot.
        ext: String,
        /// How many.
        files: usize,
        /// What they take.
        disk: u64,
    },
    /// A binary changed often: each version is a whole new copy.
    Churn {
        /// The file.
        path: String,
        /// How many versions.
        versions: usize,
        /// What they take.
        disk: u64,
    },
    /// Files tracked though `.gitignore` leaves them out.
    Ignored {
        /// Their paths.
        paths: Vec<String>,
    },
    /// Many loose objects, or garbage: `git gc` would pack them.
    Pack {
        /// How many loose objects.
        loose: u64,
        /// What they take.
        bytes: u64,
    },
}

impl Advice {
    /// What following it could save, as far as can be told.
    pub fn saves(&self) -> u64 {
        match self {
            Advice::Gone { disk, .. }
            | Advice::Generated { disk, .. }
            | Advice::Lfs { disk, .. }
            | Advice::Churn { disk, .. } => *disk,
            Advice::Ignored { .. } => 0,
            Advice::Pack { bytes, .. } => bytes / 2,
        }
    }

    /// The commands that follow it, to copy into a terminal.
    pub fn commands(&self) -> String {
        match self {
            Advice::Gone { paths, .. } => {
                let mut s = String::from("git filter-repo --invert-paths");
                for p in paths {
                    s.push_str(" --path ");
                    s.push_str(&quote(p));
                }
                s
            }
            Advice::Generated { folder, now, .. } => {
                let purge = format!(
                    "git filter-repo --invert-paths --path {}",
                    quote(&format!("{folder}/"))
                );
                if *now {
                    format!(
                        "git rm -r --cached -- {}\necho {} >> .gitignore\n{purge}",
                        quote(folder),
                        quote(&format!("/{folder}/"))
                    )
                } else {
                    purge
                }
            }
            Advice::Lfs { ext, .. } => format!(
                "git lfs track \"*.{ext}\"\ngit lfs migrate import --everything --include=\"*.{ext}\""
            ),
            Advice::Churn { path, .. } => format!(
                "git lfs migrate import --everything --include={}",
                quote(path)
            ),
            Advice::Ignored { paths } => {
                let mut s = String::from("git rm --cached --");
                for p in paths {
                    s.push(' ');
                    s.push_str(&quote(p));
                }
                s
            }
            Advice::Pack { .. } => "git gc".to_owned(),
        }
    }

    /// Whether following it rewrites the history (every clone must then
    /// be made again).
    pub fn rewrites(&self) -> bool {
        match self {
            Advice::Gone { .. }
            | Advice::Generated { .. }
            | Advice::Lfs { .. }
            | Advice::Churn { .. } => true,
            Advice::Ignored { .. } | Advice::Pack { .. } => false,
        }
    }
}

/// A path for a shell, quoted when it needs to be.
fn quote(path: &str) -> String {
    let plain = path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+@".contains(c));
    if plain && !path.is_empty() {
        path.to_owned()
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

/// Everything read about the repository.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Weight {
    /// The root of its working tree.
    pub root: PathBuf,
    /// What `.git` takes on disk, everything in it.
    pub git_dir: u64,
    /// What the packs take.
    pub packed: u64,
    /// How many packs.
    pub packs: u64,
    /// How many loose objects.
    pub loose: u64,
    /// What they take.
    pub loose_bytes: u64,
    /// How many commits the branches and tags reach.
    pub commits: usize,
    /// What the files of HEAD weigh, unpacked.
    pub head: u64,
    /// How many files HEAD has.
    pub head_files: usize,
    /// What every version of every file takes in `.git`.
    pub history: u64,
    /// What the files no longer in HEAD take.
    pub gone: u64,
    /// What the objects no branch or tag reaches take.
    pub unreachable: u64,
    /// Whether the clone is shallow (its history cut).
    pub shallow: bool,
    /// The files, the heaviest first.
    pub files: Vec<File>,
    /// The weight of each kind of file, the heaviest first.
    pub kinds: Vec<Share>,
    /// The weight of each folder at the top, the heaviest first.
    pub folders: Vec<Share>,
    /// What could make it lighter, what saves the most first.
    pub advice: Vec<Advice>,
}

/// Extensions of files that are not text.
const BINARY: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "icns", "tif", "tiff", "psd", "ai",
    "sketch", "fig", "xcf", "blend", "fbx", "obj", "glb", "gltf", "stl", "3ds", "mp3", "wav",
    "ogg", "flac", "aac", "m4a", "mp4", "mov", "avi", "mkv", "webm", "pdf", "doc", "docx", "xls",
    "xlsx", "ppt", "pptx", "odt", "ods", "zip", "gz", "tgz", "bz2", "xz", "7z", "rar", "tar",
    "jar", "war", "dmg", "iso", "exe", "dll", "so", "dylib", "a", "lib", "o", "class", "pyc",
    "wasm", "bin", "dat", "db", "sqlite", "sqlite3", "ttf", "otf", "woff", "woff2", "eot", "apk",
    "ipa", "deb", "rpm", "msi", "node", "pdb", "onnx", "pt", "pth", "h5", "pkl", "npy", "npz",
    "parquet", "avro",
];

/// Folders that hold what is built or downloaded.
const GENERATED_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    ".venv",
    "venv",
    "__pycache__",
    "bower_components",
    ".next",
    ".nuxt",
    ".svelte-kit",
    "coverage",
    ".gradle",
    ".pytest_cache",
    ".mypy_cache",
    ".tox",
    "Pods",
    "DerivedData",
];

/// Files made by tools, wherever they are.
const GENERATED_FILES: &[&str] = &[".DS_Store", "Thumbs.db", "desktop.ini"];

/// Extensions of files made by compilers.
const GENERATED_EXTS: &[&str] = &[
    "pyc", "pyo", "o", "obj", "class", "dll", "so", "dylib", "exe",
];

/// The extension of a path, lower case, without the dot.
fn ext(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((stem, e)) if !stem.is_empty() => e.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// The build or dependency folder a path is in (`web/node_modules`).
pub fn generated_folder(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').collect();
    let dirs = &parts[..parts.len().saturating_sub(1)];
    dirs.iter()
        .position(|d| GENERATED_DIRS.contains(d))
        .map(|i| dirs[..=i].join("/"))
}

/// Whether a path is built or downloaded rather than written.
pub fn is_generated(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    generated_folder(path).is_some()
        || GENERATED_FILES.contains(&name)
        || GENERATED_EXTS.contains(&ext(path).as_str())
}

/// Whether a path names a file that is not text.
pub fn is_binary(path: &str) -> bool {
    BINARY.contains(&ext(path).as_str())
}

/// What `git cat-file --batch-check` says of one object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Object {
    kind: u8,
    size: u64,
    disk: u64,
}

const COMMIT: u8 = b'c';
const BLOB: u8 = b'b';

/// Reads `<hash> <type> <size> <disk>` lines.
fn objects(text: &str) -> HashMap<String, Object> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.split(' ');
            let hash = it.next()?;
            let kind = it.next()?.bytes().next()?;
            let size = it.next()?.parse().ok()?;
            let disk = it.next()?.parse().ok()?;
            Some((hash.to_owned(), Object { kind, size, disk }))
        })
        .collect()
}

/// Reads `git rev-list --objects` lines: the objects reached, and the
/// path each blob was first met at.
fn reached(text: &str) -> (HashSet<String>, HashMap<String, String>) {
    let mut all = HashSet::new();
    let mut paths = HashMap::new();
    for l in text.lines() {
        let (hash, path) = match l.split_once(' ') {
            Some((h, p)) => (h, Some(p)),
            None => (l, None),
        };
        all.insert(hash.to_owned());
        if let Some(p) = path.filter(|p| !p.is_empty()) {
            paths.insert(hash.to_owned(), p.to_owned());
        }
    }
    (all, paths)
}

/// Reads `git ls-tree -r -l -z HEAD`: path → (blob, size).
fn head_tree(raw: &[u8]) -> HashMap<String, (String, u64)> {
    raw.split(|&b| b == 0)
        .filter_map(|entry| {
            let entry = String::from_utf8_lossy(entry);
            let (meta, path) = entry.split_once('\t')?;
            let mut it = meta.split_whitespace();
            let _mode = it.next()?;
            if it.next()? != "blob" {
                return None;
            }
            let hash = it.next()?.to_owned();
            let size = it.next()?.parse().unwrap_or(0);
            Some((path.to_owned(), (hash, size)))
        })
        .collect()
}

/// Reads `git count-objects -v`.
fn counts(text: &str) -> HashMap<String, u64> {
    text.lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            Some((k.trim().to_owned(), v.trim().parse().ok()?))
        })
        .collect()
}

/// The extensions `.gitattributes` gives to Git LFS (`*.psd filter=lfs`).
fn lfs_patterns(attributes: &str) -> Vec<String> {
    attributes
        .lines()
        .filter(|l| l.contains("filter=lfs"))
        .filter_map(|l| l.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

/// Whether a path matches one of the patterns of `.gitattributes`, as far
/// as `*.ext`, `name` and `folder/**` go.
fn matches(path: &str, patterns: &[String]) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    patterns.iter().any(|p| {
        if let Some(e) = p.strip_prefix("*.") {
            name.to_ascii_lowercase()
                .ends_with(&format!(".{}", e.to_ascii_lowercase()))
        } else if let Some(dir) = p.strip_suffix("/**") {
            path.starts_with(&format!("{}/", dir.trim_start_matches('/')))
        } else {
            p.trim_start_matches('/') == path || p == name
        }
    })
}

/// The size of everything under a folder.
fn folder_size(dir: &Path, stop: &AtomicBool) -> u64 {
    let mut total = 0;
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                todo.push(e.path());
            } else {
                total += meta.len();
            }
        }
    }
    total
}

/// The commit that last added (`A`) or deleted (`D`) a path.
fn event(repo: &Repo, path: &str, filter: &str) -> Option<Event> {
    let out = repo
        .output(&[
            "log",
            "--all",
            &format!("--diff-filter={filter}"),
            "--format=%h%x1f%an%x1f%at%x1f%s",
            "--",
            path,
        ])
        .ok()?;
    let text = String::from_utf8_lossy(&out);
    // Added: the oldest; deleted: the newest.
    let line = if filter == "A" {
        text.lines().rfind(|l| !l.is_empty())
    } else {
        text.lines().find(|l| !l.is_empty())
    }?;
    let mut it = line.split('\x1f');
    Some(Event {
        short: it.next()?.to_owned(),
        author: it.next()?.to_owned(),
        at: it.next()?.parse().ok()?,
        subject: it.next().unwrap_or_default().to_owned(),
    })
}

/// How many of the heaviest files get their history told.
const TOLD: usize = 25;

/// Reads the repository `dir` is in. `None` when it is not in one, or
/// when `stop` is set.
pub fn scan(dir: &Path, stop: &AtomicBool) -> Option<Weight> {
    let repo = Repo::discover(dir)?;
    let root = repo.root().to_path_buf();
    let text = |args: &[&str]| -> Option<String> {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        repo.output(args)
            .ok()
            .map(|o| String::from_utf8_lossy(&o).into_owned())
    };
    let all = objects(&text(&[
        "cat-file",
        "--batch-all-objects",
        "--batch-check=%(objectname) %(objecttype) %(objectsize) %(objectsize:disk)",
    ])?);
    let (seen, paths) = reached(&text(&["rev-list", "--objects", "--all"]).unwrap_or_default());
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    let head = repo
        .output(&["ls-tree", "-r", "-l", "-z", "--full-tree", "HEAD"])
        .map(|raw| head_tree(&raw))
        .unwrap_or_default();
    let ignored: HashSet<String> = repo
        .output(&["ls-files", "-ci", "--exclude-standard", "-z"])
        .map(|raw| {
            raw.split(|&b| b == 0)
                .filter(|p| !p.is_empty())
                .map(|p| String::from_utf8_lossy(p).into_owned())
                .collect()
        })
        .unwrap_or_default();
    let count = counts(&text(&["count-objects", "-v"]).unwrap_or_default());
    let shallow =
        text(&["rev-parse", "--is-shallow-repository"]).is_some_and(|s| s.trim() == "true");
    let git_dir = text(&["rev-parse", "--git-common-dir"])
        .map(|s| root.join(s.trim()))
        .unwrap_or_else(|| root.join(".git"));
    let lfs = std::fs::read_to_string(root.join(".gitattributes"))
        .map(|a| lfs_patterns(&a))
        .unwrap_or_default();

    let mut weight = Weight {
        root: root.clone(),
        git_dir: folder_size(&git_dir, stop),
        packed: count.get("size-pack").copied().unwrap_or(0) * 1024,
        packs: count.get("packs").copied().unwrap_or(0),
        loose: count.get("count").copied().unwrap_or(0),
        loose_bytes: count.get("size").copied().unwrap_or(0) * 1024,
        shallow,
        head_files: head.len(),
        head: head.values().map(|(_, s)| s).sum(),
        ..Weight::default()
    };
    let mut by_path: BTreeMap<String, File> = BTreeMap::new();
    for (hash, o) in &all {
        if !seen.contains(hash) {
            weight.unreachable += o.disk;
            continue;
        }
        if o.kind == COMMIT {
            weight.commits += 1;
        }
        if o.kind != BLOB {
            continue;
        }
        weight.history += o.disk;
        let Some(path) = paths.get(hash) else {
            continue;
        };
        let f = by_path.entry(path.clone()).or_insert_with(|| File {
            path: path.clone(),
            versions: 0,
            size: 0,
            disk: 0,
            biggest: 0,
            now: head.get(path).map(|(_, s)| *s),
            binary: is_binary(path),
            generated: is_generated(path),
            ignored: ignored.contains(path),
            lfs: matches(path, &lfs),
            added: None,
            removed: None,
        });
        f.versions += 1;
        f.size += o.size;
        f.disk += o.disk;
        f.biggest = f.biggest.max(o.size);
    }
    // A file of HEAD whose text holds a NUL is not text either.
    for f in by_path.values_mut() {
        if !f.binary && f.now.is_some() && f.biggest > 0 {
            f.binary = has_nul(&root.join(&f.path));
        }
    }
    let mut files: Vec<File> = by_path.into_values().collect();
    files.sort_by(|a, b| b.disk.cmp(&a.disk).then_with(|| a.path.cmp(&b.path)));
    weight.gone = files
        .iter()
        .filter(|f| f.now.is_none())
        .map(|f| f.disk)
        .sum();
    for f in files.iter_mut().take(TOLD) {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        f.added = event(&repo, &f.path, "A");
        if f.now.is_none() {
            f.removed = event(&repo, &f.path, "D");
        }
    }
    weight.kinds = shares(&files, |f| match ext(&f.path) {
        e if e.is_empty() => String::new(),
        e => format!(".{e}"),
    });
    weight.folders = shares(&files, |f| match f.path.split_once('/') {
        Some((dir, _)) => format!("{dir}/"),
        None => String::new(),
    });
    weight.advice = advice(&weight, &files);
    weight.files = files;
    Some(weight)
}

/// Whether the start of a file holds a NUL byte.
fn has_nul(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = [0u8; 8000];
    let n = f.read(&mut head).unwrap_or(0);
    head[..n].contains(&0)
}

/// The files gathered by what `key` gives, the heaviest first.
fn shares(files: &[File], key: impl Fn(&File) -> String) -> Vec<Share> {
    let mut map: HashMap<String, Share> = HashMap::new();
    for f in files {
        let name = key(f);
        let s = map.entry(name.clone()).or_insert_with(|| Share {
            name,
            files: 0,
            disk: 0,
            now: 0,
        });
        s.files += 1;
        s.disk += f.disk;
        s.now += f.now.unwrap_or(0);
    }
    let mut v: Vec<Share> = map.into_values().collect();
    v.sort_by(|a, b| b.disk.cmp(&a.disk).then_with(|| a.name.cmp(&b.name)));
    v
}

/// Below this, a file gone is not worth rewriting the history for.
const GONE_MIN: u64 = 100 * 1024;
/// From this, a binary in HEAD is better in Git LFS.
const LFS_MIN: u64 = 1024 * 1024;
/// From this many versions, a binary is said to churn.
const CHURN_MIN: usize = 3;

/// What could make the repository lighter.
fn advice(w: &Weight, files: &[File]) -> Vec<Advice> {
    let mut out = Vec::new();
    let gone: Vec<&File> = files
        .iter()
        .filter(|f| f.now.is_none() && !f.generated && f.disk >= GONE_MIN)
        .collect();
    if !gone.is_empty() {
        out.push(Advice::Gone {
            paths: gone.iter().take(30).map(|f| f.path.clone()).collect(),
            disk: gone.iter().map(|f| f.disk).sum(),
        });
    }
    let mut folders: BTreeMap<String, (u64, bool)> = BTreeMap::new();
    for f in files {
        if let Some(folder) = generated_folder(&f.path) {
            let e = folders.entry(folder).or_default();
            e.0 += f.disk;
            e.1 |= f.now.is_some();
        }
    }
    for (folder, (disk, now)) in folders {
        out.push(Advice::Generated { folder, disk, now });
    }
    let mut lfs: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    for f in files {
        if f.binary && !f.lfs && !f.generated && f.now.is_some_and(|n| n >= LFS_MIN) {
            let e = lfs.entry(ext(&f.path)).or_default();
            e.0 += 1;
            // A binary packed as a delta of another file looks light; what
            // it is today is what LFS takes out of each new version.
            e.1 += f.disk.max(f.now.unwrap_or(0));
        }
    }
    for (ext, (n, disk)) in lfs {
        if !ext.is_empty() {
            out.push(Advice::Lfs {
                ext,
                files: n,
                disk,
            });
        }
    }
    for f in files {
        if f.binary && !f.lfs && !f.generated && f.versions >= CHURN_MIN && f.disk >= LFS_MIN {
            out.push(Advice::Churn {
                path: f.path.clone(),
                versions: f.versions,
                disk: f.disk,
            });
        }
    }
    let ignored: Vec<String> = files
        .iter()
        .filter(|f| f.ignored && f.now.is_some())
        .map(|f| f.path.clone())
        .collect();
    if !ignored.is_empty() {
        out.push(Advice::Ignored { paths: ignored });
    }
    if w.loose >= 300 || w.packs >= 20 || w.unreachable >= 10 * 1024 * 1024 {
        out.push(Advice::Pack {
            loose: w.loose,
            bytes: w.loose_bytes + w.unreachable,
        });
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.saves()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_is_built_and_what_is_binary() {
        assert_eq!(
            generated_folder("web/node_modules/react/index.js").as_deref(),
            Some("web/node_modules")
        );
        assert_eq!(generated_folder("src/target.rs"), None);
        assert!(is_generated("a/b/.DS_Store"));
        assert!(is_generated("pkg/__pycache__/x.cpython-312.pyc"));
        assert!(!is_generated("src/build.rs"));
        assert!(is_binary("art/Logo.PSD"));
        assert!(!is_binary("README.md"));
        assert_eq!(ext(".gitignore"), "");
    }

    #[test]
    fn reads_what_git_prints() {
        let o = objects("aaa blob 10 7\nbbb commit 200 150\nbad line\n");
        assert_eq!(
            o["aaa"],
            Object {
                kind: BLOB,
                size: 10,
                disk: 7
            }
        );
        assert_eq!(o["bbb"].kind, COMMIT);
        assert_eq!(o.len(), 2);
        let (all, paths) = reached("c1\nt1 \nb1 src/main.rs\nb2 a b.txt\n");
        assert_eq!(all.len(), 4);
        assert_eq!(paths["b2"], "a b.txt");
        assert!(!paths.contains_key("t1"));
        let h = head_tree(b"100644 blob abc 12\tsrc/a.rs\x00040000 tree def -\tsrc\0");
        assert_eq!(h["src/a.rs"], ("abc".to_owned(), 12));
        assert_eq!(h.len(), 1);
        let c = counts("count: 12\nsize: 48\nsize-pack: 2048\n");
        assert_eq!(c["size-pack"], 2048);
        let p = lfs_patterns("*.psd filter=lfs diff=lfs merge=lfs -text\n*.rs text\n");
        assert_eq!(p, vec!["*.psd"]);
        assert!(matches("art/x.PSD", &p));
        assert!(!matches("src/x.rs", &p));
    }

    #[test]
    fn says_what_to_type() {
        let gone = Advice::Gone {
            paths: vec!["big.zip".into(), "my file.psd".into()],
            disk: 10,
        };
        assert_eq!(
            gone.commands(),
            "git filter-repo --invert-paths --path big.zip --path 'my file.psd'"
        );
        assert!(gone.rewrites());
        let g = Advice::Generated {
            folder: "node_modules".into(),
            disk: 5,
            now: true,
        };
        assert!(
            g.commands()
                .starts_with("git rm -r --cached -- node_modules\n")
        );
        assert!(g.commands().contains("/node_modules/"));
        assert_eq!(
            Advice::Lfs {
                ext: "psd".into(),
                files: 1,
                disk: 1
            }
            .commands()
            .lines()
            .next(),
            Some("git lfs track \"*.psd\"")
        );
        assert!(!Advice::Pack { loose: 1, bytes: 1 }.rewrites());
    }

    #[test]
    fn weighs_a_repository() {
        let root = std::env::temp_dir().join(format!("vyron-weight-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("node_modules/lib")).unwrap();
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .current_dir(&root)
                .args(["-c", "user.name=Ada", "-c", "user.email=ada@example.com"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .output()
                .ok()
                .filter(|o| o.status.success())
        };
        if git(&["init", "-q"]).is_none() {
            return;
        }
        // Not compressible: each byte from a little generator.
        let mut seed = 7u32;
        let mut noise = |n: usize| -> Vec<u8> {
            (0..n)
                .map(|_| {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    (seed >> 16) as u8
                })
                .collect()
        };
        std::fs::write(root.join("big.zip"), noise(300_000)).unwrap();
        std::fs::write(root.join("node_modules/lib/x.js"), "x".repeat(1000)).unwrap();
        std::fs::write(root.join("main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(root.join(".gitignore"), "*.log\n").unwrap();
        git(&["add", "-A"]).unwrap();
        git(&["commit", "-q", "-m", "first"]).unwrap();
        std::fs::write(root.join("debug.log"), "trace\n").unwrap();
        git(&["add", "-f", "debug.log"]).unwrap();
        git(&["rm", "-q", "big.zip"]).unwrap();
        git(&["commit", "-q", "-m", "drop the archive"]).unwrap();

        let w = scan(&root, &AtomicBool::new(false)).expect("a repository");
        assert_eq!(w.commits, 2);
        assert_eq!(w.head_files, 4);
        let big = &w.files[0];
        assert_eq!(big.path, "big.zip");
        assert_eq!(big.now, None);
        assert!(big.binary);
        assert!(big.disk > 250_000, "{}", big.disk);
        assert_eq!(
            big.added.as_ref().map(|e| e.subject.as_str()),
            Some("first")
        );
        assert_eq!(
            big.removed.as_ref().map(|e| e.subject.as_str()),
            Some("drop the archive")
        );
        assert!(w.gone >= big.disk);
        assert!(w.history > w.gone);
        assert_eq!(w.kinds[0].name, ".zip");
        assert!(matches!(&w.advice[0], Advice::Gone { paths, .. } if paths == &["big.zip"]));
        assert!(w.advice.iter().any(|a| matches!(a,
            Advice::Generated { folder, now: true, .. } if folder == "node_modules")));
        assert!(w.advice.iter().any(|a| matches!(a,
            Advice::Ignored { paths } if paths == &["debug.log"])));
        assert!(w.git_dir > 0);
        assert!(scan(&root, &AtomicBool::new(true)).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
