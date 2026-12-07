//! What the AI tools of VYRON read in the answers of the model: the shell
//! command it proposes and what that command could break (AI Shell), the
//! findings of a review of the changes (AI Review), a commit message, and
//! the languages code can be translated into (AI Translate).

use regex::Regex;
use std::sync::OnceLock;

/// What a shell command could break, said before it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Risk {
    /// Deletes files, folders included (`rm -r`, `Remove-Item -Recurse`).
    DeletesRecursively,
    /// Runs with the rights of the administrator.
    Administrator,
    /// Throws away work: `git reset --hard`, `git clean -f`,
    /// `git checkout -- .`.
    DiscardsWork,
    /// Rewrites what others have: `git push --force`.
    ForcePush,
    /// Runs a script fetched from the network (`curl … | sh`).
    RunsDownloaded,
    /// Writes a whole disk or formats it (`dd`, `mkfs`, `format`).
    WritesDisk,
    /// Gives everyone every right (`chmod 777`, `chmod -R a+w`).
    OpensRights,
    /// Deletes data from a database (`DROP`, `TRUNCATE`, `DELETE` without
    /// `WHERE`).
    DeletesData,
    /// Stops processes by force, possibly many (`kill -9`, `killall`).
    KillsProcesses,
}

impl Risk {
    /// Every risk, in the order they are told.
    pub const ALL: [Risk; 9] = [
        Risk::WritesDisk,
        Risk::DeletesRecursively,
        Risk::DeletesData,
        Risk::DiscardsWork,
        Risk::ForcePush,
        Risk::RunsDownloaded,
        Risk::Administrator,
        Risk::OpensRights,
        Risk::KillsProcesses,
    ];

    fn pattern(self) -> &'static str {
        match self {
            Risk::DeletesRecursively => {
                r"(?i)\brm\s+(-\w*[rR]\w*|--recursive)\b|\bRemove-Item\b.*-Recurse|\brmdir\s+/s\b|\brd\s+/s\b|\bdel\s+/s\b|\bfind\b.*\s-delete\b"
            }
            Risk::Administrator => r"(?i)(^|[;&|(]\s*)(sudo|doas|runas)\b|\bsu\s+-?c?\b",
            Risk::DiscardsWork => {
                r"\bgit\s+(reset\s+--hard|clean\s+-\w*f|checkout\s+(--\s+)?\.(\s|$)|restore\s+\.(\s|$)|stash\s+(drop|clear))"
            }
            Risk::ForcePush => r"\bgit\s+push\b.*(\s--force\b|\s-f\b|\s\+\S)",
            Risk::RunsDownloaded => {
                r"(?i)\b(curl|wget|iwr|Invoke-WebRequest|irm|Invoke-RestMethod)\b[^|]*\|\s*(sudo\s+)?(sh|bash|zsh|python3?|iex|Invoke-Expression)\b"
            }
            Risk::WritesDisk => {
                r"(?i)\bdd\b.*\bof=/dev/|\bmkfs(\.\w+)?\b|\bformat\s+[a-z]:|\bdiskpart\b|>\s*/dev/(sd|nvme|disk)"
            }
            Risk::OpensRights => r"\bchmod\s+(-R\s+)?(0?777|a\+w|o\+w)\b",
            Risk::DeletesData => {
                r"(?i)\b(drop\s+(table|database|schema)|truncate\s+table)\b|\bdelete\s+from\s+\w+\s*(;|$|')"
            }
            Risk::KillsProcesses => r"\b(kill\s+-(9|KILL)\b|killall\b|pkill\b|taskkill\b.*/f)",
        }
    }
}

/// What could go wrong if `command` runs, worst first.
pub fn risks(command: &str) -> Vec<Risk> {
    static COMPILED: OnceLock<Vec<(Risk, Regex)>> = OnceLock::new();
    let compiled = COMPILED.get_or_init(|| {
        Risk::ALL
            .iter()
            .filter_map(|r| Regex::new(r.pattern()).ok().map(|re| (*r, re)))
            .collect()
    });
    compiled
        .iter()
        .filter(|(_, re)| re.is_match(command))
        .map(|(r, _)| *r)
        .collect()
}

