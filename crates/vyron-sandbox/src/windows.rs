//! The wall of Windows, put up by the system around a program: a container
//! of application (AppContainer), which holds those of its store and the
//! pages of the browsers. A program there reads and writes only what its
//! container was given, whatever the person can do, and all it starts is in
//! it too.
//!
//! Not used by VYRON yet: [`crate::possible`] says so until the tries of
//! `tests/wall.rs` hold on a real Windows.
//!
//! Unlike the others, this one cannot be put up by a program around itself:
//! the program asked for is started in it, and this one waits for its end.

use crate::{Asked, Network};
use rappct::acl::{AccessMask, ResourcePath, grant_to_package};
use rappct::{
    AppContainerProfile, JobLimits, KnownCapability, LaunchOptions, SecurityCapabilitiesBuilder,
    StdioConfig, launch_in_container_with_io,
};
use std::ffi::{OsStr, OsString};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// To read, to write, to run and to delete; not to change who can.
const ITS_OWN: AccessMask = AccessMask(0x0013_01FF);

/// What Windows writes of the container. Without a description it makes none
/// and says so; `rappct` 0.13.3 takes that for one already there, and nothing
/// starts in a container that does not exist.
const WHAT_IT_IS: &str = "What an agent of VYRON runs in a copy of a project";

/// Puts up the wall, runs the program in it and gives back its code; an
/// error when it did not start.
pub(crate) fn run(asked: &Asked) -> Result<ExitCode, String> {
    let program = program(&asked.program).ok_or("the program is not found")?;
    let line = line(&asked.program, &program, &asked.args)?;
    let folder = std::env::current_dir().map_err(|e| e.to_string())?;
    let folder = plain(&folder);
    // One for each copy: two missions do not reach each other.
    let profile = AppContainerProfile::ensure(&name(asked), "VYRON", Some(WHAT_IT_IS));
    let profile = profile.map_err(|e| e.to_string())?;
    let code = started(asked, &profile, program, line, folder);
    // Windows made a folder for it. One left behind serves the next time.
    let _ = profile.delete();
    // The codes of Windows are wider than those a program can end with here.
    code.map(|code| ExitCode::from(u8::try_from(code).unwrap_or(1)))
}

fn started(
    asked: &Asked,
    profile: &AppContainerProfile,
    exe: PathBuf,
    line: String,
    folder: PathBuf,
) -> Result<u32, String> {
    for path in &asked.write {
        let path = path.canonicalize();
        let path = path.map_err(|e| format!("a folder to write in: {e}"))?;
        grant_to_package(ResourcePath::Directory(path), &profile.sid, ITS_OWN)
            .map_err(|e| e.to_string())?;
    }
    let mut wall = SecurityCapabilitiesBuilder::new(&profile.sid);
    if asked.network == Network::Computer {
        wall = wall.with_known(&[
            KnownCapability::InternetClient,
            KnownCapability::PrivateNetworkClientServer,
        ]);
    }
    let wall = wall.build().map_err(|e| e.to_string())?;
    let mut child = launch_in_container_with_io(
        &wall,
        &LaunchOptions {
            exe,
            cmdline: Some(line),
            cwd: Some(folder),
            // Its outputs would not follow it with `Inherit`.
            stdio: StdioConfig::Pipe,
            join_job: Some(JobLimits {
                kill_on_job_close: true,
                ..JobLimits::default()
            }),
            ..LaunchOptions::default()
        },
    )
    .map_err(|e| {
        let made = profile.folder_path().is_ok_and(|folder| folder.is_dir());
        let but = if made {
            ""
        } else {
            ". Its container has no folder"
        };
        format!("{}{but}", said(&e))
    })?;
    // Nothing is typed to it.
    drop(child.stdin.take());
    let (out, err) = (child.stdout.take(), child.stderr.take());
    std::thread::scope(|scope| {
        scope.spawn(|| out.map(|mut out| std::io::copy(&mut out, &mut std::io::stdout())));
        scope.spawn(|| err.map(|mut err| std::io::copy(&mut err, &mut std::io::stderr())));
        // What it left behind ends with it, and its outputs with that.
        child.wait(None).map_err(|e| said(&e))
    })
}

/// An error and what caused it.
fn said(error: &dyn std::error::Error) -> String {
    match error.source() {
        Some(cause) => format!("{error}: {cause}"),
        None => error.to_string(),
    }
}

