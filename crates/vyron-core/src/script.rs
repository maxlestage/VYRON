//! Scripts: what the first line of a file (`#!/usr/bin/env bash`) says it
//! is written in and run by, and where the shells are on the computer.

use crate::language::Language;
use crate::process::{find, is_for_elsewhere, is_for_windows, which};
use std::path::{Path, PathBuf};

/// What the systems read of the first line, at most, in bytes.
const LONGEST: usize = 256;

/// What runs a file, from its first line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Runner<'a> {
    /// The words that run it, before the name of the file: `/bin/sh -e`, or
    /// `bash` for `/usr/bin/env bash`. Never empty.
    pub words: Vec<&'a str>,
    /// The program alone, with neither its folder nor its version: `python`
    /// for `/usr/bin/python3.12`.
    pub name: &'a str,
}

/// What the first line of `text` says runs it; `None` when it is no script.
pub fn runner(text: &str) -> Option<Runner<'_>> {
    let line = text.strip_prefix("#!")?.lines().next()?;
    if line.len() > LONGEST {
        return None;
    }
    let mut words: Vec<&str> = line.split_whitespace().collect();
    let mut program = *words.first()?;
    if base(program) == "env" {
        let after = 1 + usize::from(matches!(words.get(1), Some(&("-S" | "--split-string"))));
        let named = words[after..]
            .iter()
            .position(|word| !word.starts_with('-') && !word.contains('='))?;
        program = words[after + named];
        // Else `env` has more to do than to find it: it stays.
        if named == 0 {
            words.drain(..after);
        }
    }
    let name = base(program).trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    (!name.is_empty()).then_some(Runner { words, name })
}

/// The last part of a path.
fn base(program: &str) -> &str {
    program.rsplit('/').next().unwrap_or(program)
}

impl Runner<'_> {
    /// The language of what this program runs, when VYRON knows it.
    pub fn language(&self) -> Option<Language> {
        Some(match self.name {
            "bats" => Language::Shell,
            name if is_shell(name) => Language::Shell,
            "python" | "pypy" => Language::Python,
            "node" | "nodejs" | "bun" => Language::JavaScript,
            "deno" | "tsx" | "ts-node" => Language::TypeScript,
            "ruby" => Language::Ruby,
            "perl" => Language::Perl,
            "php" => Language::Php,
            "lua" | "luajit" => Language::Lua,
            "Rscript" => Language::R,
            "rythme" => Language::Rythme,
            "pwsh" => Language::PowerShell,
            "elixir" => Language::Elixir,
            "julia" => Language::Julia,
            "make" => Language::Makefile,
            _ => return None,
        })
    }

    /// The program to start: the path the line gives when it is there, else
    /// its name, for a computer that has it elsewhere. Windows has none of
    /// these paths, and a container of the project has its own.
    pub fn program(&self) -> &str {
        let given = self.words[0];
        if !cfg!(windows) && !is_for_elsewhere() && Path::new(given).is_file() {
            return given;
        }
        base(given)
    }
}

/// A word of a command, quoted when it needs to be. The names of files are
/// those of the project: `sh` would run what is after a `$` or a backquote.
pub fn quote(word: &str) -> String {
    if !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./:".contains(c))
    {
        word.to_owned()
    } else if !is_for_windows() && word.contains(['$', '`', '"', '\\']) {
        format!("'{}'", word.replace('\'', r"'\''"))
    } else {
        format!("\"{}\"", word.replace('"', ""))
    }
}

/// Whether `name` is that of a shell whose scripts are read as Shell.
pub fn is_shell(name: &str) -> bool {
    matches!(
        name,
        "sh" | "bash" | "zsh" | "dash" | "ash" | "ksh" | "mksh" | "pdksh" | "fish"
    )
}

/// Where a program that runs scripts is, as [`which`]. On Windows, `bash`
/// and `sh` are those of Git. In a container, its name: only its own shell
/// finds it.
pub fn place(program: &str) -> Option<PathBuf> {
    if is_for_elsewhere() {
        return Some(program.into());
    }
    let found = which(program);
    if !cfg!(windows) || !matches!(program, "bash" | "sh") {
        return found;
    }
    // Git for Windows brings one, and leaves it out of the `PATH`.
    let git = std::env::var_os("ProgramFiles").map(|programs| {
        let bin = Path::new(&programs).join("Git").join("bin");
        bin.join(format!("{program}.exe"))
    });
    shell_of_windows(git.filter(|shell| shell.is_file()), found)
}