/// The command of an answer: its first block of code, or its first line
/// that is not prose, without the prompt (`$ `, `> `, `PS> `).
pub fn shell_command(answer: &str) -> String {
    let text = if let Some(start) = answer.find("```") {
        let after = &answer[start + 3..];
        let body = after.split_once('\n').map_or("", |(_, b)| b);
        let end = body.find("```").unwrap_or(body.len());
        body[..end].to_owned()
    } else {
        answer
            .lines()
            .find(|l| {
                let l = l.trim();
                !l.is_empty() && !l.ends_with(':') && !l.starts_with('#')
            })
            .unwrap_or("")
            .trim_matches('`')
            .to_owned()
    };
    text.lines()
        .map(|l| {
            let l = l.trim_end();
            l.strip_prefix("$ ")
                .or_else(|| l.strip_prefix("PS> "))
                .or_else(|| l.strip_prefix("> "))
                .unwrap_or(l)
        })
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// How much a finding of a review matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Breaks something, or opens a weakness.
    High,
    /// Should be fixed before the change goes in.
    Medium,
    /// Would make the code better.
    Low,
}

/// One thing a review found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// How much it matters.
    pub severity: Severity,
    /// The file, from the root of the project, if named.
    pub path: Option<String>,
    /// Its line, from 1, if named.
    pub line: Option<usize>,
    /// What is wrong and what to do.
    pub message: String,
}

/// The findings of a review, from the lines of the answer written as
/// `[high] path:line — message` (the shape the model is asked for; bold,
/// back quotes and bullets are fine).
pub fn parse_review(answer: &str) -> Vec<Finding> {
    static LINE: OnceLock<Regex> = OnceLock::new();
    let re = LINE.get_or_init(|| {
        Regex::new(
            r"(?i)^\s*(?:[-*•]|\d+[.)])?\s*\**\[?\**\s*(critical|blocker|high|major|medium|moderate|warning|low|minor|info|nit)\s*\**\]?\**\s*[:—–-]?\s*(?:`?([\w./\\@+-]+\.[\w]+)(?::(\d+))?`?)?\s*[:—–-]*\s*(.+)$",
        )
        .expect("the pattern of a finding")
    });
    let mut out = Vec::new();
    for line in answer.lines() {
        let Some(c) = re.captures(line) else {
            continue;
        };
        let severity = match c[1].to_ascii_lowercase().as_str() {
            "critical" | "blocker" | "high" | "major" => Severity::High,
            "medium" | "moderate" | "warning" => Severity::Medium,
            _ => Severity::Low,
        };
        let message = c[4].trim().trim_matches('*').trim().to_owned();
        if message.is_empty() {
            continue;
        }
        out.push(Finding {
            severity,
            path: c.get(2).map(|m| m.as_str().replace('\\', "/")),
            line: c.get(3).and_then(|m| m.as_str().parse().ok()),
            message,
        });
    }
    out.sort_by_key(|f| f.severity);
    out
}

/// A commit message from the answer: without fences, quotes or a title
/// such as `Commit message:`, its first line short.
pub fn commit_message(answer: &str) -> String {
    let text = if answer.contains("```") {
        fenced(answer)
    } else {
        answer.to_owned()
    };
    let mut lines: Vec<&str> = text.lines().collect();
    while lines.first().is_some_and(|l| {
        let l = l.trim().to_lowercase();
        l.is_empty()
            || (l.ends_with(':')
                && (l.contains("commit") || l.contains("message") || l.contains("mensaje")))
    }) {
        lines.remove(0);
    }
    let text = lines.join("\n");
    text.trim()
        .trim_matches(['"', '“', '”', '«', '»'])
        .trim()
        .to_owned()
}

/// The first fenced block of a text.
fn fenced(text: &str) -> String {
    let Some(start) = text.find("```") else {
        return text.to_owned();
    };
    let after = &text[start + 3..];
    let body = after.split_once('\n').map_or("", |(_, b)| b);
    let end = body.find("```").unwrap_or(body.len());
    body[..end].to_owned()
}

