//! Reading text files within a limit, and saving them without ever leaving a
//! half-written file behind.

use crate::text::{self, Decoded};
use std::fmt;
use std::io::Write;
use std::path::Path;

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
/// permissions of the file it replaces are kept.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("the path names no file"))?;
    let temp = dir.join(format!(
        ".{}.{}.vyron-tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    let result = (|| {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        if let Ok(meta) = std::fs::metadata(path) {
            std::fs::set_permissions(&temp, meta.permissions())?;
        }
        std::fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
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
}
