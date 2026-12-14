//! What the agent asks the language servers of the editor: the symbols
//! of the project by name, the uses of a symbol. The editor answers from
//! the servers it runs; with none, or none in time, the agent uses its own
//! index.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// A question for a language server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// The symbols of the project whose name holds a text.
    Symbols(String),
    /// The places that use the symbol at a place of a file.
    References {
        /// The file, whole.
        path: PathBuf,
        /// The line, from 0.
        line: usize,
        /// The column, from 0.
        character: usize,
    },
}

/// A place a server gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The name of the symbol (empty for a use).
    pub name: String,
    /// Its kind, as the protocol numbers them (12 a function…); 0 for a
    /// use.
    pub kind: u64,
    /// The file, whole.
    pub path: PathBuf,
    /// The line, from 0.
    pub line: usize,
    /// The column, from 0, as the server counts.
    pub character: usize,
}

/// Where the editor sends the answer: None when no server can answer.
pub type Reply = Sender<Option<Vec<Place>>>;

/// The questions waiting for the editor.
pub type Asks = Receiver<(Ask, Reply)>;

/// The way to the language servers of the editor.
#[derive(Debug, Clone)]
pub struct Lookup {
    asks: Sender<(Ask, Reply)>,
    within: Duration,
}

impl Lookup {
    /// A way to the servers, and the questions the editor answers. An
    /// answer later than `within` is not waited for.
    pub fn new(within: Duration) -> (Lookup, Asks) {
        let (asks, waiting) = mpsc::channel();
        (Lookup { asks, within }, waiting)
    }

    /// Asks the servers; None if none answers in time, or the task is
    /// stopped.
    pub fn ask(&self, ask: Ask, cancel: &AtomicBool) -> Option<Vec<Place>> {
        let (reply, answer) = mpsc::channel();
        self.asks.send((ask, reply)).ok()?;
        let end = Instant::now() + self.within;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() || cancel.load(Ordering::Relaxed) {
                return None;
            }
            match answer.recv_timeout(left.min(Duration::from_millis(100))) {
                Ok(found) => return found,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }
}

/// The word for a kind of symbol, as the protocol numbers them.
pub fn kind_name(kind: u64) -> &'static str {
    match kind {
        2 => "module",
        3 => "namespace",
        4 => "package",
        5 => "class",
        6 => "method",
        7 => "property",
        8 => "field",
        9 => "constructor",
        10 => "enum",
        11 => "interface",
        12 => "function",
        13 => "variable",
        14 => "constant",
        22 => "enum member",
        23 => "struct",
        24 => "event",
        25 => "operator",
        26 => "type parameter",
        _ => "symbol",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_comes_back_and_a_late_one_is_not_waited_for() {
        let (lookup, asks) = Lookup::new(Duration::from_millis(300));
        let cancel = AtomicBool::new(false);
        let server = std::thread::spawn(move || {
            // The first is answered, the second never.
            let (ask, reply) = asks.recv().unwrap();
            assert_eq!(ask, Ask::Symbols("Cart".into()));
            let _ = reply.send(Some(vec![Place {
                name: "Cart".into(),
                kind: 23,
                path: "/p/cart.rs".into(),
                line: 1,
                character: 11,
            }]));
            let kept = asks.recv().unwrap();
            std::thread::sleep(Duration::from_millis(600));
            drop(kept);
        });
        let found = lookup.ask(Ask::Symbols("Cart".into()), &cancel).unwrap();
        assert_eq!(found[0].line, 1);
        assert_eq!(kind_name(found[0].kind), "struct");
        let start = Instant::now();
        assert!(lookup.ask(Ask::Symbols("x".into()), &cancel).is_none());
        assert!(start.elapsed() < Duration::from_millis(550));
        server.join().unwrap();
        // No editor to answer.
        let (lookup, asks) = Lookup::new(Duration::from_secs(5));
        drop(asks);
        assert!(lookup.ask(Ask::Symbols("x".into()), &cancel).is_none());
    }
}
