//! What waits between the thread that reads the agent and the one that
//! works with it: bounded, so that an agent that writes without end waits
//! instead of filling the memory.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The most messages that wait.
pub const MAX_WAITING: usize = 256;
/// The most memory that waits, in bytes, about; one message alone may take
/// more.
pub const MAX_WEIGHT: usize = 64 << 20;

/// A message taken from the queue.
pub struct Next<T> {
    pub item: T,
    /// When it came.
    pub came: Instant,
    /// How long it then waited for room, those behind it waiting too.
    pub held: Duration,
}

struct Inner<T> {
    /// Each message, and its weight.
    items: VecDeque<(Next<T>, usize)>,
    weight: usize,
    /// Something came, and waits for room.
    held: bool,
    abandoned: bool,
}

/// The messages that came and were not looked at yet.
pub struct Queue<T> {
    inner: Mutex<Inner<T>>,
    came: Condvar,
    room: Condvar,
}

impl<T> Queue<T> {
    pub fn new() -> Queue<T> {
        Queue {
            inner: Mutex::new(Inner {
                items: VecDeque::new(),
                weight: 0,
                held: false,
                abandoned: false,
            }),
            came: Condvar::new(),
            room: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner<T>> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds a message, once there is room. Nothing is kept any more once
    /// the queue is abandoned.
    pub fn push(&self, item: T, weight: usize) {
        let came = Instant::now();
        let full = |q: &mut Inner<T>| {
            let many = q.items.len() >= MAX_WAITING || q.weight + weight > MAX_WEIGHT;
            many && !q.items.is_empty() && !q.abandoned
        };
        let mut inner = self.lock();
        inner.held = full(&mut inner);
        let mut inner = self
            .room
            .wait_while(inner, full)
            .unwrap_or_else(PoisonError::into_inner);
        inner.held = false;
        if !inner.abandoned {
            let held = came.elapsed();
            inner.items.push_back((Next { item, came, held }, weight));
            inner.weight += weight;
            self.came.notify_one();
        }
    }

    /// The next message, waiting for it `within` at most. One that already
    /// came is there, even if it waited for room.
    pub fn pop(&self, within: Duration) -> Option<Next<T>> {
        let (mut inner, _) = self
            .came
            .wait_timeout_while(self.lock(), within, |q| q.items.is_empty())
            .unwrap_or_else(PoisonError::into_inner);
        // Nothing before it any more: it comes in at once.
        inner = self
            .came
            .wait_while(inner, |q| q.items.is_empty() && q.held)
            .unwrap_or_else(PoisonError::into_inner);
        let (next, weight) = inner.items.pop_front()?;
        inner.weight -= weight;
        self.room.notify_one();
        Some(next)
    }

    /// Lets go of what waits, and of what still comes.
    pub fn abandon(&self) {
        let mut inner = self.lock();
        inner.abandoned = true;
        inner.items.clear();
        inner.weight = 0;
        self.room.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Waits until a count stays the same for a while, and gives it.
    fn settled(count: &AtomicUsize) -> usize {
        let mut before = usize::MAX;
        loop {
            let now = count.load(Ordering::SeqCst);
            if now == before {
                return now;
            }
            before = now;
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Pushes `count` messages of this weight from another thread; gives
    /// the queue, and how many went in so far.
    fn filled(count: usize, weight: usize) -> (Arc<Queue<usize>>, Arc<AtomicUsize>) {
        let queue = Arc::new(Queue::new());
        let pushed = Arc::new(AtomicUsize::new(0));
        let (q, p) = (queue.clone(), pushed.clone());
        std::thread::spawn(move || {
            for i in 0..count {
                q.push(i, weight);
                p.fetch_add(1, Ordering::SeqCst);
            }
        });
        (queue, pushed)
    }

    #[test]
    fn an_agent_that_writes_without_end_waits() {
        let (queue, pushed) = filled(1_000, 10);
        assert_eq!(settled(&pushed), MAX_WAITING);
        // Taken one by one, all come, in their order.
        for i in 0..1_000 {
            let next = queue.pop(Duration::from_secs(5)).unwrap();
            assert_eq!(next.item, i);
            // Only the one that waited for room says so.
            assert_eq!(next.held >= Duration::from_millis(50), i == MAX_WAITING);
        }
        assert!(queue.pop(Duration::ZERO).is_none());
    }

    #[test]
    fn what_waits_has_a_weight() {
        let (queue, pushed) = filled(12, MAX_WEIGHT / 4);
        assert_eq!(settled(&pushed), 4);
        // What is taken makes room for as much.
        for _ in 0..4 {
            queue.pop(Duration::from_secs(5)).unwrap();
        }
        assert_eq!(settled(&pushed), 8);
        // One heavier than all goes in, alone.
        assert_eq!(settled(&filled(2, MAX_WEIGHT * 2).1), 1);
    }

    #[test]
    fn what_waited_for_room_is_there_at_once() {
        for _ in 0..5 {
            let (queue, pushed) = filled(2, MAX_WEIGHT);
            assert_eq!(settled(&pushed), 1);
            // The second one waited: no time is needed to have it.
            for i in 0..2 {
                let next = queue.pop(Duration::ZERO).map(|next| next.item);
                assert_eq!(next, Some(i));
            }
            // Nothing waits any more.
            let (done, is_done) = std::sync::mpsc::channel();
            std::thread::spawn(move || done.send(queue.pop(Duration::ZERO).is_none()));
            assert_eq!(is_done.recv_timeout(Duration::from_secs(20)), Ok(true));
        }
    }

    #[test]
    fn an_abandoned_queue_holds_nobody_back() {
        let (queue, pushed) = filled(10, MAX_WEIGHT);
        assert_eq!(settled(&pushed), 1);
        // The thread that was waiting for room goes on to its end.
        queue.abandon();
        assert_eq!(settled(&pushed), 10);
        assert!(queue.pop(Duration::ZERO).is_none());
    }
}
