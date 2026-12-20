//! Secrets in the Git history: every line a commit added is read, on every
//! branch, and the keys, tokens and passwords found there are listed with
//! the commit that brought them. A secret deleted from the code is still in
//! the history, in every clone and every fork: it must be revoked, not only
//! removed. What is found is never shown whole.

use crate::secrets::{self, Secret};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};

/// The commits read at most, the most recent first.
pub const MOST_COMMITS: usize = 20_000;

/// A secret found in a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leak {
    /// The secret: what it is, its first characters, the file and the
    /// line where the commit added it.
    pub secret: Secret,
    /// The commit that brought it (its full hash).
    pub commit: String,
    /// Who wrote that commit.
    pub author: String,
    /// When (seconds since 1970).
    pub time: i64,
    /// The summary of the commit.
    pub summary: String,
    /// How many commits added this same line again.
    pub again: usize,
    /// Whether the line is still in the file today: if not, the secret
    /// only lives in the history, and is easy to forget.
    pub still_there: bool,
}

impl Leak {
    /// The short hash of the commit.
    pub fn short(&self) -> &str {
        &self.commit[..self.commit.len().min(8)]
    }
}

/// What the history holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// The secrets, the oldest first.
    pub leaks: Vec<Leak>,
    /// The commits read.
    pub commits: usize,
    /// Whether there were more commits than were read.
    pub truncated: bool,
}

impl Report {
    /// The secrets only the history still holds.
    pub fn only_in_history(&self) -> usize {
        self.leaks.iter().filter(|l| !l.still_there).count()
    }

    /// The secrets of a known format (surely secrets).
    pub fn sure(&self) -> usize {
        self.leaks.iter().filter(|l| l.secret.sure).count()
    }
}

/// The files whose lines are not read: locks, minified code, images.
fn skipped(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    name.ends_with(".lock")
        || name.ends_with("-lock.json")
        || name.ends_with(".min.js")
        || name.ends_with(".min.css")
        || name.ends_with(".map")
        || name.ends_with(".svg")
        || name == "go.sum"
        || name == "pnpm-lock.yaml"
}

fn digest(file: &str, line: &str) -> u64 {
    let mut h = DefaultHasher::new();
    file.hash(&mut h);
    line.trim().hash(&mut h);
    h.finish()
}

struct Head {
    commit: String,
    author: String,
    time: i64,
    summary: String,
}

/// Reads the output of `git log -p`, the most recent commit first, and
/// keeps for each secret line the oldest commit that added it.
pub fn parse(log: impl BufRead, root: &Path, cancel: &AtomicBool) -> (Vec<Leak>, usize) {
    let mut found: HashMap<u64, Leak> = HashMap::new();
    let mut head: Option<Head> = None;
    let mut file: Option<String> = None;
    let mut number = 0usize;
    let mut commits = 0;
    let mut today: HashMap<String, Option<Vec<String>>> = HashMap::new();
    for line in log.split(b'\n') {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(line) = line else { break };
        let line = String::from_utf8_lossy(&line);
        if let Some(rest) = line.strip_prefix('\u{1}') {
            let mut parts = rest.splitn(4, '\t');
            let commit = parts.next().unwrap_or_default().to_owned();
            let author = parts.next().unwrap_or_default().to_owned();
            let time = parts.next().and_then(|t| t.parse().ok()).unwrap_or(0);
            let summary = parts.next().unwrap_or_default().to_owned();
            head = Some(Head {
                commit,
                author,
                time,
                summary,
            });
            commits += 1;
            file = None;
            continue;
        }
        if let Some(path) = line.strip_prefix("+++ ") {
            file = path
                .strip_prefix("b/")
                .filter(|p| !skipped(p))
                .map(str::to_owned);
            continue;
        }
        if let Some(hunk) = line.strip_prefix("@@ ") {
            // @@ -a,b +c,d @@
            number = hunk
                .split_whitespace()
                .find_map(|p| p.strip_prefix('+'))
                .and_then(|p| p.split(',').next())
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(1);
            continue;
        }
        let Some(added) = line.strip_prefix('+') else {
            continue;
        };
        let (Some(head), Some(path)) = (&head, &file) else {
            continue;
        };
        let at = number.saturating_sub(1);
        number += 1;
        if added.len() > 1000 {
            continue;
        }
        let Some(mut secret) = secrets::find(added).into_iter().next() else {
            continue;
        };
        if ["vyron-ignore", "nosec", "gitleaks:allow"]
            .iter()
            .any(|w| added.contains(w))
        {
            continue;
        }
        let key = digest(path, added);
        if let Some(seen) = found.get_mut(&key) {
            // An older commit added it too: that one brought it.
            seen.again += 1;
            seen.commit = head.commit.clone();
            seen.author = head.author.clone();
            seen.time = head.time;
            seen.summary = head.summary.clone();
            seen.secret.line = at;
            continue;
        }
        let lines = today.entry(path.clone()).or_insert_with(|| {
            std::fs::read_to_string(root.join(path))
                .ok()
                .map(|t| t.lines().map(|l| l.trim().to_owned()).collect())
        });
        let still_there = lines
            .as_ref()
            .is_some_and(|l| l.iter().any(|l| l == added.trim()));
        secret.file = PathBuf::from(path);
        secret.line = at;
        secret.in_git = true;
        found.insert(
            key,
            Leak {
                secret,
                commit: head.commit.clone(),
                author: head.author.clone(),
                time: head.time,
                summary: head.summary.clone(),
                again: 0,
                still_there,
            },
        );
    }
    let mut leaks: Vec<Leak> = found.into_values().collect();
    leaks.sort_by(|a, b| {
        (a.time, &a.secret.file, a.secret.line).cmp(&(b.time, &b.secret.file, b.secret.line))
    });
    (leaks, commits)
}

