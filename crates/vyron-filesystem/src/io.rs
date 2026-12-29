//! Reading text files within a limit, and saving them without ever leaving a
//! half-written file behind.

use crate::stamp::Stamp;
use crate::text::{self, Decoded};
use std::fmt;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use vyron_core::safe_file;

/// Why a file could not be opened as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// The file is larger than the limit of the settings.
    TooLarge {
        /// Its size, in bytes.
        size: u64,
    },
    /// The file is not text.
    Binary,
    /// The system refused (missing file, no permission…).
    Io(String),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::TooLarge { size } => write!(f, "the file is too large ({size} bytes)"),
            ReadError::Binary => f.write_str("the file is not text"),
            ReadError::Io(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for ReadError {}

/// Reads a text file of at most `limit` bytes.
pub fn read_text(path: &Path, limit: u64) -> Result<Decoded, ReadError> {
    text::decode(&read_bytes(path, limit)?).map_err(|_| ReadError::Binary)
}

/// Reads a file of at most `limit` bytes as text in the encoding asked,
/// whatever its bytes are.
pub fn read_text_as(
    path: &Path,
    limit: u64,
    encoding: text::Encoding,
) -> Result<Decoded, ReadError> {
    Ok(text::decode_as(&read_bytes(path, limit)?, encoding))
}

/// The text of a file of `max` bytes at most, each line with its own ending
/// ([`crate::text::decode_as_is`]), to be changed and written again: one that
/// would lose something is refused.
pub fn read_as_is(path: &Path, max: u64) -> Result<Decoded, String> {
    let bytes = read_bytes(path, max).map_err(|e| e.to_string())?;
    let read = text::decode_as_is(&bytes).ok().filter(|read| !read.lossy);
    read.ok_or_else(|| "the file is not text".to_owned())
}

/// The bytes of a file of at most `limit` bytes.
pub fn read_bytes(path: &Path, limit: u64) -> Result<Vec<u8>, ReadError> {
    let size = std::fs::metadata(path)
        .map_err(|e| ReadError::Io(e.to_string()))?
        .len();
    if size > limit {
        return Err(ReadError::TooLarge { size });
    }
    std::fs::read(path).map_err(|e| ReadError::Io(e.to_string()))
}

/// Writes a file atomically: the bytes go into a file beside it, which then
/// takes its place. A crash or a full disk never leaves half a file. The
/// permissions of the file it replaces are kept, and a link stays a link:
/// the file it leads to is the one written. A link to nothing is replaced.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_waiting(path, bytes, None, true).map(|_| ())
}

/// As [`write_atomic`], with these permissions on Unix, those the file had
/// before it was deleted. When it does not `wait` for the disk, the file is
/// whole after a crash of VYRON all the same, and the many files of a tool do
/// not hold the window. Gives what the disk says of the file written.
pub(crate) fn write_waiting(
    path: &Path,
    bytes: &[u8],
    mode: Option<u32>,
    wait: bool,
) -> std::io::Result<Option<Stamp>> {
    // Nothing can say where a link to nothing would make a file: the checks
    // of a path (a link out of the project) look at what is there.
    if path.exists() {
        replace_waiting(&safe_file::real(path), bytes, mode, wait)
    } else {
        replace_waiting(path, bytes, mode, wait)
    }
}

