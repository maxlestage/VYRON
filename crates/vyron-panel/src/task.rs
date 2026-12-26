//! Work done in the background for a window: started with a name, it sends
//! what it finds as it goes, can be told to stop, and wakes the window when
//! there is something new. A task whose work panicked ends, lost, instead
//! of seeming to run for ever with the window waiting on it.

use crate::host::Host;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::real;

/// What wakes the window: its context, once it is known.
pub type Repaint = Arc<OnceLock<egui::Context>>;

/// How a task ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended<T> {
    /// It gave this.
    Done(T),
    /// Its work stopped before giving anything (it panicked).
    Lost,
}

/// The side of the work: what it sends, and whether it was told to stop.
pub struct Worker<P> {
    sender: Mutex<Sender<P>>,
    stop: Arc<AtomicBool>,
    repaint: Repaint,
}

impl<P> Worker<P> {
    /// Sends something found, and wakes the window.
    pub fn send(&self, item: P) {
        if let Ok(sender) = self.sender.lock() {
            let _ = sender.send(item);
        }
        self.wake();
    }

    /// Whether the window asked the work to stop (or forgot it).
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// The flag set when the work should stop, for code that polls one.
    pub fn stop_flag(&self) -> &AtomicBool {
        &self.stop
    }

    fn wake(&self) {
        if let Some(ctx) = self.repaint.get() {
            ctx.request_repaint();
        }
    }
}

/// A task running in the background, or ended: what it gives (`T`) and
/// what it sends as it goes (`P`).
pub struct Task<T, P = ()> {
    items: Receiver<P>,
    result: Receiver<T>,
    stop: Arc<AtomicBool>,
    ended: bool,
}

impl<T: Send + 'static, P: Send + 'static> Task<T, P> {
    /// Starts `work` on a thread named `name`; the window is woken when it
    /// sends something and when it ends.
    pub fn spawn(
        name: &str,
        repaint: &Repaint,
        work: impl FnOnce(&Worker<P>) -> T + Send + 'static,
    ) -> Task<T, P> {
        let (item_tx, items) = mpsc::channel();
        let (result_tx, result) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            sender: Mutex::new(item_tx),
            stop: stop.clone(),
            repaint: repaint.clone(),
        };
        // A thread that cannot start drops `work` and the sender of the
        // result with it: the task then ends, lost.
        let _ = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                // Woken at the end, given or lost.
                struct Wake(Repaint);
                impl Drop for Wake {
                    fn drop(&mut self) {
                        if let Some(ctx) = self.0.get() {
                            ctx.request_repaint();
                        }
                    }
                }
                let _wake = Wake(worker.repaint.clone());
                let value = work(&worker);
                let _ = result_tx.send(value);
            });
        Task {
            items,
            result,
            stop,
            ended: false,
        }
    }
}

impl<T, P> Task<T, P> {
    /// What the work sent since the last time.
    pub fn items(&mut self) -> Vec<P> {
        self.items.try_iter().collect()
    }

    /// How it ended, once: `None` while it runs (or once taken).
    pub fn poll(&mut self) -> Option<Ended<T>> {
        if self.ended {
            return None;
        }
        match self.result.try_recv() {
            Ok(value) => {
                self.ended = true;
                Some(Ended::Done(value))
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.ended = true;
                Some(Ended::Lost)
            }
        }
    }

    /// Asks the work to stop; it ends when it next looks.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Whether it was asked to stop.
    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

impl<T, P> std::fmt::Debug for Task<T, P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Task")
            .field("ended", &self.ended)
            .field("stopping", &self.stopping())
            .finish()
    }
}

impl<T, P> Drop for Task<T, P> {
    /// A task the window forgets is told to stop.
    fn drop(&mut self) {
        self.stop();
    }
}

/// The works that write files under way, in all the windows of the program,
/// each with its folder when it says it: one goes on when what asked for it is
/// closed.
static WRITES: Mutex<Vec<Option<PathBuf>>> = Mutex::new(Vec::new());

fn writes<T>(does: impl FnOnce(&mut Vec<Option<PathBuf>>) -> T) -> T {
    does(&mut WRITES.lock().unwrap_or_else(PoisonError::into_inner))
}

/// A work that writes files of the person, counted from before its thread
/// until it ends, however it ends: the program waits for it before it closes.
pub struct Writes(Option<PathBuf>);

impl Writes {
    /// One more.
    pub fn begin() -> Writes {
        Writes::add(None)
    }

    /// One more, in the files of this folder: it is not to be taken away
    /// before the end.
    pub fn begin_in(folder: &Path) -> Writes {
        Writes::add(Some(real(folder)))
    }

    fn add(folder: Option<PathBuf>) -> Writes {
        writes(|all| all.push(folder.clone()));
        Writes(folder)
    }
}

