//! Work done in the background for a window: started with a name, it sends
//! what it finds as it goes, can be told to stop, and wakes the window when
//! there is something new. A task whose work panicked ends, lost, instead
//! of seeming to run for ever with the window waiting on it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};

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
        let spawned = std::thread::Builder::new()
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
            // No thread: nothing will ever come.
            ended: spawned.is_err(),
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

impl<T, P> Drop for Task<T, P> {
    /// A task the window forgets is told to stop.
    fn drop(&mut self) {
        self.stop();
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
}
