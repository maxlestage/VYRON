//! Another place than the system of this computer where the commands of a
//! project run: its development container, for one. What knows how to start
//! them there says it in words of this computer.

use std::ffi::OsString;
use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// A place where the commands of a project run.
///
/// Its files are those of the project here, under other names: a path is
/// `here` or `there`.
pub trait Room: Debug + Send + Sync {
    /// What tells this place from any other, in a few words: `container
    /// 3f2a9c41d0be`.
    fn name(&self) -> String;

    /// What to start on this computer for `command` to run there, in this
    /// folder of here, with these variables; `mark` is what [`Room::end`]
    /// finds it by. An error says why it cannot.
    fn enter(
        &self,
        command: &str,
        folder: &Path,
        env: &[(OsString, Option<OsString>)],
        mark: &str,
    ) -> Result<Entered, String>;

    /// Ends what was started with this mark, and all it started: what was
    /// started here is gone, and the rest goes on without it.
    fn end(&self, mark: &str);

    /// The name there of a file or a folder of here; none for one that is not
    /// there.
    fn there(&self, path: &Path) -> Option<String>;

    /// Where a file named there is here; none for one that is not of the
    /// project.
    fn here(&self, named: &str) -> Option<PathBuf>;

    /// A text written there, with the names its files have here.
    fn text_here(&self, text: &[u8]) -> Vec<u8>;

    /// Makes a folder there for the one who runs the commands, with the files
    /// of this one of here.
    fn lend(&self, folder: &Path, there: &str) -> Result<(), String>;

    /// Brings what this folder of there holds in this one of here, and takes
    /// it away there. What does not come is not there to be read.
    fn bring(&self, there: &str, folder: &Path);

    /// Copies a file of there, one of a library for one, in this one of here.
    fn copy(&self, there: &str, to: &Path) -> Result<(), String>;

    /// A place like this one for `copy`, a copy of the project: it sees the
    /// copy where this one sees the project, and nothing else of this
    /// computer. [`Room::over`] takes it away. An error says why there is
    /// none.
    fn of_copy(&self, _copy: &Path, _stop: &AtomicBool) -> Result<Arc<dyn Room>, String> {
        Err("There is no such place for a copy.".into())
    }

    /// Nothing runs there any more: a place made for a copy gives back what
    /// was written in it, and goes.
    fn over(&self) {}
}

/// What enters a [`Room`].
#[derive(Clone, PartialEq, Eq)]
pub struct Entered {
    /// The program of this computer, and its arguments.
    pub words: Vec<OsString>,
    /// The variables it is given. They may hold a secret.
    pub env: Vec<(OsString, Option<OsString>)>,
}

/// A text of a [`Room`], with the names its files have here; one of this
/// computer stays as it is.
pub fn text_here(room: Option<&dyn Room>, text: Vec<u8>) -> Vec<u8> {
    match room {
        Some(room) => room.text_here(&text),
        None => text,
    }
}

/// A text where what is in the folder `from` is in the folder `to` instead:
/// not what is in another one whose name only begins the same.
pub fn moved(text: &[u8], from: &str, to: &str) -> Vec<u8> {
    let (from, to) = (from.trim_end_matches('/').as_bytes(), to.as_bytes());
    if from.is_empty() || text.len() < from.len() {
        return text.to_vec();
    }
    let in_name = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-') || !b.is_ascii();
    let goes_on = |after: &[u8]| match after {
        [b'.', next, ..] => in_name(next),
        [next, ..] => in_name(next),
        [] => false,
    };
    let mut out = Vec::with_capacity(text.len());
    let mut left = text;
    while let Some(at) = memchr::memmem::find(left, from) {
        let after = &left[at + from.len()..];
        out.extend_from_slice(&left[..at]);
        out.extend_from_slice(if goes_on(after) { from } else { to });
        left = after;
    }
    out.extend_from_slice(left);
    out
}

#[cfg(test)]
mod tests {
    use super::moved;

    #[test]
    fn only_what_is_in_the_folder_is_named_from_another_one() {
        let said = |text: &str| {
            let moved = moved(text.as_bytes(), "/work/shop/", "/home/nora/shop");
            String::from_utf8(moved).unwrap()
        };
        assert_eq!(
            said("/work/shop/a.rs:1 <source>/work/shop</source>, see /work/shop."),
            "/home/nora/shop/a.rs:1 <source>/home/nora/shop</source>, see /home/nora/shop."
        );
        for other in ["/work/shop2/a", "/work/shop-old", "/work/shop.old/a", "a"] {
            assert_eq!(said(other), other);
        }
        assert_eq!(moved(b"/a", "/", "/home"), b"/a");
    }
}
