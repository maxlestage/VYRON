//! The log of the application, kept in memory for the Output panel.
//!
//! The application writes into it through `tracing`; the interface reads the
//! last lines. It holds a fixed number of lines: the oldest go first.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

/// How serious a line of the log is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Details, for developers.
    Debug,
    /// Something happened.
    Info,
    /// Something went wrong, VYRON went on.
    Warn,
    /// Something failed.
    Error,
}

/// One line of the log.
#[derive(Debug, Clone)]
pub struct LogLine {
    /// When it was written.
    pub time: SystemTime,
    /// How serious it is.
    pub level: Level,
    /// Where it comes from (the module).
    pub target: String,
    /// What it says.
    pub message: String,
}

/// The last lines of the log, shared between threads.
#[derive(Debug, Clone)]
pub struct LogBuffer {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Debug)]
struct Inner {
    lines: VecDeque<LogLine>,
    capacity: usize,
    /// How many lines were ever written: tells the interface something changed.
    written: u64,
}

impl LogBuffer {
    /// A log that keeps the last `capacity` lines.
    pub fn new(capacity: usize) -> Self {
        LogBuffer {
            inner: Arc::new(Mutex::new(Inner {
                lines: VecDeque::with_capacity(capacity.min(4096)),
                capacity: capacity.max(1),
                written: 0,
            })),
        }
    }

    /// Writes a line.
    pub fn push(&self, level: Level, target: impl Into<String>, message: impl Into<String>) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if inner.lines.len() == inner.capacity {
            inner.lines.pop_front();
        }
        inner.lines.push_back(LogLine {
            time: SystemTime::now(),
            level,
            target: target.into(),
            message: message.into(),
        });
        inner.written += 1;
    }

    /// A copy of the lines, oldest first.
    pub fn lines(&self) -> Vec<LogLine> {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.lines.iter().cloned().collect()
    }

    /// How many lines were ever written.
    pub fn written(&self) -> u64 {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .written
    }

    /// Forgets every line.
    pub fn clear(&self) {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .lines
            .clear();
    }
}

impl Default for LogBuffer {
    fn default() -> Self {
        LogBuffer::new(2000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_lines() {
        let log = LogBuffer::new(3);
        for i in 0..5 {
            log.push(Level::Info, "test", format!("line {i}"));
        }
        let lines: Vec<_> = log.lines().into_iter().map(|l| l.message).collect();
        assert_eq!(lines, ["line 2", "line 3", "line 4"]);
        assert_eq!(log.written(), 5);
        log.clear();
        assert!(log.lines().is_empty());
    }
}
