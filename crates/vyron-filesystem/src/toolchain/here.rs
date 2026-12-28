//! The version of a language that a build of a project would start.

use super::range::numbers;
use super::{By, Fit, Kit, Need, by};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use vyron_core::process::{self, Ended, Order, Outputs, Room, Step, which};
use vyron_core::python;
use vyron_platform_core::TaskId;

/// The longest a program takes to say its version.
const LIMIT: Duration = Duration::from_secs(10);

/// What this computer has, for one project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Here {
    /// The version that starts, when its program said it.
    pub version: Option<String>,
    /// The tool that chooses it.
    pub by: Option<By>,
    /// Nothing of this language was found.
    pub absent: bool,
    /// The one the project chose is not here: the tool would bring it, or
    /// refuse to start.
    pub refused: bool,
}

/// What is looked for, and where.
pub struct Asked<'a> {
    /// The folder of the project that asks.
    pub folder: &'a Path,
    /// The open project, that holds it.
    pub root: &'a Path,
    /// Of what.
    pub kit: Kit,
    /// What it asks for, as [`super::needs`] reads it.
    pub needs: &'a [Need],
    /// A command as the terminal of a task runs it, in the shell of the
    /// person: the managers that only change a shell are seen there alone.
    pub in_shell: &'a dyn Fn(&str) -> Option<String>,
}

/// Looks for the version of a kit that starts in the folder of a project. It
/// runs the program of the language there: `may` says whether it still can.
pub fn look(asked: &Asked, stop: &AtomicBool, may: &dyn Fn() -> bool) -> Here {
    let mut here = first(asked, stop, may);
    // Before an alarm, what the terminal would say: opened from the desktop,
    // VYRON does not know all that a shell adds.
    let short = asked.needs.iter().any(|need| need.fits(&here) == Fit::No);
    if short
        && !here.refused
        && let Some(line) = (asked.in_shell)(&question(asked))
        && let Some(version) = version_of(asked, &line, &[], stop, may)
    {
        here.version = Some(version);
        here.absent = false;
    }
    here
}

/// The command that says the version of what a task would start.
fn question(asked: &Asked) -> String {
    match asked.kit {
        Kit::Rust => "rustc --version".to_owned(),
        Kit::Node => "node --version".to_owned(),
        Kit::Go => "go version".to_owned(),
        Kit::Python => {
            let python = python::command_in(asked.folder, asked.root);
            format!("{python} --version")
        }
    }
}

/// What the programs that VYRON finds by itself say.
fn first(asked: &Asked, stop: &AtomicBool, may: &dyn Fn() -> bool) -> Here {
    let (by, there) = match asked.kit {
        Kit::Rust => (by("rustc"), which("rustc").is_some()),
        Kit::Node => (by("node"), which("node").is_some()),
        Kit::Python => (
            by(python::COMMAND),
            python::python_for(asked.folder).is_some(),
        ),
        Kit::Go => (by("go"), which("go").is_some()),
    };
    let mut here = Here {
        by,
        absent: !there,
        ..Here::default()
    };
    // Those that bring a version as soon as they start: looked at first.
    let chosen = asked.needs.iter().find(|need| need.chosen);
    here.refused = chosen.is_some_and(|need| match by {
        Some(By::Rustup) => !rustup_has(&need.asked),
        Some(By::Volta) => !volta_has(&need.asked),
        Some(By::Pyenv | By::Mise | By::GoItself) | None => false,
    });
    if here.absent || here.refused {
        return here;
    }
    let say = |env: &[(&str, &str)]| version_of(asked, &question(asked), env, stop, may);
    let quiet = [("RUSTUP_AUTO_INSTALL", "0"), ("MISE_AUTO_INSTALL", "false")];
    if asked.kit != Kit::Go {
        here.version = say(&quiet);
        return here;
    }
    // A version that Go already brought says itself without a download.
    here.version = say(&[quiet[1], ("GOPROXY", "off")]);
    if here.version.is_none() {
        here.version = say(&[quiet[1], ("GOTOOLCHAIN", "local")]);
        here.refused = here.version.is_some();
        if here.refused {
            here.by = here.by.or(Some(By::GoItself));
        }
    }
    here
}

/// The version that a command says, when it succeeds.
fn version_of(
    asked: &Asked,
    command: &str,
    env: &[(&str, &str)],
    stop: &AtomicBool,
    may: &dyn Fn() -> bool,
) -> Option<String> {
    let text = answer(command, asked.folder, env, None, stop, may)?;
    version_in(asked.kit, &text)
}

