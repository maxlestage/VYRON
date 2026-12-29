//! What the archive of a package holds, read without writing anything: the
//! `.tgz` of npm, the `.tar.gz` and the `.whl` of Python.

use flate2::read::GzDecoder;
use std::fs::File;
use std::io::{self, BufReader, Error, ErrorKind, Read, Seek, SeekFrom};
use std::path::Path;

/// The most files told: a package has a few hundreds.
const MOST: usize = 200_000;

/// The most bytes read out of one that is compressed.
const MOST_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// The longest name.
const LONGEST: u64 = 64 * 1024;

/// What is told of each file: its name, its size, and what it holds when it
/// can be read.
pub(super) type Told<'a> = dyn FnMut(&str, u64, Option<&mut dyn Read>) + 'a;

/// Tells each file of the archive at `path`.
pub(super) fn read(path: &Path, told: &mut Told) -> io::Result<()> {
    let name = path.to_string_lossy().to_ascii_lowercase();
    let file = File::open(path)?;
    if name.ends_with(".whl") || name.ends_with(".zip") {
        return zip(file, told);
    }
    tar(GzDecoder::new(BufReader::new(file)).take(MOST_BYTES), told)
}

fn wrong(what: &str) -> Error {
    Error::new(ErrorKind::InvalidData, what.to_owned())
}

/// The text of a field, up to its first zero.
fn field(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

/// A number written in octal, or in bytes when it is a very large one.
fn number(bytes: &[u8]) -> Option<u64> {
    if bytes[0] & 0x80 != 0 {
        let (first, rest) = bytes.split_first()?;
        let start = u64::from(first & 0x7f);
        return rest.iter().try_fold(start, |sum, &byte| {
            sum.checked_mul(256)?.checked_add(u64::from(byte))
        });
    }
    let text = field(bytes);
    match text.trim() {
        "" => Some(0),
        text => u64::from_str_radix(text, 8).ok(),
    }
}

/// The path and the size that a header beside the file says: `12 path=a/b\n`.
fn beside(text: &[u8]) -> (Option<String>, Option<u64>) {
    let (mut path, mut size) = (None, None);
    let mut left = text;
    while let Some(space) = left.iter().position(|&b| b == b' ') {
        let long = std::str::from_utf8(&left[..space]).ok();
        let Some(long) = long.and_then(|long| long.parse::<usize>().ok()) else {
            break;
        };
        let Some(record) = left.get(space + 1..long) else {
            break;
        };
        let record = String::from_utf8_lossy(record);
        match record.trim_end_matches('\n').split_once('=') {
            Some(("path", said)) => path = Some(said.to_owned()),
            Some(("size", said)) => size = said.parse().ok(),
            _ => {}
        }
        left = &left[long..];
    }
    (path, size)
}

fn tar(mut from: impl Read, told: &mut Told) -> io::Result<()> {
    let (mut long, mut large) = (None, None);
    let mut seen = 0;
    let mut head = [0; 512];
    loop {
        match from.read_exact(&mut head) {
            Ok(()) => {}
            // Some end without the two empty blocks.
            Err(why) if why.kind() == ErrorKind::UnexpectedEof && seen > 0 => return Ok(()),
            Err(why) => return Err(why),
        }
        if head.iter().all(|&byte| byte == 0) {
            return Ok(());
        }
        let said = number(&head[124..136]).ok_or_else(|| wrong("size"))?;
        let kind = head[156];
        let size = match kind {
            b'x' | b'g' | b'L' | b'K' => said,
            _ => large.take().unwrap_or(said),
        };
        let mut inside = from.by_ref().take(size);
        match kind {
            b'x' | b'L' => {
                let mut text = Vec::new();
                inside.by_ref().take(LONGEST).read_to_end(&mut text)?;
                if kind == b'L' {
                    long = Some(field(&text));
                } else {
                    let (path, size) = beside(&text);
                    long = path.or(long);
                    large = size;
                }
            }
            // What all the files share, and the name a link leads to.
            b'g' | b'K' => {}
            _ => {
                let mut name = field(&head[..100]);
                if &head[257..262] == b"ustar" && head[263] == b'0' {
                    let start = field(&head[345..500]);
                    if !start.is_empty() {
                        name = format!("{start}/{name}");
                    }
                }
                let name = long.take().unwrap_or(name);
                if kind != b'5' && !name.ends_with('/') {
                    seen += 1;
                    if seen > MOST {
                        return Err(wrong("too many files"));
                    }
                    told(&name, size, Some(&mut inside));
                }
            }
        }
        // What was not read, then up to the next block.
        io::copy(&mut inside, &mut io::sink())?;
        if inside.limit() > 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        let rest = size.next_multiple_of(512) - size;
        io::copy(&mut from.by_ref().take(rest), &mut io::sink())?;
    }
}

/// Two bytes, the least first.
fn two(bytes: &[u8], at: usize) -> Option<usize> {
    let bytes = bytes.get(at..at + 2)?;
    Some(usize::from(u16::from_le_bytes([bytes[0], bytes[1]])))
}

/// Four bytes, the least first.
fn four(bytes: &[u8], at: usize) -> Option<u64> {
    let bytes = bytes.get(at..at + 4)?.try_into().ok()?;
    Some(u64::from(u32::from_le_bytes(bytes)))
}

/// Tells the files of the list that a zip ends with.
fn zip(mut file: File, told: &mut Told) -> io::Result<()> {
    const END: &[u8] = b"PK\x05\x06";
    const ONE: &[u8] = b"PK\x01\x02";
    let long = file.metadata()?.len();
    // Its end may be followed by a word of 64 KiB.
    let last = long.min(22 + 65_535);
    file.seek(SeekFrom::Start(long - last))?;
    let mut end = Vec::new();
    file.by_ref().take(last).read_to_end(&mut end)?;
    let at = end.windows(4).rposition(|four| four == END);
    let end = at.map(|at| &end[at..]).ok_or_else(|| wrong("zip"))?;
    let list = two(end, 10).zip(four(end, 12)).zip(four(end, 16));
    let ((count, size), from) = list.ok_or_else(|| wrong("zip"))?;
    if from == u64::from(u32::MAX) || from + size > long {
        return Err(wrong("zip"));
    }
    file.seek(SeekFrom::Start(from))?;
    let mut list = Vec::new();
    file.take(size).read_to_end(&mut list)?;
    let mut left = &list[..];
    for _ in 0..count {
        let one = || {
            let ends = 46 + two(left, 28)?;
            let name = left.starts_with(ONE).then(|| left.get(46..ends))??;
            let next = ends + two(left, 30)? + two(left, 32)?;
            Some((name, four(left, 24)?, left.get(next..)?))
        };
        let (name, size, next) = one().ok_or_else(|| wrong("zip"))?;
        let name = String::from_utf8_lossy(name);
        if !name.ends_with('/') {
            told(&name, size, None);
        }
        left = next;
    }
    Ok(())
}
