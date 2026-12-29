//! What was downloaded with a file: the lists of prints its author gives,
//! and the signatures. The file is compared with them.

use super::hashes::Sums;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use vyron_artifacts::PROVENANCE;

/// A list of prints is a few lines: what is longer is something else.
const LONGEST: u64 = 1024 * 1024;

/// How the files of signatures end.
const SIGNATURES: &[&str] = &["asc", "sig", "gpg", "sign"];

/// What a list says of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Says {
    /// It has this very content.
    Same,
    /// It has this very content, under another name: `shop (1).zip`.
    Under(String),
    /// Its name has another content there.
    Other,
}

/// A list found beside a file, that knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct List {
    /// Where it is.
    pub path: PathBuf,
    /// What it says of the file.
    pub says: Says,
}

/// A line of a list.
#[derive(Debug, PartialEq, Eq)]
struct Line<'a> {
    print: String,
    /// None in the list of one file, that does not always name it.
    name: Option<&'a str>,
}

/// SHA-256 or SHA-512: the others no longer prove anything.
fn is_print(word: &str) -> bool {
    matches!(word.len(), 64 | 128) && word.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Reads a line, as `sha256sum` or as the BSD write it.
fn line(text: &str) -> Option<Line<'_>> {
    let text = text.trim();
    if let Some((before, print)) = text.rsplit_once(" = ") {
        let (kind, name) = before.split_once(" (")?;
        let known = kind.starts_with("SHA") && is_print(print);
        return known.then(|| Line {
            print: print.to_ascii_lowercase(),
            name: name.strip_suffix(')'),
        });
    }
    let (print, name) = match text.split_once(char::is_whitespace) {
        Some((print, name)) => (print, Some(name.trim_start())),
        None => (text, None),
    };
    is_print(print).then(|| Line {
        print: print.to_ascii_lowercase(),
        name: name.map(|name| name.strip_prefix('*').unwrap_or(name)),
    })
}

