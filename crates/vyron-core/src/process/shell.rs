//! A command as a person types it, given to the shell of the system.

use std::path::Path;
use std::process::Command;

use super::no_window;
use crate::Strings;

/// A command of the shell of the system, in `dir`: `sh -c`, or `cmd /C`
/// with the command exactly as it was typed. It opens no window.
///
/// An error, and nothing to start, when `cmd` would not run it there: in a
/// folder it does not take, it goes on in the one of Windows, and
/// `del *.log` would work on that one.
pub fn shell(command: &str, dir: &Path) -> std::io::Result<Command> {
    #[cfg(windows)]
    let mut shell = {
        use std::os::windows::process::CommandExt;
        let folder = cmd::folder(dir)
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::Unsupported, cmd::NOT_THERE))?;
        let line = cmd::line(command)
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, cmd::ONE_LINE))?;
        let mut shell = Command::new("cmd");
        shell.raw_arg(line).current_dir(folder);
        shell
    };
    #[cfg(not(windows))]
    let mut shell = {
        let mut shell = Command::new("sh");
        shell.args(["-c", command]).current_dir(dir);
        shell
    };
    no_window(&mut shell);
    Ok(shell)
}

/// Whether [`shell`] can run a command in `dir`. Always, but on Windows.
pub fn shell_starts_in(dir: &Path) -> bool {
    !cfg!(windows) || cmd::folder(dir).is_some()
}

impl Strings {
    /// Why no command can run in `dir`, for the person; none when it can.
    pub fn no_shell_in(&self, dir: &Path) -> Option<String> {
        let shown = super::unmarked(dir);
        let said = || crate::i18n::fill(self.shell_no_folder, &[&shown.display()]);
        (!shell_starts_in(dir)).then(said)
    }
}

/// What `cmd` takes. Compiled everywhere, so that every system tests it.
#[cfg_attr(not(windows), allow(dead_code))]
mod cmd {
    use super::super::folder::{TOO_LONG, plain};
    use std::path::{Path, PathBuf};

    /// Why a command does not start in a folder: read by a model, or by
    /// whoever did not ask `shell_starts_in` first.
    pub const NOT_THERE: &str = "cmd cannot run in this folder: it is on the network, or its path \
         is too long or holds a reserved name. Nothing was run.";
    /// Why a command of several lines does not start.
    pub const ONE_LINE: &str = "cmd runs only the first line of a command. Nothing was run: write \
         it on one line, with && between its parts.";

    /// `dir` as `cmd` takes it; none when it would leave for the folder of
    /// Windows, or when that cannot be told.
    pub fn folder(dir: &Path) -> Option<PathBuf> {
        // One that is not whole starts from where VYRON is, which can be on
        // the network too.
        let dir = std::path::absolute(plain(dir)).ok()?;
        takes(dir.to_str()?).then_some(dir)
    }

    /// Whether `cmd` stays in this folder, written in full: not in
    /// `\\server\share`, nor in what still needs the mark `\\?\`.
    pub fn takes(folder: &str) -> bool {
        !folder.starts_with(['\\', '/']) && folder.encode_utf16().count() < TOO_LONG
    }

    /// The arguments of `cmd` for this command; none when it would only run
    /// a part of it.
    ///
    /// `/S` takes off the first and the last quotes, those added here, and
    /// leaves the others alone: Rust would write each of them `\"`, which
    /// `cmd` does not know. `/D` leaves out what the registry has `cmd` run
    /// at its start, which may change its folder.
    pub fn line(command: &str) -> Option<String> {
        let command = command.trim_matches(['\r', '\n']);
        (!command.contains(['\r', '\n'])).then(|| format!("/D /S /C \"{command}\""))
    }
}

#[cfg(test)]
mod tests {
    use super::super::folder::TOO_LONG;
    use super::*;
    use std::path::PathBuf;

