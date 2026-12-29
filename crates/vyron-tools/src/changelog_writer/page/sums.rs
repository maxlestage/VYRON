//! What lets a person check the files they download: a list of their prints,
//! as `sha256sum` writes it and reads it, and the signature of this list.

use sha2::{Digest, Sha256};
use std::io::{self, Read};

/// The name everyone looks for.
pub(super) const SUMS: &str = "SHA256SUMS";

/// Whether this name is that of the list, or of its signature: systems that do
/// not tell `a` from `A` would put one in place of the other.
pub(super) fn is_ours(name: &str) -> bool {
    name.to_ascii_uppercase().starts_with(SUMS)
}

fn written(sum: Sha256) -> String {
    let sum = sum.finalize();
    sum.iter().map(|b| format!("{b:02x}")).collect()
}

/// The print of what `from` gives, `size` bytes. `said` is told how far it is,
/// and says whether to go on; none when it does not.
pub(super) fn print(
    from: &mut dyn Read,
    size: u64,
    said: &dyn Fn(u64) -> bool,
) -> io::Result<Option<String>> {
    let mut sum = Sha256::new();
    let mut room = vec![0; 256 * 1024];
    let mut read = 0;
    while said(read) {
        let got = from.read(&mut room)?;
        if got == 0 {
            return match read == size {
                true => Ok(Some(written(sum))),
                false => Err(io::ErrorKind::UnexpectedEof.into()),
            };
        }
        sum.update(&room[..got]);
        read += got as u64;
    }
    Ok(None)
}

/// The print of these bytes.
pub(super) fn of(content: &[u8]) -> String {
    let mut sum = Sha256::new();
    sum.update(content);
    written(sum)
}

/// The list of these files, by their name there.
pub(super) fn list<'a>(files: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    files
        .map(|(name, print)| format!("{print}  {name}\n"))
        .collect()
}

/// A file on its way, that has to be the one of the list: it fails at its end
/// when it is not.
pub(super) struct Same<R> {
    from: R,
    sum: Sha256,
    left: u64,
    print: String,
}

impl<R: Read> Same<R> {
    pub(super) fn new(from: R, size: u64, print: &str) -> Same<R> {
        Same {
            from,
            sum: Sha256::new(),
            left: size,
            print: print.to_owned(),
        }
    }
}

impl<R: Read> Read for Same<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let got = self.from.read(into)?;
        self.sum.update(&into[..got]);
        self.left = self.left.saturating_sub(got as u64);
        // Nothing is read after the last byte.
        if got > 0 && self.left == 0 && written(self.sum.clone()) != self.print {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(got)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn the_list_is_the_one_of_sha256sum() {
        let print = print(&mut &b"abc"[..], 3, &|_| true).unwrap().unwrap();
        let list = list([("shop.zip", &*print)].into_iter());
        assert_eq!(list, format!("{ABC}  shop.zip\n"));
    }

    #[test]
    fn a_print_is_that_of_a_whole_file_or_there_is_none() {
        assert!(print(&mut &b"ab"[..], 3, &|_| true).is_err());
        assert!(print(&mut &b"abcd"[..], 3, &|_| true).is_err());
        assert_eq!(print(&mut &b"abc"[..], 3, &|_| false).unwrap(), None);
    }

    #[test]
    fn a_file_changed_since_its_print_does_not_arrive() {
        for (there, right) in [(&b"abc"[..], true), (b"abd", false)] {
            let mut file = Same::new(there, 3, ABC);
            assert_eq!(io::copy(&mut file, &mut io::sink()).is_ok(), right);
        }
    }

    #[test]
    fn a_file_of_the_same_name_is_seen() {
        for name in ["SHA256SUMS", "sha256sums.txt", "SHA256SUMS.sig"] {
            assert!(is_ours(name), "{name}");
        }
        assert!(!is_ours("shop.sha256"));
    }
}
