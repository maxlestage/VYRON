//! The shells installed on the computer, to open a terminal with another
//! one than the usual.

use std::path::{Path, PathBuf};

/// A shell that can be started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shell {
    /// Its name, as shown: `zsh`, `PowerShell`, `Git Bash`.
    pub name: String,
    /// The program.
    pub program: String,
    /// The arguments it is started with.
    pub args: Vec<String>,
}

/// The name of a program, without its folder nor `.exe`: `zsh`.
pub fn program_name(program: &str) -> String {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let name = name
        .strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".EXE"))
        .unwrap_or(name);
    name.to_owned()
}

/// Finds a program in the folders of the `PATH`.
fn in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

/// The shells found: those of `/etc/shells` and of the `PATH` on Linux and
/// macOS; PowerShell, Command Prompt, Git Bash and WSL on Windows. Each
/// name comes once.
pub fn installed() -> Vec<Shell> {
    let mut found: Vec<Shell> = Vec::new();
    let mut add = |shell: Shell| {
        if !found.iter().any(|s| s.name == shell.name) {
            found.push(shell);
        }
    };
    if cfg!(windows) {
        for (name, exe) in [
            ("PowerShell", "pwsh.exe"),
            ("Windows PowerShell", "powershell.exe"),
            ("Command Prompt", "cmd.exe"),
            ("WSL", "wsl.exe"),
            ("Nushell", "nu.exe"),
        ] {
            if let Some(p) = in_path(exe) {
                add(Shell {
                    name: name.to_owned(),
                    program: p.to_string_lossy().into_owned(),
                    args: Vec::new(),
                });
            }
        }
        let git = std::env::var_os("ProgramFiles")
            .map(|p| Path::new(&p).join("Git").join("bin").join("bash.exe"));
        if let Some(git) = git.filter(|p| p.is_file()) {
            add(Shell {
                name: "Git Bash".to_owned(),
                program: git.to_string_lossy().into_owned(),
                args: vec!["--login".to_owned(), "-i".to_owned()],
            });
        }
        return found;
    }
    let listed = std::fs::read_to_string("/etc/shells").unwrap_or_default();
    let mut programs: Vec<PathBuf> = listed
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with('/'))
        .map(PathBuf::from)
        .collect();
    for name in [
        "bash", "zsh", "fish", "nu", "pwsh", "elvish", "xonsh", "dash", "ksh", "tcsh", "sh",
    ] {
        programs.extend(in_path(name));
    }
    for program in programs.into_iter().filter(|p| p.is_file()) {
        let text = program.to_string_lossy().into_owned();
        let name = program_name(&text);
        // Not shells to type in, or one that forbids most commands.
        if matches!(
            name.as_str(),
            "nologin" | "false" | "true" | "screen" | "tmux" | "rbash"
        ) {
            continue;
        }
        add(Shell {
            name,
            program: text,
            args: Vec::new(),
        });
    }
    // The usual ones first, then by name.
    let rank = |n: &str| {
        ["bash", "zsh", "fish", "nu", "pwsh"]
            .iter()
            .position(|x| *x == n)
            .unwrap_or(9)
    };
    found.sort_by(|a, b| rank(&a.name).cmp(&rank(&b.name)).then(a.name.cmp(&b.name)));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_programs() {
        assert_eq!(program_name("/usr/bin/zsh"), "zsh");
        assert_eq!(program_name(r"C:\Windows\System32\cmd.exe"), "cmd");
        assert_eq!(program_name("fish"), "fish");
    }

    #[test]
    #[cfg(unix)]
    fn finds_a_shell() {
        let shells = installed();
        assert!(shells.iter().any(|s| s.name == "sh" || s.name == "bash"));
        let names: Vec<_> = shells.iter().map(|s| &s.name).collect();
        let mut unique = names.clone();
        unique.dedup();
        assert_eq!(names, unique, "each name once");
        assert!(shells.iter().all(|s| Path::new(&s.program).is_file()));
    }
}
