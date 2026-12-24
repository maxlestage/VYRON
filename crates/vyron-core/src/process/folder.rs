//! The two ways Windows writes a path. The disk gives `\\?\C:\shop`, which
//! can name anything; people and programs write `C:\shop`, which cannot. The
//! mark is taken off here and nowhere else.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

/// From this length on, in the units of Windows, a folder needs the mark:
/// 260, less the room for a short name and the zero at the end.
pub(super) const TOO_LONG: usize = 248;

/// The path as the programs of Windows take it: without the `\\?\` that
/// `canonicalize` adds. Elsewhere, and for a path that only that mark can
/// write, the same path.
///
/// Only for what leaves for a program. What is compared, kept or trusted
/// stays as the disk gives it, on both sides.
pub fn plain(path: &Path) -> PathBuf {
    if cfg!(windows)
        && let Some(path) = path.to_str().and_then(plain_text)
    {
        return path.into();
    }
    path.to_path_buf()
}

/// The path as a person writes it, to show it or to compare it with another
/// one written so. Never to open it: when it is very long, or holds a
/// reserved name, it leads nowhere, or elsewhere. For that, see [`plain`].
pub fn unmarked(path: &Path) -> Cow<'_, Path> {
    if cfg!(windows)
        && let Some(path) = path.to_str().and_then(without_mark)
    {
        return PathBuf::from(path).into();
    }
    path.into()
}

/// The same as [`unmarked`] for a path of Windows already in a text, on
/// every system.
pub fn unmarked_text(path: &str) -> Cow<'_, str> {
    without_mark(path).map_or(path.into(), Cow::from)
}

