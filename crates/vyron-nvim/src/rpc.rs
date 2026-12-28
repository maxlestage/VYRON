//! MessagePack-RPC with a Neovim process, over its standard input and output.
//!
//! A thread reads what Neovim sends: answers go to whoever asked, redraw
//! notifications are gathered up to each `flush` and handed over as one
//! batch, so that the interface never draws half a screen, and requests of
//! Neovim (the clipboard of the plugins) are answered by a [`Handler`].
//! Another thread writes: a Neovim that is busy, or far away, reads nothing
//! for a while, and the window never waits for it.

use rmpv::Value;
use std::collections::HashMap;
use std::io::{BufReader, BufWriter, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// An answer to a request: the result, or the error Neovim gave.
pub type Answer = Result<Value, Value>;

/// What the reading thread hands over.
#[derive(Debug)]
pub enum Incoming {
    /// The redraw events up to a `flush`, in order.
    Redraw(Vec<Value>),
    /// Another notification: its method and its arguments.
    Notification(String, Vec<Value>),
    /// Neovim closed its output: it has exited.
    Closed,
}

type Pending = Arc<Mutex<HashMap<u64, Sender<Answer>>>>;

/// Answers the requests of Neovim (`rpcrequest()`): the method, its
/// arguments. It runs on the reading thread, and Neovim waits for it.
pub type Handler = Box<dyn FnMut(&str, &[Value]) -> Answer + Send>;

/// The writing side of the connection; cheap to clone.
#[derive(Clone)]
pub struct Client {
    writer: Sender<Vec<u8>>,
    pending: Pending,
    next: Arc<AtomicU64>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").finish_non_exhaustive()
    }
}

impl Client {
    /// Connects to a reader and a writer (the pipes of `nvim --embed`).
    /// `wake` is called when something arrives, from the reading thread;
    /// `handler` answers the requests of Neovim.
    pub fn connect(
        reader: impl Read + Send + 'static,
        writer: impl Write + Send + 'static,
        wake: impl Fn() + Send + 'static,
        handler: Handler,
    ) -> (Client, Receiver<Incoming>) {
        let pending: Pending = Arc::default();
        let (tx, rx) = channel();
        let (to_write, messages) = channel();
        let unanswered = pending.clone();
        std::thread::Builder::new()
            .name("vyron-nvim-writer".into())
            .spawn(move || write_loop(writer, messages, unanswered))
            .expect("a thread can be started");
        let client = Client {
            writer: to_write,
            pending: pending.clone(),
            next: Arc::new(AtomicU64::new(1)),
        };
        let answerer = client.clone();
        std::thread::Builder::new()
            .name("vyron-nvim-reader".into())
            .spawn(move || read_loop(reader, pending, tx, wake, answerer, handler))
            // As `std::thread::spawn`: a computer that cannot start one
            // more thread cannot run VYRON either.
            .expect("a thread can be started");
        (client, rx)
    }

    fn send(&self, message: &Value) -> std::io::Result<()> {
        let mut bytes = Vec::new();
        rmpv::encode::write_value(&mut bytes, message).map_err(std::io::Error::other)?;
        let gone = |_| std::io::Error::from(std::io::ErrorKind::BrokenPipe);
        self.writer.send(bytes).map_err(gone)
    }

    /// Calls a method; the answer comes on the returned channel.
    pub fn request(&self, method: &str, args: Vec<Value>) -> Receiver<Answer> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = channel();
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, tx);
        let message = Value::Array(vec![0.into(), id.into(), method.into(), Value::Array(args)]);
        if let Err(e) = self.send(&message)
            && let Some(tx) = self
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id)
        {
            let _ = tx.send(Err(Value::from(e.to_string())));
        }
        rx
    }

    /// Calls a method without waiting for its answer.
    pub fn notify(&self, method: &str, args: Vec<Value>) {
        let message = Value::Array(vec![2.into(), method.into(), Value::Array(args)]);
        if let Err(e) = self.send(&message) {
            tracing::trace!("neovim: {method}: {e}");
        }
    }

    fn answer(&self, id: Value, answer: Answer) {
        let (error, result) = match answer {
            Ok(result) => (Value::Nil, result),
            Err(error) => (error, Value::Nil),
        };
        let message = Value::Array(vec![1.into(), id, error, result]);
        let _ = self.send(&message);
    }
}