/// Where a program is when the terminal would not find it: the folders its
/// installer uses may not be in its `PATH`.
pub fn hidden(program: &str) -> Option<PathBuf> {
    if is_for_elsewhere() {
        return None;
    }
    match find(program) {
        // On Windows, the `bash` found may only know the files of Linux.
        Some(found) if is_shell(program) => {
            place(program).filter(|place| cfg!(windows) && *place != found)
        }
        Some(_) => None,
        None => place(program),
    }
}

/// The shell that runs a script on Windows: that of Git, or the one found.
/// Not the `bash.exe` Windows has of its own: it opens Linux (WSL), where the
/// path of the script leads nowhere.
fn shell_of_windows(git: Option<PathBuf>, found: Option<PathBuf>) -> Option<PathBuf> {
    git.or_else(|| {
        found.filter(|shell| {
            let path = shell.to_string_lossy().to_lowercase();
            !path.contains(r"\system32\") && !path.contains(r"\windowsapps\")
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_line_says_what_runs_a_script() {
        let of = |line: &str| {
            let text = format!("{line}\necho Nora\n");
            let runner = runner(&text)?;
            Some((runner.words.join(" "), runner.name.to_owned()))
        };
        for (line, words, name) in [
            ("#!/bin/sh", "/bin/sh", "sh"),
            ("#! /bin/bash -eu", "/bin/bash -eu", "bash"),
            ("#!/usr/bin/env bash", "bash", "bash"),
            ("#!/usr/bin/env -S bash -x", "bash -x", "bash"),
            ("#!/usr/bin/env python3", "python3", "python"),
            (
                "#!/usr/local/bin/python3.12",
                "/usr/local/bin/python3.12",
                "python",
            ),
            ("#!/bin/bash\r", "/bin/bash", "bash"),
            // `env` does something of its own: it is kept.
            ("#!/usr/bin/env LANG=C sh", "/usr/bin/env LANG=C sh", "sh"),
        ] {
            let expected = Some((words.to_owned(), name.to_owned()));
            assert_eq!(of(line), expected, "{line}");
        }
        for line in [
            "",
            "# !/bin/sh",
            " #!/bin/sh",
            "#!",
            "#!/usr/bin/env",
            "#!/usr/bin/env -i",
        ] {
            assert_eq!(of(line), None, "{line}");
        }
        assert_eq!(of(&format!("#!/bin/{}", "x".repeat(300))), None);
    }

    #[test]
    fn the_program_says_the_language() {
        let of = |line: &str| runner(line).and_then(|r| r.language());
        for shell in [
            "sh", "bash", "zsh", "dash", "ksh", "ksh93", "mksh", "fish", "bats",
        ] {
            let line = format!("#!/usr/bin/env {shell}");
            assert_eq!(of(&line), Some(Language::Shell), "{shell}");
        }
        assert_eq!(of("#!/usr/bin/python3"), Some(Language::Python));
        assert_eq!(of("#!/usr/bin/env node"), Some(Language::JavaScript));
        assert_eq!(of("#!/usr/bin/env nora-tool"), None);
    }

    #[test]
    fn a_shell_that_opens_linux_is_not_given_a_path_of_windows() {
        let at = |path: &str| Some(PathBuf::from(path));
        let git = r"C:\Program Files\Git\bin\bash.exe";
        let linux = r"C:\Windows\System32\bash.exe";
        let store = r"C:\Users\nora\AppData\Local\Microsoft\WindowsApps\bash.exe";
        let own = r"D:\msys64\usr\bin\bash.exe";
        assert_eq!(shell_of_windows(at(git), at(linux)), at(git));
        assert_eq!(shell_of_windows(None, at(linux)), None);
        assert_eq!(shell_of_windows(None, at(store)), None);
        assert_eq!(shell_of_windows(None, at(own)), at(own));
    }
}