/// The last part of a name written on any system.
fn last(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

/// What this list says of the file `name`. None when it does not know it.
/// `alone` when the list is of this file only.
fn says(list: &str, name: &str, sums: &Sums, alone: bool) -> Option<Says> {
    let lines: Vec<Line> = list.lines().filter_map(line).collect();
    let same = |line: &&Line| line.print == sums.sha256 || line.print == sums.sha512;
    let named = |line: &&Line| match line.name {
        Some(there) => last(there) == name,
        None => alone && lines.len() == 1,
    };
    if lines.iter().filter(named).any(|line| same(&line)) {
        return Some(Says::Same);
    }
    // Another folder of the list may have a file of this name: its content
    // is not this one either.
    if lines.iter().any(|line| named(&line)) {
        return Some(Says::Other);
    }
    let there = lines.iter().find(same)?.name?;
    Some(Says::Under(last(there).to_owned()))
}

/// Whether this name is the one of a list of prints.
fn is_list(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    let sums = name.contains("SHA") && name.contains("SUM") || name.contains("CHECKSUM");
    sums && !is_signature(&name)
}

fn is_signature(name: &str) -> bool {
    let end = Path::new(name).extension().and_then(|end| end.to_str());
    end.is_some_and(|end| SIGNATURES.iter().any(|one| end.eq_ignore_ascii_case(one)))
}

/// The list of this file alone: `shop.zip.sha256`.
fn is_its_own(list: &str, name: &str) -> bool {
    list.strip_prefix(name)
        .and_then(|end| end.strip_prefix('.'))
        .is_some_and(|end| end.to_ascii_lowercase().starts_with("sha") && !is_signature(end))
}

/// A short file, whole. None when it is long, or cannot be read.
fn short(path: &Path) -> Option<Vec<u8>> {
    let mut content = Vec::new();
    let file = File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    file.take(LONGEST + 1).read_to_end(&mut content).ok()?;
    (content.len() as u64 <= LONGEST).then_some(content)
}

/// The lists beside `file` that know it, by their name; the ones that say the
/// same first.
pub fn lists(file: &Path, sums: &Sums) -> Vec<List> {
    let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else {
        return Vec::new();
    };
    let name = name.to_string_lossy();
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<List> = entries
        .filter_map(|entry| {
            let list = entry.file_name();
            let list = list.to_string_lossy();
            let alone = is_its_own(&list, &name);
            if list == name || !(alone || is_list(&list)) {
                return None;
            }
            let content = short(&entry.path())?;
            let says = says(&String::from_utf8_lossy(&content), &name, sums, alone)?;
            Some(List {
                path: entry.path(),
                says,
            })
        })
        .collect();
    found.sort_by_cached_key(|list| (list.says == Says::Other, list.path.clone()));
    found
}

/// The file beside this one that says how the files were made, and its text.
pub fn provenance(file: &Path) -> Option<(PathBuf, String)> {
    let path = file.with_file_name(PROVENANCE);
    let text = String::from_utf8(short(&path)?).ok()?;
    Some((path, text))
}

/// The signatures beside this file, of it.
pub fn signatures(file: &Path) -> Vec<PathBuf> {
    let Some(name) = file.file_name() else {
        return Vec::new();
    };
    let of = |end: &&str| {
        let mut name = name.to_owned();
        name.push(format!(".{end}"));
        file.with_file_name(name)
    };
    let all = SIGNATURES.iter().map(of);
    all.filter(|path| path.is_file()).collect()
}

#[cfg(test)]
mod tests {
    use super::super::hashes::sums;
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn of(list: &str, name: &str) -> Option<Says> {
        says(list, name, &sums(b"abc"), false)
    }

    fn other() -> String {
        "0".repeat(64)
    }

    #[test]
    fn a_list_is_read_however_it_is_written() {
        let long = sums(b"abc").sha512;
        for list in [
            format!("{ABC}  shop.zip\n"),
            format!("{} *shop.zip\r\n", ABC.to_uppercase()),
            format!("{ABC}  ./out/shop.zip"),
            format!("{ABC}  out\\shop.zip"),
            format!("SHA256 (shop.zip) = {ABC}"),
            format!("{long}  shop.zip"),
            format!("# made by hand\n\n{}  other.zip\n{ABC}  shop.zip", other()),
        ] {
            assert_eq!(of(&list, "shop.zip"), Some(Says::Same), "{list}");
        }
    }

    #[test]
    fn another_content_or_another_name_is_told() {
        let changed = format!("{}  shop.zip", other());
        assert_eq!(of(&changed, "shop.zip"), Some(Says::Other));
        let named = format!("{ABC}  shop.zip");
        let under = Says::Under("shop.zip".into());
        assert_eq!(of(&named, "shop (1).zip"), Some(under));
        // The list of other files, or one too weak to prove anything.
        let short = sums(b"abc").md5;
        for list in [format!("{}  a.zip", other()), format!("{short}  shop.zip")] {
            assert_eq!(of(&list, "shop.zip"), None, "{list}");
        }
    }

    #[test]
    fn a_list_of_one_file_does_not_have_to_name_it() {
        let alone = |list: &str| says(list, "shop.zip", &sums(b"abc"), true);
        assert_eq!(alone(ABC), Some(Says::Same));
        assert_eq!(alone(&other()), Some(Says::Other));
        // A list of several does.
        assert_eq!(of(ABC, "shop.zip"), None);
    }

    #[test]
    fn what_is_beside_a_file_is_found_by_its_name() {
        for name in ["SHA256SUMS", "sha256sum.txt", "SHASUMS256.txt"] {
            assert!(is_list(name), "{name}");
        }
        assert!(is_list("shop_1.5_checksums.txt"));
        for name in [
            "SHA256SUMS.asc",
            "sha256sum.txt.sig",
            "shop.zip",
            "sums.csv",
        ] {
            assert!(!is_list(name), "{name}");
        }
        assert!(is_its_own("shop.zip.sha256", "shop.zip"));
        for name in ["shop.zip.sig", "shop.zip", "other.zip.sha256"] {
            assert!(!is_its_own(name, "shop.zip"), "{name}");
        }
    }
}