    /// A folder of its own, as the disk has it: on Windows, with the mark.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-shell-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    #[test]
    fn a_command_leaves_its_file_in_the_folder_it_was_given() {
        let dir = folder("own room");
        assert!(shell_starts_in(&dir));
        assert_eq!(crate::Locale::En.strings().no_shell_in(&dir), None);
        let done = shell("echo Nora> left.txt", &dir)
            .unwrap()
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
        // Read in the folder it was given: in another one, it is not there.
        let left = std::fs::read_to_string(dir.join("left.txt")).unwrap();
        assert_eq!(left.trim(), "Nora");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_command_arrives_as_it_was_typed() {
        let dir = folder("typed");
        std::fs::write(dir.join("two words.txt"), "Nora Petit\n").unwrap();
        let read = if cfg!(windows) { "type" } else { "cat" };
        let run = |command: &str| {
            let done = shell(command, &dir).unwrap().output().unwrap();
            assert!(done.status.success(), "{command}: {done:?}");
            String::from_utf8_lossy(&done.stdout).trim().to_owned()
        };
        // Two quotes at the ends, that `cmd` alone would take off, and two
        // names with a space.
        let command = format!("{read} \"two words.txt\" && {read} \"two words.txt\"");
        assert_eq!(run(&command).matches("Nora Petit").count(), 2);
        // `echo` shows the quotes on Windows, where `sh` reads them.
        let said = if cfg!(windows) { "\"a b\"" } else { "a b" };
        assert_eq!(run("echo \"a b\""), said);
        // The end of the line typed after it is not a second line.
        assert_eq!(run("echo \"a b\"\n"), said);
        // The program starts by a name in quotes, and is given others.
        if cfg!(windows) {
            std::fs::write(dir.join("say it.cmd"), "@echo [%1] [%~2]\r\n").unwrap();
            assert_eq!(run("\"say it.cmd\" \"a b\" \"c d\""), "[\"a b\"] [c d]");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn how_a_command_ends_comes_back() {
        let dir = folder("ends");
        for code in [0, 3] {
            let ended = shell(&format!("exit {code}"), &dir).unwrap().status();
            assert_eq!(ended.unwrap().code(), Some(code));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cmd_is_given_the_command_and_nothing_else() {
        let given = |command: &str| cmd::line(command);
        assert_eq!(
            given("cargo test \"my test\"").as_deref(),
            Some("/D /S /C \"cargo test \"my test\"\"")
        );
        assert_eq!(
            given("\"C:\\a b\\x.exe\" \"\\\"").as_deref(),
            Some("/D /S /C \"\"C:\\a b\\x.exe\" \"\\\"\"")
        );
        assert_eq!(given("\r\ndir\r\n").as_deref(), Some("/D /S /C \"dir\""));
        // It would run the first line and say that all went well.
        for two in ["cd web\nnpm test", "dir\r\ndir", "dir ^\n/b"] {
            assert_eq!(given(two), None);
        }
    }

    #[test]
    fn cmd_leaves_a_share_and_a_long_path_for_the_folder_of_windows() {
        for folder in [r"C:\Nora\shop", r"C:\", r"D:\café"] {
            assert!(cmd::takes(folder), "{folder}");
        }
        for folder in [
            r"\\server\share\shop",
            "//server/share/shop",
            r"\\?\C:\aux",
            r"\\.\C:\shop",
            &format!(r"C:\{}", "a".repeat(TOO_LONG)),
        ] {
            assert!(!cmd::takes(folder), "{folder}");
        }
    }

    /// Why a share is refused: `cmd` itself, started there, is elsewhere.
    /// This computer shares its own disk with whoever administers it.
    #[cfg(windows)]
    #[test]
    fn cmd_leaves_a_real_share_and_is_not_started_there() {
        let dir = folder("shared");
        let own = super::super::plain(&dir);
        let path = own.to_str().unwrap().replacen(':', "$", 1);
        let share = PathBuf::from(format!(r"\\localhost\{path}"));
        if share.is_dir() {
            // It only says where it is.
            let done = Command::new("cmd")
                .args(["/D", "/C", "cd"])
                .current_dir(&share)
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&done.stdout).to_lowercase();
            let name = dir.file_name().unwrap().to_str().unwrap();
            assert!(!said.contains(&name.to_lowercase()), "{said}");
            let marked = PathBuf::from(format!(r"\\?\UNC\localhost\{path}"));
            for written in [marked, share] {
                assert!(!shell_starts_in(&written), "{written:?}");
                assert!(shell("cd", &written).is_err(), "{written:?}");
            }
        } else {
            // Closed to most people, open on the computers of the CI.
            assert!(std::env::var_os("CI").is_none(), "no {}", share.display());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Nothing starts where `cmd` would leave for the folder of Windows, and
    /// the person is told why before.
    #[cfg(windows)]
    #[test]
    fn a_command_is_refused_where_cmd_does_not_stay() {
        let dir = folder("refused");
        let long = dir.join("a".repeat(120)).join("b".repeat(120));
        let reserved = dir.join("aux");
        for own in [&long, &reserved] {
            std::fs::create_dir_all(own).unwrap();
        }
        let share = PathBuf::from(r"\\?\UNC\server\nora\shop");
        for wrong in [long, reserved, share, r"\\server\nora\shop".into()] {
            assert!(!shell_starts_in(&wrong), "{wrong:?}");
            let error = shell("echo Nora> left.txt", &wrong).err().unwrap();
            assert_eq!(error.kind(), std::io::ErrorKind::Unsupported, "{wrong:?}");
            for locale in crate::Locale::ALL {
                let said = locale.strings().no_shell_in(&wrong).unwrap();
                assert!(!said.contains(r"\\?\"), "{said}");
                assert!(said.contains("Windows"), "{said}");
            }
        }
        let error = shell("echo 1\necho 2", &dir).err().unwrap();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
