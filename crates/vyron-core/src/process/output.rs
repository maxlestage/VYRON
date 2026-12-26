//! What a program writes, read line by line on a thread of its own. The last
//! line may have no line break, and a program left behind may hold the
//! output open: that line is not lost, and nobody waits for the other one.
//! One that never ends its line does not fill the memory.

use std::io::{BufRead, BufReader, Read};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

/// The longest line kept whole; a longer one is given in pieces.
const LONGEST: usize = 64 * 1024;

#[derive(Default)]
struct Rest {
    /// The start of a line whose end did not come.
    line: Vec<u8>,
    /// Nobody listens any more.
    over: bool,
}

/// An output being read.
pub struct Output {
    rest: Arc<Mutex<Rest>>,
    thread: JoinHandle<()>,
}

fn locked(rest: &Mutex<Rest>) -> MutexGuard<'_, Rest> {
    rest.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Output {
    /// Reads `from` until its end, or until `say` answers that nobody
    /// listens. `say` is given each line, with its line break when it has
    /// one: neither the last one nor the pieces of a very long one do. An
    /// error when the system cannot start a thread.
    pub fn read(
        name: &str,
        from: impl Read + Send + 'static,
        mut say: impl FnMut(&[u8]) -> bool + Send + 'static,
    ) -> std::io::Result<Output> {
        let rest = Arc::new(Mutex::new(Rest::default()));
        let kept = rest.clone();
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let mut reader = BufReader::new(from);
                loop {
                    let (size, heard) = match reader.fill_buf() {
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Ok([]) | Err(_) => break,
                        Ok(bytes) => {
                            let end = bytes.iter().position(|b| *b == b'\n');
                            let size = end.map_or(bytes.len(), |at| at + 1);
                            // Said while it is held: a line is either said or
                            // the last one, never both nor none.
                            let mut rest = locked(&kept);
                            if rest.over {
                                return;
                            }
                            rest.line.extend_from_slice(&bytes[..size]);
                            if end.is_some() || rest.line.len() >= LONGEST {
                                let line = std::mem::take(&mut rest.line);
                                (size, say(&line))
                            } else {
                                (size, true)
                            }
                        }
                    };
                    if !heard {
                        return;
                    }
                    reader.consume(size);
                }
                let mut rest = locked(&kept);
                let line = std::mem::take(&mut rest.line);
                if !rest.over && !line.is_empty() {
                    say(&line);
                }
            })?;
        Ok(Output { rest, thread })
    }

    /// Whether it was read to its end.
    pub fn is_finished(&self) -> bool {
        self.thread.is_finished()
    }

    /// Stops listening. Gives the line whose end did not come, if there is
    /// one: every line before it was said.
    pub fn leave(self) -> Option<Vec<u8>> {
        let mut rest = locked(&self.rest);
        rest.over = true;
        let line = std::mem::take(&mut rest.line);
        (!line.is_empty()).then_some(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn a_line_that_never_ends_is_given_in_pieces() {
        let (sender, said) = channel();
        let much = std::io::repeat(b'a').take(LONGEST as u64 * 2 + 5);
        let output = Output::read("vyron-test-long", much, move |line| {
            sender.send(line.to_vec()).is_ok()
        });
        let pieces: Vec<usize> = said.iter().map(|line| line.len()).collect();
        assert_eq!(pieces.iter().sum::<usize>(), LONGEST * 2 + 5);
        assert!(pieces.len() == 3 && pieces[0] < LONGEST * 2, "{pieces:?}");
        assert_eq!(output.unwrap().leave(), None);
    }

    /// The pipe is held by a program that says nothing more.
    #[test]
    fn a_line_without_its_break_is_given_to_the_one_who_leaves() {
        let (from, mut to) = std::io::pipe().unwrap();
        let (sender, said) = channel();
        let output = Output::read("vyron-test-last", from, move |line| {
            sender.send(line.to_vec()).is_ok()
        });
        std::io::Write::write_all(&mut to, b"one\nthe last").unwrap();
        assert_eq!(said.recv().unwrap(), b"one\n");
        let output = output.unwrap();
        while locked(&output.rest).line != b"the last" {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(!output.is_finished());
        assert_eq!(output.leave().as_deref(), Some(&b"the last"[..]));
        drop(to);
        assert!(said.recv().is_err());
    }
}
