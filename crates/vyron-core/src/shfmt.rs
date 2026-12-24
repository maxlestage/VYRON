//! shfmt, which formats the scripts of a shell, and ShellCheck, which finds
//! their mistakes: the server of Shell calls both, and says nothing when they
//! are not there. The person installs them; VYRON brings neither.

use crate::process::{no_window, which};
use crate::ruff;
use std::path::Path;
use std::process::Command;

/// What these programs are called by people, and what installs each here.
fn known(program: &str) -> (&str, &str) {
    match program {
        "shellcheck" => ("ShellCheck", "koalaman.shellcheck"),
        "shfmt" => ("shfmt", "mvdan.shfmt"),
        other => (other, other),
    }
}

/// The names of the `programs` that are not on the computer, and the line of
/// a terminal that installs them; `None` when all are there.
pub fn missing(programs: &[&str]) -> Option<(String, String)> {
    missing_of(programs, |program| which(program).is_some())
}

fn missing_of(programs: &[&str], there: impl Fn(&str) -> bool) -> Option<(String, String)> {
    let gone: Vec<&str> = programs.iter().copied().filter(|p| !there(p)).collect();
    if gone.is_empty() {
        return None;
    }
    let names: Vec<&str> = gone.iter().map(|p| known(p).0).collect();
    let line = if cfg!(windows) {
        let lines = gone
            .iter()
            .map(|p| format!("winget install {}", known(p).1));
        lines.collect::<Vec<_>>().join("; ")
    } else if cfg!(target_os = "macos") {
        format!("brew install {}", gone.join(" "))
    } else {
        format!("sudo apt install {}", gone.join(" "))
    };
    Some((names.join(", "), line))
}

/// The text of the script `file` as `shfmt` formats it, or why it could not.
/// `spaces` is how far the editor indents, 0 for tabs; none when the project
/// says all of it in `.editorconfig`, which shfmt reads itself unless told. Waits
/// for shfmt: not on the thread of the window.
pub fn format(
    shfmt: &Path,
    file: &Path,
    text: &str,
    spaces: Option<usize>,
) -> Result<String, String> {
    let mut command = Command::new(shfmt);
    if let Some(spaces) = spaces {
        command.arg(format!("-i={spaces}"));
    }
    // Its name says which shell it is for, else its first line.
    let mut name = std::ffi::OsString::from("--filename=");
    name.push(file);
    command.arg(name).arg("-");
    ruff::through(no_window(&mut command), file, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_missing_is_named() {
        let both = ["shellcheck", "shfmt"];
        assert_eq!(missing_of(&both, |_| true), None);
        let (names, line) = missing_of(&both, |_| false).unwrap();
        assert_eq!(names, "ShellCheck, shfmt");
        assert!(line.contains("shellcheck") && line.contains("shfmt"));
        let (names, line) = missing_of(&both, |p| p == "shfmt").unwrap();
        assert_eq!(names, "ShellCheck");
        assert!(line.ends_with("shellcheck"), "{line}");
    }

    #[test]
    #[ignore = "needs shfmt"]
    fn formats_with_the_real_shfmt() {
        let shfmt = which("shfmt").expect("shfmt");
        let dir = std::env::temp_dir().join(format!("vyron-shfmt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = "if true; then\necho   Nora\nfi\n";
        let of = |name: &str, spaces| format(&shfmt, &dir.join(name), text, spaces);
        let two = "if true; then\n  echo Nora\nfi\n";
        assert_eq!(of("a.sh", Some(2)).as_deref(), Ok(two));
        let tabs = "if true; then\n\techo Nora\nfi\n";
        assert_eq!(of("a", Some(0)).as_deref(), Ok(tabs));
        // What the project says.
        let config = "root = true\n[*.sh]\nindent_style = space\nindent_size = 4\n";
        std::fs::write(dir.join(".editorconfig"), config).unwrap();
        let four = "if true; then\n    echo Nora\nfi\n";
        assert_eq!(of("a.sh", None).as_deref(), Ok(four));
        let wrong = format(&shfmt, &dir.join("a.sh"), "if true\n", None).unwrap_err();
        assert!(wrong.contains("a.sh"), "{wrong}");
        let _ = std::fs::remove_dir_all(dir);
    }
}
