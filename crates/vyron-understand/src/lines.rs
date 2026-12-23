//! A file of JSON lines VYRON keeps: the runs of the tests, the health of
//! each day, the journal. A line that is not understood, cut or written by
//! another version, hides nothing: it stays in the file, where it was.

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io;
use std::path::Path;
use vyron_core::safe_file::{self, How};

/// The most lines not understood that are kept.
const MOST_UNKNOWN: usize = 200;

/// A line: as it is written, and what it says when it is understood.
pub(crate) struct Line<T> {
    text: Vec<u8>,
    pub(crate) says: Option<T>,
}

impl<T: Serialize> Line<T> {
    /// A line to write.
    pub(crate) fn new(says: T) -> io::Result<Line<T>> {
        Ok(Line {
            text: serde_json::to_vec(&says).map_err(io::Error::other)?,
            says: Some(says),
        })
    }
}

/// The lines of some bytes, without the empty ones.
fn parse<T: DeserializeOwned>(bytes: &[u8]) -> impl Iterator<Item = Line<T>> + '_ {
    bytes
        .split(|b| *b == b'\n')
        .map(<[u8]>::trim_ascii)
        .filter(|line| !line.is_empty())
        .map(|line| Line {
            text: line.to_vec(),
            says: serde_json::from_slice(line).ok(),
        })
}

/// The lines of a file; none when there is no file. One that is no text at
/// all is an error, as one that cannot be read: it is not to be written over.
pub(crate) fn read<T: DeserializeOwned>(file: &Path) -> io::Result<Vec<Line<T>>> {
    let bytes = match std::fs::read(file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        bytes => bytes?,
    };
    let lines: Vec<Line<T>> = parse(&bytes).collect();
    if lines.iter().all(|line| line.says.is_none()) && std::str::from_utf8(&bytes).is_err() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(lines)
}

/// Writes the lines, the oldest forgotten beyond `most`. Those that are not
/// understood are not counted with the others.
pub(crate) fn write<T>(file: &Path, lines: &[Line<T>], most: usize) -> io::Result<()> {
    let known = lines.iter().filter(|line| line.says.is_some()).count();
    let mut old = known.saturating_sub(most);
    let mut unknown = (lines.len() - known).saturating_sub(MOST_UNKNOWN);
    let mut text = Vec::new();
    for line in lines {
        let extra = match line.says {
            Some(_) => &mut old,
            None => &mut unknown,
        };
        if *extra > 0 {
            *extra -= 1;
            continue;
        }
        text.extend_from_slice(&line.text);
        text.push(b'\n');
    }
    safe_file::write(file, &text, How::default(), |_| false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_understood_stays_where_it_was() {
        let dir = std::env::temp_dir().join(format!("vyron-lines-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.jsonl");
        assert!(read::<u32>(&file).unwrap().is_empty());
        // A cut line, one of another version, one that is no text.
        std::fs::write(&file, b"1\n\n[2\n2\r\n{\"new\": 1}\n\xff\n3").unwrap();
        let mut lines = read::<u32>(&file).unwrap();
        let known: Vec<u32> = lines.iter().filter_map(|l| l.says).collect();
        assert_eq!(known, [1, 2, 3]);
        lines.push(Line::new(4).unwrap());
        write(&file, &lines, 2).unwrap();
        let there = std::fs::read(&file).unwrap();
        assert_eq!(there, b"[2\n{\"new\": 1}\n\xff\n3\n4\n");
        // They do not grow for ever.
        std::fs::write(&file, "1\n".to_owned() + &"?\n".repeat(MOST_UNKNOWN + 5)).unwrap();
        write(&file, &read::<u32>(&file).unwrap(), 2).unwrap();
        assert_eq!(read::<u32>(&file).unwrap().len(), MOST_UNKNOWN + 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}
