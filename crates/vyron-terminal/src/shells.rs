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

/// A shell started with one command, that ends with it: its code is that of the
/// command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The program.
    pub program: String,
    /// Its arguments, the command in the last one.
    pub args: Vec<String>,
    /// Whether they are written as they are on the command line of Windows:
    /// `cmd` has quotes of its own.
    pub verbatim: bool,
}

/// How this shell, or the usual one, runs `command` and ends with it. None for
/// one that cannot say how it ended, or whose arguments are not known to leave
/// room for a command: it is then typed, and nobody knows its end.
pub fn to_run(shell: Option<&Shell>, command: &str) -> Option<Asked> {
    match shell {
        Some(shell) => asked(&shell.program, &shell.args, command),
        None if cfg!(windows) => asked("powershell", &[], command),
        None => {
            // A terminal of macOS opens a shell of a new session.
            let login = cfg!(target_os = "macos").then(|| "-l".to_owned());
            let args: Vec<String> = login.into_iter().collect();
            asked(&std::env::var("SHELL").ok()?, &args, command)
        }
    }
}

/// How this shell, or the usual one, answers a short command as a terminal
/// would: with what the settings of the person add to it. None for one that
/// adds nothing, or that is not known.
pub fn to_ask(shell: Option<&Shell>, command: &str) -> Option<(String, Vec<String>)> {
    let asked = to_run(shell, command)?;
    let more: &[&str] = match program_name(&asked.program).to_ascii_lowercase().as_str() {
        "bash" | "zsh" | "fish" => &["-i", "-c"],
        "powershell" | "pwsh" => &["-NoLogo", "-Command"],
        _ => return None,
    };
    let mut args = match shell {
        Some(shell) => shell.args.clone(),
        None if cfg!(target_os = "macos") => vec!["-l".to_owned()],
        None => Vec::new(),
    };
    let said = |arg: &String| more.iter().any(|m| m.eq_ignore_ascii_case(arg));
    args.retain(|arg| !said(arg) && arg != "--interactive");
    args.extend(more.iter().map(|m| (*m).to_owned()));
    args.push(command.to_owned());
    Some((asked.program, args))
}

/// Commands one after the other, each only when the one before succeeded, as
/// this shell, or the usual one, reads them.
pub fn in_turn<'a>(shell: Option<&Shell>, commands: impl Iterator<Item = &'a str>) -> String {
    let program = shell.map_or(if cfg!(windows) { "powershell" } else { "sh" }, |s| {
        &s.program
    });
    let between = match program_name(program).to_ascii_lowercase().as_str() {
        // The one that comes with Windows does not know `&&`.
        "powershell" | "pwsh" => {
            "\nif (-not $?) { if ($LASTEXITCODE) { exit $LASTEXITCODE }; exit 1 }\n"
        }
        // It stops at the first that fails.
        "nu" => "; ",
        _ => " && ",
    };
    commands.collect::<Vec<_>>().join(between)
}

/// What a shell of Unix does before the command: Ctrl+Z would leave the tab
/// asleep, with no prompt to wake the program from; what the command left behind
/// it ends with the shell.
const BEFORE: &str = "stty susp '^-' 2>/dev/null\n\
     trap 'kill -HUP $(jobs -p) 2>/dev/null' EXIT\n";

