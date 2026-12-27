//! The journal written in the background: nobody waits for the disk.

use crate::{Book, Entry, Scribe, Trouble};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

/// What is kept in memory while the file cannot be written.
const MOST_WAITING: usize = 10_000;

/// What the thread is asked.
#[derive(Debug)]
pub(crate) enum Order {
    /// To write this line.
    Write(Box<Entry>),
    /// Everything before it is written: say so.
    Settle(Sender<()>),
}

/// What the window has to be told, once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Told {
    /// The file was damaged: it is kept here, and another one is made.
    Aside(PathBuf),
    /// Nothing can be written for now.
    Trouble(Trouble),
}

/// Writes the lines it is given, in their order, on its own thread. Dropped,
/// it writes what is left.
pub struct Writer {
    orders: Sender<Order>,
    told: Receiver<Told>,
}

impl Writer {
    /// Ready to write in this folder: nothing is made before the first line.
    pub fn start(folder: PathBuf) -> std::io::Result<Writer> {
        let (orders, todo) = mpsc::channel();
        let (tell, told) = mpsc::channel();
        std::thread::Builder::new()
            .name("vyron-journal".into())
            .spawn(move || work(&folder, &todo, &tell))?;
        Ok(Writer { orders, told })
    }

    /// Writes this, soon.
    pub fn write(&self, entry: Entry) {
        let _ = self.orders.send(Order::Write(Box::new(entry)));
    }

    /// What writes the lines of a task, from any thread.
    pub fn scribe(&self) -> Scribe {
        Scribe::new(self.orders.clone())
    }

    /// What the window has to be told since the last time.
    pub fn told(&self) -> Option<Told> {
        self.told.try_recv().ok()
    }

    /// Waits until what was given is written, or this long.
    pub fn settle(&self, most: Duration) -> bool {
        let (done, wait) = mpsc::channel();
        self.orders.send(Order::Settle(done)).is_ok()
            && wait.recv_timeout(most) != Err(RecvTimeoutError::Timeout)
    }
}

fn work(folder: &std::path::Path, todo: &Receiver<Order>, tell: &Sender<Told>) {
    let mut book = None;
    let mut waiting: Vec<Entry> = Vec::new();
    let mut in_trouble = false;
    while let Ok(first) = todo.recv() {
        let mut settled = Vec::new();
        // What came meanwhile goes with it: one wait for the disk.
        for order in std::iter::once(first).chain(todo.try_iter()) {
            match order {
                Order::Write(entry) if waiting.len() < MOST_WAITING => waiting.push(*entry),
                Order::Write(_) => {}
                Order::Settle(done) => settled.push(done),
            }
        }
        match write(folder, &mut book, &waiting, tell) {
            Ok(()) => {
                waiting.clear();
                in_trouble = false;
            }
            Err(trouble) => {
                // Opened again the next time: the file may be another one.
                book = None;
                if !in_trouble {
                    let _ = tell.send(Told::Trouble(trouble));
                }
                in_trouble = true;
            }
        }
        for done in settled {
            let _ = done.send(());
        }
    }
}

fn write(
    folder: &std::path::Path,
    book: &mut Option<Book>,
    entries: &[Entry],
    tell: &Sender<Told>,
) -> Result<(), Trouble> {
    if entries.is_empty() {
        return Ok(());
    }
    for again in [true, false] {
        let open = match book {
            Some(open) => open,
            None => {
                let opened = Book::open(folder)?;
                if let Some(aside) = opened.aside() {
                    let _ = tell.send(Told::Aside(aside.to_path_buf()));
                }
                book.insert(opened)
            }
        };
        match open.write(entries) {
            // Damaged while it was open: opening it sets it aside.
            Err(Trouble::Damaged(_)) if again => *book = None,
            other => return other,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Search, What, Who};

    fn place(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("vyron-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn what_is_given_is_written_in_its_order() {
        let folder = place("writer");
        let writer = Writer::start(folder.clone()).unwrap();
        assert!(!folder.exists(), "nothing before the first line");
        for i in 0..200 {
            writer.write(Entry::new(Who::Agent, What::Did).on(i.to_string()));
        }
        assert!(writer.settle(Duration::from_secs(20)));
        assert_eq!(writer.told(), None);
        let book = Book::open(&folder).unwrap();
        let search = Search {
            most: 1000,
            ..Search::default()
        };
        let lines = book.read(&search).unwrap();
        let on: Vec<_> = lines.iter().rev().map(|l| l.entry.on.clone()).collect();
        assert_eq!(on, (0..200).map(|i| i.to_string()).collect::<Vec<_>>());
        assert!(book.check().unwrap().faults.is_empty());
        drop((book, writer));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_scribe_signs_each_line_with_its_task() {
        let folder = place("scribe");
        let writer = Writer::start(folder.clone()).unwrap();
        let scribe = writer.scribe().of("t1", Who::External("Essai".into()));
        let scribe = scribe.at("/shop", "id");
        scribe.agent(What::Did, "cargo test", "run");
        scribe.clone().answered(true, "cargo test", "once");
        Scribe::nowhere().agent(What::Did, "nothing", "");
        assert!(writer.settle(Duration::from_secs(20)));
        let book = Book::open(&folder).unwrap();
        let search = Search {
            most: 9,
            ..Search::default()
        };
        let lines = book.read(&search).unwrap();
        assert_eq!(lines.len(), 2);
        assert!(
            lines
                .iter()
                .all(|l| l.entry.task == "t1" && l.entry.project == "/shop")
        );
        assert_eq!(lines[1].entry.who, Who::External("Essai".into()));
        assert_eq!(
            (&lines[0].entry.who, lines[0].entry.ok),
            (&Who::Person, Some(true))
        );
        drop((book, writer, scribe));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_journal_that_cannot_be_written_is_told_once_and_nothing_is_lost() {
        let folder = place("writer-stuck");
        // A file where the folder should be.
        std::fs::write(&folder, "x").unwrap();
        let writer = Writer::start(folder.clone()).unwrap();
        for on in ["a", "b"] {
            writer.write(Entry::new(Who::Agent, What::Did).on(on));
            assert!(writer.settle(Duration::from_secs(20)));
        }
        assert!(matches!(writer.told(), Some(Told::Trouble(_))));
        assert_eq!(writer.told(), None, "once");
        std::fs::remove_file(&folder).unwrap();
        writer.write(Entry::new(Who::Agent, What::Did).on("c"));
        assert!(writer.settle(Duration::from_secs(20)));
        let book = Book::open(&folder).unwrap();
        assert_eq!(book.check().unwrap().lines, 3);
        drop((book, writer));
        let _ = std::fs::remove_dir_all(folder);
    }
}