/// A folder without the `\\?\` the disk writes: `cmd` leaves for the one of
/// Windows when it reads it. A long one keeps it, nothing else leads there.
pub(crate) fn plain(path: &Path) -> PathBuf {
    let short = path.to_str().and_then(|path| path.strip_prefix(r"\\?\"));
    match short {
        Some(short) if short.as_bytes().get(1) == Some(&b':') && short.len() < 248 => short.into(),
        _ => path.to_path_buf(),
    }
}

/// The name of the container of a copy.
fn name(asked: &Asked) -> String {
    let mut hash = DefaultHasher::new();
    asked.write.hash(&mut hash);
    format!("VYRON.Agent.{:016x}", hash.finish())
}

/// Where a program is: never looked for in the current folder, the copy,
/// where a mission could have put one of the same name.
fn program(asked: &OsStr) -> Option<PathBuf> {
    let path = Path::new(asked);
    if path.components().count() > 1 {
        return std::path::absolute(path).ok().filter(|p| p.is_file());
    }
    let system = std::env::var_os("SystemRoot").map(|root| Path::new(&root).join("System32"));
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut file = asked.to_owned();
    if Path::new(asked).extension().is_none() {
        file.push(".exe");
    }
    let mut folders = system.into_iter().chain(std::env::split_paths(&path));
    folders.find_map(|folder| {
        let file = folder.join(&file);
        (folder.is_absolute() && file.is_file()).then_some(file)
    })
}

/// The line that starts a program: Windows gives it whole, and each program
/// cuts it in its own way. `cmd` has one of its own: what it is given comes
/// here as VYRON wrote it, and stays so.
fn line(asked: &OsStr, program: &Path, args: &[OsString]) -> Result<String, String> {
    let text = |text: &OsStr| {
        let text = text.to_str().map(str::to_owned);
        text.ok_or("the command has letters that are not text".to_owned())
    };
    let mut line = format!("\"{}\"", text(program.as_os_str())?);
    let as_it_is = Path::new(asked)
        .file_stem()
        .is_some_and(|name| name.eq_ignore_ascii_case("cmd"));
    for arg in args {
        let arg = text(arg)?;
        line.push(' ');
        line.push_str(&if as_it_is { arg } else { quoted(&arg) });
    }
    Ok(line)
}
/// An argument, as the programs of Windows read one: in quotes, a `\` before
/// a quote is doubled, and the quote gets its own.
fn quoted(arg: &str) -> String {
    let mut all = String::from("\"");
    let mut bars = 0;
    for letter in arg.chars() {
        if letter == '"' {
            all.extend(std::iter::repeat_n('\\', bars + 1));
        }
        bars = if letter == '\\' { bars + 1 } else { 0 };
        all.push(letter);
    }
    all.extend(std::iter::repeat_n('\\', bars));
    all.push('"');
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_argument_is_read_as_it_was_given() {
        for (given, written) in [
            ("two words", r#""two words""#),
            ("", r#""""#),
            (r"C:\a b\", r#""C:\a b\\""#),
            (r#"say "hi""#, r#""say \"hi\"""#),
            (r#"a\"b"#, r#""a\\\"b""#),
        ] {
            assert_eq!(quoted(given), written);
        }
        assert_eq!(plain(Path::new(r"\\?\C:\a")), Path::new(r"C:\a"));
        let share = Path::new(r"\\?\UNC\server\a");
        assert_eq!(plain(share), share);
        // `cmd` is given its line as it was written.
        let args = ["/D /S /C \"echo \"a b\"\"".into()];
        let cmd = Path::new(r"C:\Windows\System32\cmd.exe");
        let written = line(OsStr::new("cmd"), cmd, &args).unwrap();
        let expected = r#""C:\Windows\System32\cmd.exe" /D /S /C "echo "a b"""#;
        assert_eq!(written, expected);
    }

    #[test]
    fn a_program_of_the_copy_does_not_take_the_place_of_another() {
        let cmd = program(OsStr::new("cmd")).unwrap();
        let system = std::env::var_os("SystemRoot").unwrap();
        assert!(cmd.starts_with(system), "{}", cmd.display());
        assert_eq!(program(OsStr::new("no-program-has-this-name")), None);
    }
}