/// What a command that says a version writes, on this computer or in a `room`,
/// when it succeeds: it has a few seconds.
pub fn answer(
    command: &str,
    folder: &Path,
    env: &[(&str, &str)],
    room: Option<Arc<dyn Room>>,
    stop: &AtomicBool,
    may: &dyn Fn() -> bool,
) -> Option<String> {
    let order = Order {
        id: TaskId::random().ok()?,
        command: command.to_owned(),
        through: Vec::new(),
        folder: folder.to_path_buf(),
        room,
        limit: Some(LIMIT),
        env: (env.iter())
            .map(|(name, value)| (OsString::from(name), Some(OsString::from(value))))
            .collect(),
        outputs: Outputs::Together,
        may,
    };
    let mut said = String::new();
    let done = process::run(order, stop, &mut |step| match step {
        Step::Line(line) if said.len() < 4096 => {
            said += &String::from_utf8_lossy(line);
            said.push('\n');
        }
        Step::Line(_) | Step::Started(_) | Step::Tick => {}
    });
    match done.ended() {
        Ended::Succeeded => Some(said),
        Ended::Failed(_)
        | Ended::Stopped
        | Ended::TimedOut
        | Ended::NotStarted(_)
        | Ended::Lost => None,
    }
}

/// The version in what a program says of itself. A shell may write before it:
/// the last line that looks like it counts.
fn version_in(kit: Kit, text: &str) -> Option<String> {
    let before = match kit {
        Kit::Rust => "rustc ",
        Kit::Node => "v",
        Kit::Python => "Python ",
        Kit::Go => "go version go",
    };
    text.lines().rev().find_map(|line| {
        let rest = line.trim().strip_prefix(before)?;
        let version = rest.split_whitespace().next()?;
        numbers(version).is_some().then(|| version.to_owned())
    })
}

/// Where a manager keeps what it installed: a variable says it, or its usual
/// folder.
fn kept_in(variable: &str, usual: &str) -> Option<PathBuf> {
    let set = std::env::var_os(variable).filter(|value| !value.is_empty());
    set.map(PathBuf::from)
        .or_else(|| Some(std::env::home_dir()?.join(usual)))
}

/// Whether rustup has this version: a folder for each, `1.98.0-` and the
/// computer it is for.
fn rustup_has(asked: &str) -> bool {
    // It comes before the file of the project.
    if std::env::var_os("RUSTUP_TOOLCHAIN").is_some() {
        return true;
    }
    let folder = kept_in("RUSTUP_HOME", ".rustup").map(|home| home.join("toolchains"));
    let Some(Ok(all)) = folder.map(std::fs::read_dir) else {
        // Nothing to look at: rustc says it.
        return true;
    };
    all.flatten().any(|kept| {
        let name = kept.file_name();
        let rest = name.to_str().and_then(|name| name.strip_prefix(asked));
        rest.is_some_and(|rest| match rest.strip_prefix('-') {
            // `nightly` is not `nightly-2026-12-01`.
            Some(rest) => !rest.starts_with(|c: char| c.is_ascii_digit()),
            None => rest.is_empty(),
        })
    })
}

/// Whether Volta has this version of Node.js.
fn volta_has(asked: &str) -> bool {
    let usual = if cfg!(windows) {
        "AppData/Local/Volta"
    } else {
        ".volta"
    };
    let folder = kept_in("VOLTA_HOME", usual);
    folder.is_some_and(|home| home.join("tools/image/node").join(asked).is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_says_its_version() {
        for (kit, said, version) in [
            (
                Kit::Rust,
                "rustc 1.98.0-nightly (abc 2026-01-01)",
                "1.98.0-nightly",
            ),
            (Kit::Node, "v2 of my profile\nv22.1.0\n", "22.1.0"),
            (Kit::Python, "Python 3.13.1\n", "3.13.1"),
            (Kit::Go, "go version go1.24.7 linux/amd64", "1.24.7"),
        ] {
            assert_eq!(version_in(kit, said).as_deref(), Some(version), "{said}");
        }
        assert_eq!(version_in(Kit::Python, "Python was not found"), None);
        assert_eq!(version_in(Kit::Node, "Welcome, Nora\n"), None);
    }
}