/// Reads the whole history of the repository at `root`. Blocks.
pub fn scan(root: &Path, cancel: &AtomicBool) -> Result<Report, String> {
    let mut child = vyron_git::command(root)
        .ok_or("git")?
        .args([
            "-c",
            "core.quotepath=false",
            "log",
            "--all",
            "-p",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--unified=0",
            "--diff-filter=AM",
            "--format=%x01%H%x09%an%x09%at%x09%s",
        ])
        .arg(format!("--max-count={}", MOST_COMMITS + 1))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().ok_or("git")?;
    let (leaks, commits) = parse(BufReader::new(stdout), root, cancel);
    if cancel.load(Ordering::Relaxed) {
        let _ = child.kill();
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() && commits == 0 && !cancel.load(Ordering::Relaxed) {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if err.is_empty() { "git".into() } else { err });
    }
    Ok(Report {
        leaks,
        commits: commits.min(MOST_COMMITS),
        truncated: commits > MOST_COMMITS,
    })
}

/// The steps to clean the history, once the secrets are revoked: the
/// list to revoke, then `git filter-repo` replacing the old values in every
/// commit (the files themselves are kept).
pub fn cleanup(report: &Report) -> String {
    let mut out = String::from(
        "# 1. Revoke every key below with its service first: the history is already copied.\n",
    );
    for l in &report.leaks {
        out.push_str(&format!(
            "#    {}  {}:{}  ({})\n",
            l.secret.preview,
            l.secret.file.display(),
            l.secret.line + 1,
            l.short()
        ));
    }
    out.push_str(
        "# 2. Write the old values in replacements.txt, one per line (value==>REMOVED),\n\
         #    then rewrite the history, in a fresh clone:\n\
         git filter-repo --replace-text replacements.txt\n\
         # 3. Push with --force-with-lease and ask everyone to clone again.\n",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn key() -> String {
        format!("{}{}", "AKIA", "Q3EGRTZKXMPN7W2B")
    }

    #[test]
    fn reads_a_log_and_keeps_the_commit_that_brought_the_secret() {
        let k = key();
        let log = format!(
            "\u{1}bbbb\tLin\t200\tUse it again\n\
             diff --git a/b.py b/b.py\n\
             +++ b/b.py\n\
             @@ -0,0 +4 @@\n\
             +aws = \"{k}\"\n\
             \u{1}aaaa\tNora\t100\tFirst\n\
             +++ b/b.py\n\
             @@ -0,0 +1,2 @@\n\
             +import os\n\
             +aws = \"{k}\"\n\
             +++ b/Cargo.lock\n\
             @@ -0,0 +1 @@\n\
             +aws = \"{k}\"\n"
        );
        let (leaks, commits) = parse(
            log.as_bytes(),
            Path::new("/nowhere"),
            &AtomicBool::new(false),
        );
        assert_eq!(commits, 2);
        assert_eq!(leaks.len(), 1);
        let l = &leaks[0];
        assert_eq!((l.commit.as_str(), l.author.as_str()), ("aaaa", "Nora"));
        assert_eq!(l.secret.line, 1);
        assert_eq!(l.secret.file, PathBuf::from("b.py"));
        assert_eq!(l.again, 1);
        assert!(!l.still_there);
        // Never the whole key.
        assert!(!format!("{l:?}").contains(&k));
        assert!(
            cleanup(&Report {
                leaks,
                commits,
                truncated: false
            })
            .contains("b.py:2")
        );
    }

    #[test]
    fn finds_a_secret_deleted_from_the_code() {
        let root = std::env::temp_dir().join(format!("vyron-history-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let git = |args: &[&str]| {
            Command::new("git")
                .current_dir(&root)
                .args([
                    "-c",
                    "user.name=Nora Petit",
                    "-c",
                    "user.email=nora@example.com",
                ])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .output()
                .ok()
                .filter(|o| o.status.success())
        };
        if git(&["init", "-q"]).is_none() {
            return;
        }
        let k = key();
        std::fs::write(
            root.join("config.py"),
            format!("DEBUG = 1\nAWS = \"{k}\"\n"),
        )
        .unwrap();
        std::fs::write(root.join("keep.py"), format!("AWS = \"{k}\"\n")).unwrap();
        git(&["add", "-A"]).unwrap();
        git(&["commit", "-q", "-m", "Add the config"]).unwrap();
        std::fs::write(
            root.join("config.py"),
            "DEBUG = 1\nAWS = os.environ[\"AWS\"]\n",
        )
        .unwrap();
        git(&["commit", "-q", "-am", "Read the key from the environment"]).unwrap();
        let report = scan(&root, &AtomicBool::new(false)).unwrap();
        assert_eq!(report.commits, 2);
        let mut seen: Vec<(String, usize, bool)> = report
            .leaks
            .iter()
            .map(|l| {
                (
                    l.secret.file.display().to_string(),
                    l.secret.line,
                    l.still_there,
                )
            })
            .collect();
        seen.sort();
        assert_eq!(
            seen,
            [("config.py".into(), 1, false), ("keep.py".into(), 0, true)]
        );
        assert_eq!(report.only_in_history(), 1);
        assert_eq!(report.leaks[0].summary, "Add the config");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn says_why_a_folder_cannot_be_read() {
        let root = std::env::temp_dir().join(format!("vyron-no-git-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        // Not a repository (unless the temporary folder is in one).
        let r = scan(&root, &AtomicBool::new(false));
        assert!(r.is_err() || r.unwrap().leaks.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
