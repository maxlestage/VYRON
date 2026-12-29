//! The files of a release, on their way to the server.

use super::{Failed, File, Said};
use crate::Fault;
use std::cell::Cell;
use std::io::{self, Read};

/// The name of a file there. GitHub writes a dot in place of what is not a
/// letter, a digit or one of `.`, `-`, `_` and `+`, and GitLab refuses most of
/// it: the same is done for every service, and can be shown before.
pub fn name_there(name: &str) -> String {
    let one = |c: char| match c {
        'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '-' | '_' | '+' => c,
        _ => '.',
    };
    let name: String = name.chars().map(one).collect();
    let name = name.trim_matches('.');
    match name {
        "" => "file".to_owned(),
        name => name.to_owned(),
    }
}

/// A file being read: it says how far it is, stops when it is asked to, and
/// gives as many bytes as were told, or fails.
pub(super) struct Reading<'a> {
    from: Box<dyn Read>,
    size: u64,
    read: u64,
    at: usize,
    said: Said<'a>,
    /// Why it did not go to its end, when that comes from here.
    broken: &'a Cell<Option<Fault>>,
}

impl Reading<'_> {
    /// Says how far it is.
    fn tell(&self) -> io::Result<()> {
        if (self.said)(self.at, self.read) {
            return Ok(());
        }
        self.broken.set(Some(Fault::Stopped));
        Err(io::Error::other("stopped"))
    }
}

impl Read for Reading<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.read == 0 {
            self.tell()?;
        }
        let left = usize::try_from(self.size - self.read).unwrap_or(usize::MAX);
        let room = into.len().min(left);
        if room == 0 {
            return Ok(0);
        }
        let got = self.from.read(&mut into[..room]);
        if !matches!(got, Ok(1..)) {
            // It cannot be read any more, or is shorter than it was.
            self.broken.set(Some(Fault::NoFile));
        }
        let got = got?;
        if got == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.read += got as u64;
        self.tell()?;
        Ok(got)
    }
}

/// Opens the file number `at`, and gives it to `send`.
pub(super) fn sent<T>(
    at: usize,
    file: &File,
    said: Said,
    send: impl FnOnce(&mut Reading) -> Result<T, Fault>,
) -> Result<T, Failed> {
    let failed = |fault| Failed {
        fault,
        file: Some(at),
        left: false,
    };
    let from = (file.open)().map_err(|_| failed(Fault::NoFile))?;
    let broken = Cell::new(None);
    let mut reading = Reading {
        from,
        size: file.size,
        read: 0,
        at,
        said,
        broken: &broken,
    };
    let done = send(&mut reading);
    let done = done.map_err(|fault| failed(broken.take().unwrap_or(fault)))?;
    // The server can take its time to answer: they may have stopped since.
    if said(at, file.size) {
        return Ok(done);
    }
    Err(Failed {
        left: true,
        ..failed(Fault::Stopped)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_the_same_on_every_service() {
        for (name, there) in [
            ("vyron-1.2.0+linux_x64.zip", "vyron-1.2.0+linux_x64.zip"),
            ("Mon app (été).zip", "Mon.app...t...zip"),
            ("..\\a/b", "a.b"),
            ("été", "t"),
            ("…", "file"),
            ("a\"\r\nX: y", "a...X..y"),
        ] {
            assert_eq!(name_there(name), there, "{name:?}");
        }
    }
}