/// As [`write_waiting`], but a link is replaced, and the file it leads to is
/// left alone.
#[cfg_attr(not(unix), allow(unused_variables))]
pub(crate) fn replace_waiting(
    path: &Path,
    bytes: &[u8],
    mode: Option<u32>,
    wait: bool,
) -> std::io::Result<Option<Stamp>> {
    // Two threads can write the same file: each has its own beside it.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("the path names no file"))?;
    let temp = dir.join(format!(
        ".{}.{}-{}.vyron-tmp",
        name.to_string_lossy(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        // Those of a folder are not for a file: a link to one is replaced.
        let before = std::fs::metadata(path).ok().filter(|m| m.is_file());
        // Windows does not let another file take the place of a protected one.
        let held = before.as_ref().map(|m| m.permissions());
        let held = held.filter(|p| cfg!(windows) && p.readonly());
        // Left by a VYRON that had the same number.
        let _ = std::fs::remove_file(&temp);
        // Private until it has the permissions of the file it replaces: what
        // is not for everybody is not shown, even for a moment.
        let mut file = safe_file::create(&temp, before.is_some() || mode.is_some())?;
        file.write_all(bytes)?;
        if wait {
            file.sync_all()?;
        }
        drop(file);
        if let Some(meta) = before {
            std::fs::set_permissions(&temp, meta.permissions())?;
        }
        #[cfg(unix)]
        if let Some(mode) = mode {
            use std::os::unix::fs::PermissionsExt;
            // Not those that run a program as somebody else.
            let mode = std::fs::Permissions::from_mode(mode & 0o777);
            std::fs::set_permissions(&temp, mode)?;
        }
        // Before it takes its place: once there, another program can write it.
        let stamp = Stamp::of(&temp);
        if let Some(mut open) = held.clone() {
            #[expect(clippy::permissions_set_readonly_false, reason = "only on Windows")]
            open.set_readonly(false);
            std::fs::set_permissions(path, open)?;
        }
        let placed = safe_file::rename(&temp, path);
        if let (Err(_), Some(held)) = (&placed, held) {
            // The file that stays is protected as it was.
            let _ = std::fs::set_permissions(path, held);
        }
        placed.map(|()| stamp)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    } else if wait {
        sweep(dir, &name.to_string_lossy());
    }
    result
}

/// How old a file beside another must be to belong to nobody: a VYRON that
/// writes it now takes less.
const LEFT_BEHIND: Duration = Duration::from_secs(60);

/// Takes away what a VYRON killed while it saved this file left beside it:
/// Git would offer it in the next commit.
fn sweep(dir: &Path, name: &str) {
    let start = format!(".{name}.");
    let is_left = |entry: &std::fs::DirEntry| {
        let there = entry.file_name();
        let number = there
            .to_str()
            .and_then(|there| there.strip_prefix(&start)?.strip_suffix(".vyron-tmp"));
        number.is_some_and(|n| n.chars().all(|c| c.is_ascii_digit() || c == '-'))
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|when| when.elapsed().is_ok_and(|age| age > LEFT_BEHIND))
    };
    for left in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if is_left(&left) {
            let _ = std::fs::remove_file(left.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{Encoding, LineEnding};

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-io-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_within_the_limit() {
        let dir = temp_dir("read");
        let file = dir.join("a.txt");
        std::fs::write(&file, "hello\r\n").unwrap();
        let d = read_text(&file, 1024).unwrap();
        assert_eq!(d.text, "hello\n");
        assert_eq!(d.line_ending, LineEnding::Crlf);
        assert_eq!(read_text(&file, 3), Err(ReadError::TooLarge { size: 7 }));
        std::fs::write(&file, [0u8, 1, 2]).unwrap();
        assert_eq!(read_text(&file, 1024), Err(ReadError::Binary));
        assert!(matches!(
            read_text(&dir.join("missing"), 10),
            Err(ReadError::Io(_))
        ));
    }

    #[test]
    fn what_a_killed_vyron_left_goes_with_the_next_save() {
        let dir = temp_dir("left");
        let old = std::time::SystemTime::now() - 2 * LEFT_BEHIND;
        let left = |name: &str, old_one: bool| {
            let file = std::fs::File::create(dir.join(name)).unwrap();
            if old_one {
                file.set_modified(old).unwrap();
            }
        };
        left(".main.rs.41-7.vyron-tmp", true);
        // Another VYRON may be writing this one.
        left(".main.rs.42-0.vyron-tmp", false);
        // Of another file, and what is not ours.
        left(".main.rs.bak.41-8.vyron-tmp", true);
        left(".main.rs.swp", true);
        write_atomic(&dir.join("main.rs"), b"fn main() {}\n").unwrap();
        let mut there: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        there.sort();
        let kept = [
            ".main.rs.42-0.vyron-tmp",
            ".main.rs.bak.41-8.vyron-tmp",
            ".main.rs.swp",
            "main.rs",
        ];
        assert_eq!(there, kept);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saves_atomically_and_leaves_nothing_behind() {
        let dir = temp_dir("write");
        let file = dir.join("main.rs");
        write_atomic(&file, b"fn main() {}\n").unwrap();
        write_atomic(
            &file,
            &crate::text::encode("été\n", Encoding::Utf8Bom, LineEnding::Crlf),
        )
        .unwrap();
        assert_eq!(
            std::fs::read(&file).unwrap(),
            b"\xEF\xBB\xBF\xC3\xA9t\xC3\xA9\r\n"
        );
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["main.rs"]);
    }

    #[cfg(unix)]
    #[test]
    fn keeps_the_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("perm");
        let file = dir.join("run.sh");
        std::fs::write(&file, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        write_atomic(&file, b"#!/bin/sh\necho hi\n").unwrap();
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_stays_a_link() {
        let dir = temp_dir("link");
        let (real, link) = (dir.join("real.txt"), dir.join("link.txt"));
        std::fs::write(&real, "one").unwrap();
        std::os::unix::fs::symlink("real.txt", &link).unwrap();
        write_atomic(&link, b"two").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(std::fs::read(&real).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        // Unless it leads to nothing, or is itself to be replaced.
        std::fs::remove_file(&real).unwrap();
        write_atomic(&link, b"three").unwrap();
        assert!(!std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert!(!real.exists());
        std::fs::write(&real, "one").unwrap();
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink("real.txt", &link).unwrap();
        replace_waiting(&link, b"four", None, true).unwrap();
        assert_eq!(std::fs::read(&real).unwrap(), b"one");
        assert_eq!(std::fs::read(&link).unwrap(), b"four");
    }

    #[test]
    fn two_threads_can_write_the_same_file() {
        let dir = temp_dir("threads");
        let file = dir.join("same.txt");
        std::thread::scope(|scope| {
            for letter in *b"abcd" {
                let file = &file;
                scope.spawn(move || {
                    for _ in 0..10 {
                        // Windows can refuse a file asked too often.
                        let done = write_atomic(file, &[letter; 20_000]);
                        assert!(done.is_ok() || cfg!(windows), "{done:?}");
                    }
                });
            }
        });
        let bytes = std::fs::read(&file).unwrap();
        assert_eq!(bytes.len(), 20_000);
        assert!(bytes.iter().all(|b| *b == bytes[0]), "one of them, whole");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }
}
