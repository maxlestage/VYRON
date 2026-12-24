//! Hotspots: where the code is big and changes often. A file of a
//! thousand lines changed every week is where the bugs are, and what to
//! simplify first.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_filesystem::exclude::Exclude;

/// A file, its size and how often it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHeat {
    /// Relative to the root.
    pub file: PathBuf,
    /// Its lines.
    pub lines: usize,
    /// The commits that changed it in the period.
    pub commits: usize,
}

impl FileHeat {
    /// How much attention it needs: its changes, weighted by its size.
    pub fn score(&self) -> f64 {
        self.commits as f64 * (1.0 + self.lines as f64).ln()
    }
}

/// What Hotspots found.
#[derive(Debug, Clone, Default)]
pub struct Hotspots {
    /// The files of code, the biggest first.
    pub files: Vec<FileHeat>,
    /// Whether the project is in Git (without it, nothing changes).
    pub in_git: bool,
    /// The period, in days.
    pub days: u32,
}

impl Hotspots {
    /// Those of a project in Git, whose files changed that often in the
    /// last `days` days.
    pub fn of(mut files: Vec<FileHeat>, days: u32) -> Hotspots {
        files.sort_by(|a, b| b.lines.cmp(&a.lines).then(a.file.cmp(&b.file)));
        Hotspots {
            files,
            in_git: true,
            days,
        }
    }

    /// The most commits of a file.
    pub fn most_commits(&self) -> usize {
        self.files.iter().map(|f| f.commits).max().unwrap_or(0)
    }

    /// The files that need attention most, at most `n`.
    pub fn top(&self, n: usize) -> Vec<&FileHeat> {
        let mut top: Vec<&FileHeat> = self.files.iter().filter(|f| f.commits > 0).collect();
        top.sort_by(|a, b| b.score().total_cmp(&a.score()));
        top.truncate(n);
        top
    }
}

/// The extensions of the files counted: code, not data nor images.
const CODE: &[&str] = &[
    "rs", "py", "js", "jsx", "ts", "tsx", "mjs", "cjs", "go", "java", "kt", "kts", "swift", "c",
    "h", "cc", "cpp", "hpp", "cs", "rb", "php", "dart", "scala", "lua", "ex", "exs", "erl", "hs",
    "ml", "fs", "clj", "zig", "nim", "vue", "svelte", "css", "scss", "sass", "less", "html", "sql",
    "sh", "bash", "zsh", "ksh", "bats", "ps1", "ry", "r", "jl", "pl", "m", "mm", "groovy", "tf",
    "elm",
];

/// Folders written by tools.
const NEVER_READ: &[&str] = &[
    ".git",
    "node_modules",
    ".venv",
    "venv",
    "__pycache__",
    "vendor",
];

/// The most files counted.
const MOST_FILES: usize = 20_000;

/// Whether a file is code.
pub fn is_code(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| CODE.contains(&e.to_ascii_lowercase().as_str()))
}

/// The lines of the file `rel`, whose content is `bytes`; `None` for one
/// that is not counted: not code, empty, binary, written by tools.
pub(crate) fn lines_in(rel: &Path, bytes: &[u8]) -> Option<usize> {
    let by_tools = rel
        .components()
        .any(|c| NEVER_READ.contains(&c.as_os_str().to_string_lossy().as_ref()));
    if by_tools || !is_code(rel) || bytes.contains(&0) {
        return None;
    }
    let lines = bytes.iter().filter(|&&b| b == b'\n').count()
        + usize::from(bytes.last().is_some_and(|&b| b != b'\n'));
    (lines > 0).then_some(lines)
}

/// The files of code among `files` (relative to `root`) and their lines,
/// the empty, binary and generated ones left out. Blocks.
pub fn code_files(files: Vec<PathBuf>, root: &Path, cancel: &AtomicBool) -> Vec<(PathBuf, usize)> {
    let mut out = Vec::new();
    for rel in files.into_iter().filter(|f| is_code(f)).take(MOST_FILES) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(bytes) = std::fs::read(root.join(&rel)) else {
            continue;
        };
        if let Some(lines) = lines_in(&rel, &bytes) {
            out.push((rel, lines));
        }
    }
    out
}

/// Reads the project in `root`: the lines of each file of code, and, from
/// Git, how many commits changed it in the last `days` days. Blocks.
pub fn scan(root: &Path, exclude: &Exclude, days: u32, cancel: &AtomicBool) -> Hotspots {
    let (files, _) = vyron_filesystem::project::list_files(root, exclude, cancel);
    let mut out = Hotspots {
        days,
        ..Hotspots::default()
    };
    let repo = vyron_git::Repo::discover(root);
    let churn: HashMap<PathBuf, usize> = match &repo {
        Some(repo) => {
            out.in_git = true;
            let prefix = crate::inside(root, repo.root());
            repo.churn(days)
                .into_iter()
                .filter_map(|(p, n)| Some((p.strip_prefix(&prefix).ok()?.to_path_buf(), n)))
                .collect()
        }
        None => HashMap::new(),
    };
    for (rel, lines) in code_files(files, root, cancel) {
        let commits = churn.get(&rel).copied().unwrap_or(0);
        out.files.push(FileHeat {
            file: rel,
            lines,
            commits,
        });
    }
    out.files
        .sort_by(|a, b| b.lines.cmp(&a.lines).then(a.file.cmp(&b.file)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_the_lines_and_the_commits() {
        let root = std::env::temp_dir().join(format!("vyron-hotspots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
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
        let in_git = git(&["init", "-q"]).is_some();
        std::fs::write(root.join("src/big.rs"), "a\nb\nc\nd\n").unwrap();
        std::fs::write(root.join("src/small.rs"), "a").unwrap();
        std::fs::write(root.join("notes.txt"), "not code\n").unwrap();
        if in_git {
            git(&["add", "-A"]).unwrap();
            git(&["commit", "-q", "-m", "1"]).unwrap();
            for i in 0..3 {
                std::fs::write(root.join("src/small.rs"), format!("a{i}")).unwrap();
                git(&["commit", "-q", "-am", "again"]).unwrap();
            }
        }
        let h = scan(&root, &Exclude::default(), 90, &AtomicBool::new(false));
        let files: Vec<(&Path, usize)> = h
            .files
            .iter()
            .map(|f| (f.file.as_path(), f.lines))
            .collect();
        assert_eq!(
            files,
            [(Path::new("src/big.rs"), 4), (Path::new("src/small.rs"), 1)]
        );
        if in_git {
            assert!(h.in_git);
            assert_eq!(h.files[0].commits, 1);
            assert_eq!(h.files[1].commits, 4);
            assert_eq!(h.most_commits(), 4);
            assert_eq!(h.top(1)[0].file, Path::new("src/small.rs"));
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