fn write_loop(writer: impl Write, messages: Receiver<Vec<u8>>, pending: Pending) {
    let mut writer = BufWriter::new(writer);
    let mut write = || -> std::io::Result<()> {
        while let Ok(message) = messages.recv() {
            writer.write_all(&message)?;
            for message in messages.try_iter() {
                writer.write_all(&message)?;
            }
            writer.flush()?;
        }
        Ok(())
    };
    let Err(e) = write() else { return };
    tracing::trace!("neovim: nothing more can be written: {e}");
    // In this order: what is asked from now on is refused at once, and what
    // was asked before is known here.
    drop(messages);
    for (_, waiting) in pending.lock().unwrap_or_else(|e| e.into_inner()).drain() {
        let _ = waiting.send(Err(Value::from(e.to_string())));
    }
}

fn read_loop(
    reader: impl Read,
    pending: Pending,
    tx: Sender<Incoming>,
    wake: impl Fn(),
    client: Client,
    mut handler: Handler,
) {
    let mut reader = BufReader::new(reader);
    let mut redraw: Vec<Value> = Vec::new();
    loop {
        let message = match rmpv::decode::read_value(&mut reader) {
            Ok(m) => m,
            Err(e) => {
                tracing::trace!("neovim: the connection ended: {e}");
                break;
            }
        };
        let Value::Array(parts) = message else {
            continue;
        };
        let mut parts = parts.into_iter();
        match parts.next().and_then(|k| k.as_u64()) {
            Some(0) => {
                let id = parts.next().unwrap_or(Value::Nil);
                let method = parts
                    .next()
                    .and_then(|m| m.as_str().map(String::from))
                    .unwrap_or_default();
                let args = match parts.next() {
                    Some(Value::Array(a)) => a,
                    _ => Vec::new(),
                };
                client.answer(id, handler(&method, &args));
            }
            Some(1) => {
                let id = parts.next().and_then(|i| i.as_u64()).unwrap_or_default();
                let error = parts.next().unwrap_or(Value::Nil);
                let result = parts.next().unwrap_or(Value::Nil);
                let answer = if error.is_nil() {
                    Ok(result)
                } else {
                    Err(error)
                };
                let waiting = pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                if let Some(waiting) = waiting {
                    let _ = waiting.send(answer);
                }
                wake();
            }
            Some(2) => {
                let method = parts
                    .next()
                    .and_then(|m| m.as_str().map(String::from))
                    .unwrap_or_default();
                let args = match parts.next() {
                    Some(Value::Array(a)) => a,
                    _ => Vec::new(),
                };
                if method == "redraw" {
                    let mut flushed = false;
                    for event in args {
                        let is_flush = event
                            .as_array()
                            .and_then(|e| e.first())
                            .and_then(|n| n.as_str())
                            == Some("flush");
                        redraw.push(event);
                        flushed |= is_flush;
                        if is_flush
                            && tx
                                .send(Incoming::Redraw(std::mem::take(&mut redraw)))
                                .is_err()
                        {
                            return;
                        }
                    }
                    if flushed {
                        wake();
                    }
                } else {
                    if tx.send(Incoming::Notification(method, args)).is_err() {
                        return;
                    }
                    wake();
                }
            }
            _ => {}
        }
    }
    for (_, waiting) in pending.lock().unwrap_or_else(|e| e.into_inner()).drain() {
        let _ = waiting.send(Err(Value::from("Neovim has exited")));
    }
    let _ = tx.send(Incoming::Closed);
    wake();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn bytes(values: &[Value]) -> Vec<u8> {
        let mut out = Vec::new();
        for v in values {
            rmpv::encode::write_value(&mut out, v).unwrap();
        }
        out
    }

    #[test]
    fn answers_and_redraws_reach_their_place() {
        let input = bytes(&[
            Value::Array(vec![1.into(), 1.into(), Value::Nil, 42.into()]),
            Value::Array(vec![
                2.into(),
                "redraw".into(),
                Value::Array(vec![
                    Value::Array(vec!["grid_clear".into(), Value::Array(vec![1.into()])]),
                    Value::Array(vec!["flush".into(), Value::Array(vec![])]),
                    Value::Array(vec!["busy_start".into(), Value::Array(vec![])]),
                ]),
            ]),
            Value::Array(vec![
                2.into(),
                "vyron_var".into(),
                Value::Array(vec!["x".into()]),
            ]),
            Value::Array(vec![
                0.into(),
                7.into(),
                "double".into(),
                Value::Array(vec![21.into()]),
            ]),
        ]);
        let written = Arc::new(Mutex::new(Vec::new()));
        struct Sink(Arc<Mutex<Vec<u8>>>);
        impl Write for Sink {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        // The answer to request 1 is in the input: ask before the thread reads it.
        let (gate_tx, gate_rx) = channel::<()>();
        struct Gated(Cursor<Vec<u8>>, Option<Receiver<()>>);
        impl Read for Gated {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                if let Some(g) = self.1.take() {
                    let _ = g.recv();
                }
                self.0.read(b)
            }
        }
        let (client, rx) = Client::connect(
            Gated(Cursor::new(input), Some(gate_rx)),
            Sink(written.clone()),
            || {},
            Box::new(|method, args| match method {
                "double" => Ok(Value::from(args[0].as_i64().unwrap_or(0) * 2)),
                _ => Err(Value::from("no such method")),
            }),
        );
        let answer = client.request("nvim_eval", vec!["1".into()]);
        gate_tx.send(()).unwrap();
        assert_eq!(answer.recv().unwrap(), Ok(Value::from(42)));
        match rx.recv().unwrap() {
            Incoming::Redraw(events) => assert_eq!(events.len(), 2, "up to the flush"),
            other => panic!("{other:?}"),
        }
        match rx.recv().unwrap() {
            Incoming::Notification(m, _) => assert_eq!(m, "vyron_var"),
            other => panic!("{other:?}"),
        }
        assert!(matches!(rx.recv().unwrap(), Incoming::Closed));
        // Another thread writes them, a little later.
        let from = std::time::Instant::now();
        let sent = loop {
            let sent = written.lock().unwrap().clone();
            let mut all = Cursor::new(&sent);
            let count = std::iter::from_fn(|| rmpv::decode::read_value(&mut all).ok()).count();
            if count == 2 {
                break sent;
            }
            assert!(from.elapsed().as_secs() < 20, "{count} messages");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let mut sent = Cursor::new(sent);
        let v = rmpv::decode::read_value(&mut sent).unwrap();
        assert_eq!(v[2].as_str(), Some("nvim_eval"));
        let v = rmpv::decode::read_value(&mut sent).unwrap();
        assert_eq!(
            v,
            Value::Array(vec![1.into(), 7.into(), Value::Nil, 42.into()]),
            "Neovim's request is answered"
        );
    }

    /// A Neovim that computes, or far away on a slow network, reads nothing:
    /// what the window sends waits, never the window.
    #[test]
    fn nobody_waits_for_a_neovim_that_reads_nothing() {
        struct Stuck(Receiver<()>);
        impl Write for Stuck {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                let _ = self.0.recv();
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        struct Silent(Receiver<()>);
        impl Read for Silent {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                let _ = self.0.recv();
                Ok(0)
            }
        }
        let (frees, stuck) = channel();
        let (_speaks, silent) = channel();
        let (client, _rx) = Client::connect(
            Silent(silent),
            Stuck(stuck),
            || {},
            Box::new(|_, _| Ok(Value::Nil)),
        );
        let (done, sent) = channel();
        let asking = client.clone();
        std::thread::spawn(move || {
            for _ in 0..50 {
                asking.notify("nvim_paste", vec!["text".repeat(10_000).into()]);
            }
            let _ = done.send(asking.request("nvim_eval", vec!["1".into()]));
        });
        let patience = std::time::Duration::from_secs(20);
        let answer = sent.recv_timeout(patience).expect("the window waited");
        // Nobody will answer: it is said, then and afterwards.
        frees.send(()).unwrap();
        assert!(answer.recv_timeout(patience).unwrap().is_err());
        let after = client.request("nvim_eval", vec!["1".into()]);
        assert!(after.recv_timeout(patience).unwrap().is_err());
    }
}