impl Drop for Writes {
    fn drop(&mut self) {
        writes(|all| {
            if let Some(i) = all.iter().position(|folder| *folder == self.0) {
                all.swap_remove(i);
            }
        });
    }
}

/// The folders where files are being written, as the disk names them.
pub fn folders_written() -> Vec<PathBuf> {
    writes(|all| all.iter().flatten().cloned().collect())
}

/// Waits for the files being written: before the program closes.
pub fn wait_for_writes(within: Duration) {
    let start = Instant::now();
    while writes(|all| !all.is_empty()) && start.elapsed() < within {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Takes what the task in `job` gave once it ended, and empties `job`. A
/// task that was lost gives nothing: `host` says that `what` (the name of
/// the tool, in the texts) stopped unexpectedly, and `job` is free to
/// start again.
pub fn take<T, P>(
    job: &mut Option<Task<T, P>>,
    host: &mut dyn Host,
    what: fn(&'static Strings) -> &'static str,
) -> Option<T> {
    let ended = job.as_mut()?.poll()?;
    *job = None;
    match ended {
        Ended::Done(value) => Some(value),
        Ended::Lost => {
            let t = host.strings();
            host.say(Level::Error, fill(t.task_lost, &[&what(t)]));
            None
        }
    }
}

/// What a task gave, or the error of one that was lost.
pub fn done_or<T>(ended: Ended<Result<T, String>>, lost: &str) -> Result<T, String> {
    match ended {
        Ended::Done(r) => r,
        Ended::Lost => Err(lost.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait<T, P>(task: &mut Task<T, P>) -> Ended<T> {
        let start = Instant::now();
        loop {
            if let Some(ended) = task.poll() {
                return ended;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "it never ended");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn a_task_gives_its_result_once() {
        let mut task: Task<u32> = Task::spawn("vyron-test-task", &Repaint::default(), |_| 6 * 7);
        assert_eq!(wait(&mut task), Ended::Done(42));
        assert_eq!(task.poll(), None, "taken");
    }

    #[test]
    fn what_is_sent_comes_in_order_before_the_end() {
        let mut task: Task<&str, u32> = Task::spawn("vyron-test-items", &Repaint::default(), |w| {
            for i in 0..100 {
                w.send(i);
            }
            "done"
        });
        assert_eq!(wait(&mut task), Ended::Done("done"));
        assert_eq!(task.items(), (0..100).collect::<Vec<_>>());
        assert!(task.items().is_empty());
    }

    #[test]
    fn a_task_stops_when_asked_or_forgotten() {
        let (seen_tx, seen) = mpsc::channel();
        let work = move |w: &Worker<()>| {
            while !w.stopped() {
                std::thread::sleep(Duration::from_millis(1));
            }
            let _ = seen_tx.send(());
        };
        let mut task: Task<()> = Task::spawn("vyron-test-stop", &Repaint::default(), work.clone());
        assert_eq!(task.poll(), None, "still running");
        task.stop();
        assert!(task.stopping());
        assert_eq!(wait(&mut task), Ended::Done(()));
        seen.recv_timeout(Duration::from_secs(10)).unwrap();
        // Forgotten: told to stop all the same.
        drop(Task::<()>::spawn(
            "vyron-test-forgotten",
            &Repaint::default(),
            work,
        ));
        seen.recv_timeout(Duration::from_secs(10)).unwrap();
    }

    #[test]
    fn a_task_whose_work_panics_ends_lost() {
        let mut task: Task<Result<u32, String>> =
            Task::spawn("vyron-test-panic", &Repaint::default(), |_| {
                panic!("a bug in the work");
            });
        let ended = wait(&mut task);
        assert_eq!(ended, Ended::Lost);
        assert_eq!(done_or(ended, "lost"), Err("lost".to_owned()));
        assert_eq!(done_or(Ended::Done(Ok(3)), "lost"), Ok(3));
    }

    #[test]
    fn take_gives_the_result_or_says_the_task_was_lost() {
        let mut host = crate::fake::Fake::default();
        let mut job = Some(Task::<u32>::spawn(
            "vyron-test-take",
            &Repaint::default(),
            |_| 7,
        ));
        let start = Instant::now();
        let value = loop {
            if let Some(v) = take(&mut job, &mut host, |t| t.hs_title) {
                break v;
            }
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(2));
        };
        assert_eq!(value, 7);
        assert!(job.is_none() && host.said.is_empty());
        let mut job = Some(Task::<u32>::spawn(
            "vyron-test-take-lost",
            &Repaint::default(),
            |_| panic!("a bug"),
        ));
        while job.is_some() {
            assert!(start.elapsed() < Duration::from_secs(10));
            assert_eq!(take(&mut job, &mut host, |t| t.hs_title), None);
            std::thread::sleep(Duration::from_millis(2));
        }
        let t = host.strings();
        assert_eq!(
            host.said,
            [(Level::Error, fill(t.task_lost, &[&"Hotspots"]))]
        );
    }
}