/// The path without its mark, when it has one and leads to a drive or to a
/// share. `//?/` is the same mark, as Git writes it.
fn without_mark(path: &str) -> Option<String> {
    let rest = (path.strip_prefix(r"\\?\")).or_else(|| path.strip_prefix("//?/"))?;
    let (first, after) = rest.split_once(['\\', '/'])?;
    if first.eq_ignore_ascii_case("UNC") {
        return (!after.is_empty()).then(|| format!(r"\\{after}"));
    }
    is_drive(first).then(|| rest.to_owned())
}

/// Whether this is `C:`.
fn is_drive(name: &str) -> bool {
    matches!(name.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic())
}

/// The path without its mark, when it still names the same thing.
fn plain_text(path: &str) -> Option<String> {
    let short = without_mark(path)?;
    if short.encode_utf16().count() >= TOO_LONG {
        return None;
    }
    // `\\server\share`, or `C:\` whose first name is the drive.
    let (names, least) = match short.strip_prefix(r"\\") {
        Some(share) => (share, 2),
        None => (short.get(3..)?, 0),
    };
    let names = names.strip_suffix('\\').unwrap_or(names);
    if names.is_empty() {
        return (least == 0).then_some(short);
    }
    let names: Vec<&str> = names.split('\\').collect();
    (names.len() >= least && names.into_iter().all(is_usual)).then_some(short)
}

/// Whether Windows reads this name as it is written, without the mark.
fn is_usual(name: &str) -> bool {
    // It leaves out the points and the spaces at the end: `shop.` is `shop`,
    // and `..` is the folder above.
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.contains(['/', ':', '*', '?', '"', '<', '>', '|'])
        && !is_reserved(name)
}

/// Whether Windows keeps this name for a device, with an ending or not:
/// `nul.txt` is `NUL`, and what is written there is lost. The answer is the
/// same on every system: a project is made on one and opened on another.
pub fn is_reserved(name: &str) -> bool {
    let name = name.split('.').next().unwrap_or_default();
    let name = name.trim_end_matches(' ').to_ascii_uppercase();
    if matches!(
        name.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let number = (name.strip_prefix("COM")).or_else(|| name.strip_prefix("LPT"));
    let mut number = number.unwrap_or_default().chars();
    matches!(
        (number.next(), number.next()),
        (Some('1'..='9' | '¹' | '²' | '³'), None)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_goes_when_the_path_still_names_the_same_thing() {
        for (given, expected) in [
            (r"\\?\C:\Nora\shop", r"C:\Nora\shop"),
            (r"\\?\C:\", r"C:\"),
            (r"\\?\d:\Nora Petit\café\", r"d:\Nora Petit\café\"),
            (r"\\?\UNC\server\share", r"\\server\share"),
            (r"\\?\UNC\server\share\a", r"\\server\share\a"),
            (
                r"\\?\UNC\wsl.localhost\Debian\home",
                r"\\wsl.localhost\Debian\home",
            ),
            // Only close to a reserved name.
            (
                r"\\?\C:\console\null\com10\com",
                r"C:\console\null\com10\com",
            ),
            (r"\\?\C:\.git\a.nul", r"C:\.git\a.nul"),
        ] {
            assert_eq!(plain_text(given).as_deref(), Some(expected), "{given}");
        }
        for kept in [
            // No mark: it is not touched.
            r"C:\Nora",
            r"\\server\share",
            "/home/nora",
            "shop",
            "",
            // Windows would lead elsewhere, or nowhere.
            r"\\?\C:\shop.",
            r"\\?\C:\shop \src",
            r"\\?\C:\a\..\b",
            r"\\?\C:\nul",
            r"\\?\C:\Aux\src",
            r"\\?\C:\NUL.txt",
            r"\\?\C:\con .tar.gz",
            r"\\?\C:\com1",
            r"\\?\C:\lpt³.txt",
            r"\\?\C:\a\\b",
            r"\\?\C:\a/b",
            r"\\?\UNC\server\share\prn",
            // Neither a drive nor a share.
            r"\\?\C:",
            r"\\?\UNC\server",
            r"\\?\UNC\",
            r"\\?\Volume{b75e2c83-0000-0000-0000-602f00000000}\shop",
            r"\\.\C:\shop",
        ] {
            assert_eq!(plain_text(kept), None, "{kept}");
        }
    }

    #[test]
    fn a_long_path_keeps_the_mark() {
        // In the units of Windows: `é` is one, not the two of its bytes.
        for letter in ["a", "é"] {
            let of = |length: usize| format!(r"\\?\C:\{}", letter.repeat(length - 3));
            assert!(plain_text(&of(TOO_LONG - 1)).is_some());
            assert_eq!(plain_text(&of(TOO_LONG)), None);
        }
        let share = format!(r"\\?\UNC\server\share\{}", "a".repeat(TOO_LONG));
        assert_eq!(plain_text(&share), None);
    }

    #[test]
    fn what_is_shown_has_no_mark_whatever_its_length() {
        let long = format!(r"C:\{}\aux", "a".repeat(300));
        assert_eq!(unmarked_text(&format!(r"\\?\{long}")), long);
        for (given, expected) in [
            (r"\\?\C:\Nora", r"C:\Nora"),
            (r"\\?\unc\server\share\x", r"\\server\share\x"),
            ("//?/C:/Nora", "C:/Nora"),
            ("//?/UNC/server/share", r"\\server/share"),
            (r"C:\Nora", r"C:\Nora"),
            ("/home/nora", "/home/nora"),
            (r"\\?\Volume{1}\x", r"\\?\Volume{1}\x"),
        ] {
            assert_eq!(unmarked_text(given), expected);
        }
    }

    #[test]
    fn only_windows_changes_a_path() {
        let given = Path::new(r"\\?\C:\Nora\shop");
        let expected = if cfg!(windows) {
            Path::new(r"C:\Nora\shop")
        } else {
            given
        };
        assert_eq!(plain(given), expected);
        assert_eq!(unmarked(given), expected);
        let own = Path::new(r"\\?\C:\Nora\aux");
        assert_eq!(plain(own), own);
    }

    /// The disk itself says that both names lead to the same folder.
    #[test]
    fn a_real_folder_is_the_same_without_the_mark() {
        let dir = std::env::temp_dir().join(format!("vyron-plain-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let real = dir.canonicalize().unwrap();
        let short = plain(&real);
        assert!(!short.to_string_lossy().starts_with(r"\\"), "{short:?}");
        assert_eq!(short.canonicalize().unwrap(), real);
        // One that only the mark can name.
        #[cfg(windows)]
        for name in ["aux", "shop.", "a".repeat(240).as_str()] {
            let folder = real.join(name);
            std::fs::create_dir(&folder).unwrap();
            assert_eq!(plain(&folder), folder);
            std::fs::remove_dir(&folder).unwrap();
        }
        std::fs::remove_dir_all(real).unwrap();
    }
}