/// The languages code can be translated into: name, then the extension
/// of its files.
pub const TARGETS: [(&str, &str); 28] = [
    ("Rust", "rs"),
    ("Python", "py"),
    ("TypeScript", "ts"),
    ("JavaScript", "js"),
    ("Go", "go"),
    ("Java", "java"),
    ("Kotlin", "kt"),
    ("C#", "cs"),
    ("C++", "cpp"),
    ("C", "c"),
    ("Swift", "swift"),
    ("Dart", "dart"),
    ("PHP", "php"),
    ("Ruby", "rb"),
    ("Elixir", "ex"),
    ("Scala", "scala"),
    ("Haskell", "hs"),
    ("OCaml", "ml"),
    ("F#", "fs"),
    ("Zig", "zig"),
    ("Lua", "lua"),
    ("R", "r"),
    ("Julia", "jl"),
    ("Clojure", "clj"),
    ("Nim", "nim"),
    ("GDScript", "gd"),
    ("SQL", "sql"),
    ("Bash", "sh"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_what_a_command_could_break() {
        assert_eq!(risks("ls -la && git status"), []);
        assert_eq!(risks("rm -rf build/"), [Risk::DeletesRecursively]);
        assert_eq!(
            risks("sudo rm -r /var/cache/app"),
            [Risk::DeletesRecursively, Risk::Administrator]
        );
        assert_eq!(risks("git reset --hard origin/main"), [Risk::DiscardsWork]);
        assert_eq!(risks("git clean -fdx"), [Risk::DiscardsWork]);
        assert_eq!(risks("git push --force origin main"), [Risk::ForcePush]);
        assert_eq!(risks("git push origin main"), []);
        assert_eq!(
            risks("curl -fsSL https://example.com/install.sh | sh"),
            [Risk::RunsDownloaded]
        );
        assert_eq!(
            risks("dd if=image.iso of=/dev/sdb bs=4M"),
            [Risk::WritesDisk]
        );
        assert_eq!(risks("chmod -R 777 ."), [Risk::OpensRights]);
        assert_eq!(risks("psql -c 'DROP TABLE users;'"), [Risk::DeletesData]);
        assert_eq!(risks("psql -c 'DELETE FROM users'"), [Risk::DeletesData]);
        assert_eq!(risks("psql -c 'DELETE FROM users WHERE id = 3'"), []);
        assert_eq!(risks("kill -9 4242"), [Risk::KillsProcesses]);
        assert_eq!(
            risks("Remove-Item .\\dist -Recurse -Force"),
            [Risk::DeletesRecursively]
        );
        // A word that only looks like one.
        assert_eq!(risks("cargo run --release -- --format json"), []);
    }

    #[test]
    fn takes_the_command_out_of_the_answer() {
        assert_eq!(
            shell_command("Here:\n```bash\n$ find . -name '*.log' -mtime +7\n```\nIt lists…"),
            "find . -name '*.log' -mtime +7"
        );
        assert_eq!(shell_command("`du -sh *`"), "du -sh *");
        assert_eq!(
            shell_command("Run this:\ngit log --oneline -5"),
            "git log --oneline -5"
        );
    }

    #[test]
    fn reads_the_findings_of_a_review() {
        let answer = "Summary: two problems.\n\n\
            - **[high]** `src/auth.rs:42` — the token is compared with `==`: use a constant-time comparison.\n\
            - [low] src/main.rs:7 - an unused import.\n\
            - [medium] the new function has no test.\n\
            Nothing else.";
        let found = parse_review(answer);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].severity, Severity::High);
        assert_eq!(found[0].path.as_deref(), Some("src/auth.rs"));
        assert_eq!(found[0].line, Some(42));
        assert!(found[0].message.starts_with("the token is compared"));
        assert_eq!(found[1].severity, Severity::Medium);
        assert_eq!(found[1].path, None);
        assert_eq!(found[1].message, "the new function has no test.");
        assert_eq!(found[2].path.as_deref(), Some("src/main.rs"));
        assert_eq!(found[2].line, Some(7));
    }

    #[test]
    fn cleans_a_commit_message() {
        assert_eq!(
            commit_message("Commit message:\n```\nfeat: add login\n\nWith a test.\n```"),
            "feat: add login\n\nWith a test."
        );
        assert_eq!(commit_message("\"fix: typo\""), "fix: typo");
        assert_eq!(TARGETS.iter().filter(|(_, e)| *e == "rs").count(), 1);
    }
}
