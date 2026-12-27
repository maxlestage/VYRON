//! What Git has of a file, read and written as the file itself is: its
//! letters are not always in UTF-8.

use std::ops::Range;
use std::path::Path;
use vyron_core::Strings;
use vyron_filesystem::text::{self, characters};
use vyron_filesystem::{Encoding, LineEnding};
use vyron_git::{Form, GitError, Repo};

/// How Git keeps the letters of a file written in `encoding`.
fn kept_as(repo: &Repo, path: &Path, encoding: Encoding) -> Encoding {
    match encoding {
        Encoding::Utf8 | Encoding::Utf8Bom => encoding,
        // Git writes such a file in another encoding than its own, UTF-8.
        _ if repo.attribute(path, "working-tree-encoding").is_some() => Encoding::Utf8,
        _ => encoding,
    }
}

/// The text of a file in the last commit, or `None` if it is not there.
pub(crate) fn of_last_commit(repo: &Repo, path: &Path, encoding: Encoding) -> Option<String> {
    let bytes = repo.head_bytes(path)?;
    Some(text::decode_as(&bytes, kept_as(repo, path, encoding)).text)
}

/// Stages the changes of `lines`, and only them. The rest of what is staged
/// does not change by a byte; where that cannot be, nothing is staged.
pub(crate) fn stage_lines(
    repo: &Repo,
    path: &Path,
    now: &str,
    lines: Range<usize>,
    (encoding, line_ending): (Encoding, LineEnding),
    t: &'static Strings,
) -> Result<bool, GitError> {
    // What Git keeps of it is made by a program, as the note that stands for
    // a large file.
    if repo.attribute(path, "filter").is_some() && repo.index_bytes(path).is_some() {
        return Err(GitError::Failed(t.hunk_whole_file.to_owned()));
    }
    let kept = kept_as(repo, path, encoding);
    let new = repo.index_bytes(path).is_none();
    // It starts with the mark of its encoding, or not, as it does there.
    let like = |bytes: &[u8]| match kept {
        Encoding::Utf8 | Encoding::Utf8Bom if !new => {
            if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
                Encoding::Utf8Bom
            } else {
                Encoding::Utf8
            }
        }
        // Written as the file is: Git changes it itself.
        _ if new => encoding,
        kept => kept,
    };
    let form = Form {
        read: &|bytes| {
            let encoding = like(bytes);
            let text = characters(bytes, encoding).0;
            let faithful = new || text::encode(&text, encoding, LineEnding::Lf) == bytes;
            faithful
                .then_some(text)
                .ok_or_else(|| t.hunk_whole_file.to_owned())
        },
        write: &|text, bytes| {
            let encoding = like(bytes);
            match text::unwritable(text, encoding) {
                Some(_) => Err(t.hunk_whole_file.to_owned()),
                None => Ok(text::encode(text, encoding, LineEnding::Lf)),
            }
        },
        crlf: line_ending == LineEnding::Crlf,
    };
    repo.stage_lines(path, now, lines, &form)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use vyron_core::i18n::Locale;

    /// A repository with one file committed, and what Git is to do of it.
    fn repository(name: &str, attributes: &str, was: &[u8]) -> Option<(PathBuf, Repo, PathBuf)> {
        if !vyron_git::available() {
            eprintln!("no git: skipped");
            return None;
        }
        let folder = format!("vyron-ui-git-text-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(folder);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        vyron_git::init(&dir).unwrap();
        let repo = Repo::discover(&dir).unwrap();
        // Whatever the computer that runs this says.
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("core.autocrlf", "false"),
            ("filter.up.clean", "tr a-z A-Z"),
        ] {
            repo.output(&["config", key, value]).unwrap();
        }
        let file = repo.root().join("a.txt");
        std::fs::write(repo.root().join(".gitattributes"), attributes).unwrap();
        std::fs::write(&file, was).unwrap();
        repo.stage_all().unwrap();
        repo.commit("first", false).unwrap();
        Some((dir, repo, file))
    }

    /// What is staged once `now` is written and its first line is staged.
    fn first_line(repo: &Repo, file: &Path, now: &[u8]) -> Result<Vec<u8>, String> {
        std::fs::write(file, now).unwrap();
        let read = text::decode_as(now, text::guess(now));
        let form = (read.encoding, read.line_ending);
        let t = Locale::En.strings();
        match stage_lines(repo, file, &read.text, 0..1, form, t) {
            Ok(staged) => {
                assert!(staged);
                Ok(repo.index_bytes(file).unwrap())
            }
            Err(e) => Err(e.to_string()),
        }
    }

    const LATIN: &[u8] =
        b"un\nLe caf\xE9 est pr\xEAt, la for\xEAt \xE9t\xE9 comme l'\xE9l\xE8ve.\nfin\n";

    #[test]
    fn a_file_of_an_older_encoding_keeps_its_accents() {
        let Some((dir, repo, file)) = repository("latin", "", LATIN) else {
            return;
        };
        let encoding = text::guess(LATIN);
        assert!(!encoding.is_unicode(), "{encoding}");
        // Nothing changed: the text of the commit is that of the file.
        let told = of_last_commit(&repo, &file, encoding).unwrap();
        assert_eq!(told, text::decode_as(LATIN, encoding).text);
        assert!(told.contains("café"));
        let now = [&b"\xE9t\xE9"[..], &LATIN[2..], b"et apr\xE8s\n"].concat();
        let staged = first_line(&repo, &file, &now).unwrap();
        assert_eq!(staged, [&b"\xE9t\xE9"[..], &LATIN[2..]].concat());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_mark_of_a_file_and_the_ends_of_its_lines_stay() {
        let mixed = b"\xEF\xBB\xBFone\r\ntwo\nthree\r\nfour";
        let Some((dir, repo, file)) = repository("mark", "", mixed) else {
            return;
        };
        let now = b"\xEF\xBB\xBFONE\r\ntwo\r\nthree\r\nfour\r\nfive\r\n";
        assert_eq!(
            first_line(&repo, &file, now).unwrap(),
            b"\xEF\xBB\xBFONE\r\ntwo\nthree\r\nfour"
        );
        // A new file of Windows is staged as it is.
        let new = repo.root().join("new.txt");
        assert_eq!(
            first_line(&repo, &new, b"x\r\ny\r\n").unwrap(),
            b"x\r\ny\r\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_git_keeps_in_utf_8_is_staged_in_utf_8() {
        let wide = |text: &str| text::encode(text, Encoding::Utf16Le, LineEnding::Lf);
        let attributes = "a.txt working-tree-encoding=UTF-16\n";
        let was = wide("un\nété\n");
        let Some((dir, repo, file)) = repository("wide", attributes, &was) else {
            return;
        };
        assert_eq!(repo.head_bytes(&file).unwrap(), "un\nété\n".as_bytes());
        let told = of_last_commit(&repo, &file, Encoding::Utf16Le);
        assert_eq!(told.as_deref(), Some("un\nété\n"));
        let staged = first_line(&repo, &file, &wide("deux\nété\nfin\n")).unwrap();
        assert_eq!(staged, "deux\nété\n".as_bytes());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_cannot_be_staged_alone_is_said() {
        let t = Locale::En.strings();
        // The file became UTF-8 since: the rest would lose its accents.
        let Some((dir, repo, file)) = repository("since", "", LATIN) else {
            return;
        };
        let now = "été\nLe café est prêt.\nfin\n".as_bytes();
        assert_eq!(
            first_line(&repo, &file, now).unwrap_err(),
            t.hunk_whole_file
        );
        assert_eq!(repo.index_bytes(&file).unwrap(), LATIN);
        let _ = std::fs::remove_dir_all(&dir);
        // Git keeps what a program made of it, as for a large file.
        let Some((dir, repo, file)) = repository("filter", "a.txt filter=up\n", b"one\ntwo\n")
        else {
            return;
        };
        assert_eq!(
            first_line(&repo, &file, b"1\ntwo\n").unwrap_err(),
            t.hunk_whole_file
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