fn asked(program: &str, args: &[String], command: &str) -> Option<Asked> {
    let name = program_name(program).to_ascii_lowercase();
    let known = |known: &[&str]| {
        args.iter()
            .all(|a| known.iter().any(|k| a.eq_ignore_ascii_case(k)))
    };
    let made = |mut args: Vec<String>, more: &[&str], script: String, verbatim| {
        args.extend(more.iter().map(|a| (*a).to_owned()));
        args.push(script);
        Some(Asked {
            program: program.to_owned(),
            args,
            verbatim,
        })
    };
    // Two ends of line: the command may end with `\`, or a comment.
    let mut kept = args.to_vec();
    match name.as_str() {
        "bash" | "zsh" | "fish" | "sh" | "dash" | "ksh" => {
            // The `bash.exe` of Windows itself is WSL.
            let place = program.to_ascii_lowercase();
            let wsl = place.contains("system32") || place.contains("windowsapps");
            if wsl || !known(&["-l", "--login", "-i", "--interactive"]) {
                return None;
            }
            kept.retain(|a| !matches!(a.as_str(), "-i" | "--interactive"));
        }
        "powershell" | "pwsh" => {
            if !known(&["-nologo", "-noprofile", "-login", "-l"]) {
                return None;
            }
            // `$?` first: a cmdlet that fails sets no code. Then what was
            // left behind (`make & …`): it would end with its shell. Stopped
            // there, PowerShell would wait for it for ever: it is told to go.
            let script = format!(
                "{command}\n$vyron = $?; $vyron_code = $LASTEXITCODE; $vyron_all = $false; \
                 try {{ Get-Job | Receive-Job -Wait; $vyron_all = $true }} \
                 finally {{ if (-not $vyron_all) {{ [Environment]::Exit(130) }} }}; \
                 if ($vyron) {{ exit 0 }}; if ($vyron_code) {{ exit $vyron_code }}; exit 1"
            );
            kept.retain(|a| !a.eq_ignore_ascii_case("-nologo"));
            return made(kept, &["-NoLogo", "-Command"], script, false);
        }
        // It reads one line only.
        "cmd" if args.is_empty() && !command.contains(['\n', '\r']) => {
            return made(kept, &["/S", "/C"], format!("\"{command}\""), true);
        }
        _ => return None,
    }
    match name.as_str() {
        "fish" => {
            let script = format!(
                "stty susp '^-' 2>/dev/null\n{command}\n\n\
                 set -l vyron $status\nwait\nexit $vyron"
            );
            made(kept, &["-i", "-c"], script, false)
        }
        // `-i` gives the aliases and what the person's shell starts with; `sh`
        // would go back to a prompt after Ctrl+C. An interactive bash says that
        // it leaves; zsh refuses to with something behind it, and does not hear
        // Ctrl+C while it waits.
        "bash" | "zsh" => {
            let (mine, leave) = match name.as_str() {
                "bash" => ("", " 2>/dev/null"),
                _ => ("setopt no_check_jobs\ntrap 'exit 130' INT\n", ""),
            };
            let script = format!("{BEFORE}{mine}{command}\n\n_vyron=$?\nwait\nexit $_vyron{leave}");
            made(kept, &["-i", "-c"], script, false)
        }
        _ => {
            let script = format!("{BEFORE}{command}\n\n_vyron=$?\nwait\nexit $_vyron");
            made(kept, &["-c"], script, false)
        }
    }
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

    /// A shell of this program, with these arguments.
    fn with(program: &str, args: &[&str]) -> Shell {
        Shell {
            name: String::new(),
            program: program.to_owned(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
        }
    }

    #[test]
    fn a_shell_whose_arguments_leave_no_room_for_a_command_is_not_given_one() {
        for (program, args) in [
            ("/usr/bin/nu", &[][..]),
            ("/bin/tcsh", &[]),
            (r"C:\Windows\System32\wsl.exe", &[]),
            (r"C:\Windows\System32\bash.exe", &[]),
            ("/bin/bash", &["-c", "tmux"]),
            ("/bin/zsh", &["-f", "-o", "vi"]),
            ("powershell.exe", &["-NoExit"]),
            ("cmd.exe", &["/K", "vcvars64.bat"]),
        ] {
            assert_eq!(
                to_run(Some(&with(program, args)), "true"),
                None,
                "{program}"
            );
        }
        assert_eq!(to_run(Some(&with("cmd.exe", &[])), "a\nb"), None);
    }

    /// Configure, then build, but only what is configured. With each shell
    /// that is on this computer.
    #[test]
    fn a_command_waits_for_the_one_before_and_for_its_success() {
        let mut tried = 0;
        // The `bash` of Windows may be that of another system.
        let names = match cfg!(windows) {
            true => &["powershell.exe", "pwsh.exe", "cmd.exe"][..],
            false => &["sh", "bash", "zsh", "fish", "pwsh", "nu"],
        };
        for name in names {
            let Some(path) = in_path(name) else {
                continue;
            };
            let name = &*program_name(name);
            tried += 1;
            let shell = with(&path.to_string_lossy(), &[]);
            let option = match name {
                "cmd" => "/C",
                "powershell" | "pwsh" => "-Command",
                _ => "-c",
            };
            // PowerShell reads `exit` as its own: a program that fails.
            let fails = match name {
                "powershell" | "pwsh" if cfg!(windows) => "cmd /c 'exit 3'",
                "powershell" | "pwsh" => "sh -c 'exit 3'",
                "nu" => "sh -c 'exit 3'",
                _ => "git --not-an-option",
            };
            for (commands, said, good) in [
                (["echo one", "echo two"], "one two", true),
                (["echo one", fails], "one", false),
                ([fails, "echo two"], "", false),
            ] {
                let line = in_turn(Some(&shell), commands.into_iter());
                let mut run = std::process::Command::new(&path);
                let out = run.args([option, &line]).output().unwrap();
                let text = String::from_utf8_lossy(&out.stdout);
                let text: Vec<&str> = text.split_whitespace().collect();
                assert_eq!(text.join(" "), said, "{name}: {line}");
                assert_eq!(out.status.success(), good, "{name}: {line}");
            }
        }
        assert!(tried > 0);
    }

    #[test]
    fn a_shell_keeps_its_arguments_and_receives_the_command_last() {
        let given = |program: &str, args: &[&str]| {
            let asked = to_run(Some(&with(program, args)), "make all").expect(program);
            assert_eq!(asked.program, program);
            assert!(asked.args.last().is_some_and(|a| a.contains("make all")));
            let before = asked.args.len() - 1;
            (asked.args[..before].join(" "), asked.verbatim)
        };
        assert_eq!(given("/bin/bash", &[]), ("-i -c".into(), false));
        let git = r"C:\Program Files\Git\bin\bash.exe";
        let args = ["--login", "-i"];
        assert_eq!(given(git, &args), ("--login -i -c".into(), false));
        assert_eq!(given("/bin/zsh", &["-l"]), ("-l -i -c".into(), false));
        assert_eq!(given("/bin/sh", &["-i"]), ("-c".into(), false));
        let shell = given("pwsh.exe", &["-NoLogo"]);
        assert_eq!(shell, ("-NoLogo -Command".into(), false));
        let cmd = r"C:\Windows\System32\cmd.exe";
        assert_eq!(given(cmd, &[]), ("/S /C".into(), true));
    }

    #[test]
    fn a_shell_answers_with_the_settings_of_the_person() {
        let given = |program: &str, args: &[&str]| {
            let (asked, args) = to_ask(Some(&with(program, args)), "node --version")?;
            assert_eq!(asked, program);
            Some(args.join(" "))
        };
        let says = |text: &str| Some(text.to_owned());
        assert_eq!(given("/bin/zsh", &["-l"]), says("-l -i -c node --version"));
        assert_eq!(given("/bin/bash", &["-i"]), says("-i -c node --version"));
        let fish = given("/usr/bin/fish", &["--interactive"]);
        assert_eq!(fish, says("-i -c node --version"));
        let pwsh = given("pwsh.exe", &["-nologo"]);
        assert_eq!(pwsh, says("-NoLogo -Command node --version"));
        // These read no settings for a command: there is nothing more to know.
        assert_eq!(given("/bin/sh", &[]), None);
        assert_eq!(given(r"C:\Windows\System32\cmd.exe", &[]), None);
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
