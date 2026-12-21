//! One question, several models: their answers side by side, with what
//! each took and cost.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use vyron_ai::{Event, Message, Price, Provider, Role};
use vyron_panel::task::{Ended, Repaint, Task};

/// The most models compared at once.
pub const MOST: usize = 4;

/// A model chosen for the comparison: its provider and its name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pick {
    /// The provider, as the settings name it.
    pub provider: String,
    /// The model; empty, the first the provider offers.
    pub model: String,
}

/// What a model costs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cost {
    /// Nothing: a model of this machine, or a free one.
    Free,
    /// So many dollars; whether the tokens were guessed from the length.
    Paid(f64, bool),
    /// Its price is not known.
    Unknown,
}

/// The answer of one model.
pub struct Lane {
    /// The model asked.
    pub provider: Provider,
    /// What it costs per million tokens, when known.
    pub price: Option<Price>,
    /// Its answer, so far.
    pub text: String,
    /// What it thought, so far.
    pub thinking: String,
    /// How long before its first word.
    pub first: Option<Duration>,
    /// How long it took, once done.
    pub took: Option<Duration>,
    /// Tokens sent and received; whether guessed from the length.
    pub usage: Option<(u64, u64, bool)>,
    /// Why it failed.
    pub error: Option<String>,
    events: Option<mpsc::Receiver<Event>>,
    /// The task that asks the model, and what to say if it stops
    /// unexpectedly: its answer is then not whole.
    task: Option<(Task<()>, String)>,
    started: Instant,
}

impl Lane {
    /// A lane that reads `events`, started now.
    pub fn new(provider: Provider, price: Option<Price>, events: mpsc::Receiver<Event>) -> Lane {
        Lane {
            provider,
            price,
            text: String::new(),
            thinking: String::new(),
            first: None,
            took: None,
            usage: None,
            error: None,
            events: Some(events),
            task: None,
            started: Instant::now(),
        }
    }

    /// Watches the task that sends its events; `lost` is what it says if
    /// that task stops unexpectedly.
    pub fn watched(mut self, task: Task<()>, lost: String) -> Lane {
        self.task = Some((task, lost));
        self
    }

    /// Ends it at once, with why.
    pub fn fail(&mut self, why: String) {
        self.error = Some(why);
        self.events = None;
        self.took = Some(self.started.elapsed());
    }

    /// Whether it is still writing.
    pub fn writing(&self) -> bool {
        self.events.is_some()
    }

    /// Takes what came; `sent` is the length of the question, in
    /// characters, to guess the tokens when the provider does not count
    /// them.
    pub fn poll(&mut self, sent: usize) {
        let Some(events) = &self.events else {
            return;
        };
        let mut end = false;
        loop {
            match events.try_recv() {
                Ok(Event::Text(piece)) => {
                    self.first.get_or_insert_with(|| self.started.elapsed());
                    self.text.push_str(&piece);
                }
                Ok(Event::Thinking(piece)) => {
                    self.first.get_or_insert_with(|| self.started.elapsed());
                    self.thinking.push_str(&piece);
                }
                Ok(Event::Usage(i, o)) => self.usage = Some((i, o, false)),
                Ok(Event::Done) => {
                    end = true;
                    break;
                }
                // Nothing more will come: how its task ended says whether
                // the answer is whole.
                Err(mpsc::TryRecvError::Disconnected) => {
                    match self.task.as_mut().map(|(task, _)| task.poll()) {
                        // Not known yet: its end wakes the window again.
                        Some(None) => {}
                        Some(Some(Ended::Lost)) => {
                            self.error = self.task.take().map(|(_, lost)| lost);
                            end = true;
                        }
                        Some(Some(Ended::Done(()))) | None => end = true,
                    }
                    break;
                }
                Ok(Event::Error(e)) => {
                    self.error = Some(e);
                    end = true;
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        if end {
            self.events = None;
            self.took = Some(self.started.elapsed());
            if self.usage.is_none() && !self.text.is_empty() {
                let received = self.text.chars().count() + self.thinking.chars().count();
                self.usage = Some((sent.div_ceil(4) as u64, received.div_ceil(4) as u64, true));
            }
        }
    }

    /// What its answer cost.
    pub fn cost(&self) -> Cost {
        let entry = self.provider.entry;
        let free_name =
            !entry.free_suffix.is_empty() && self.provider.model.ends_with(entry.free_suffix);
        if entry.local || free_name {
            return Cost::Free;
        }
        match (self.price, self.usage) {
            (Some(p), _) if p.input == 0.0 && p.output == 0.0 => Cost::Free,
            (Some(p), Some((i, o, guessed))) => Cost::Paid(p.cost(i, o), guessed),
            (Some(_), None) => Cost::Paid(0.0, true),
            (None, _) => Cost::Unknown,
        }
    }
}

/// The comparison under way, or done.
#[derive(Default)]
pub struct Comparison {
    /// The window is open.
    pub open: bool,
    /// The question asked.
    pub question: String,
    /// The models chosen.
    pub picks: Vec<Pick>,
    /// Their answers, in the order of the picks.
    pub lanes: Vec<Lane>,
    /// The length of what was sent, in characters.
    pub sent: usize,
    /// Set to stop every answer.
    cancel: Option<Arc<AtomicBool>>,
}

impl Comparison {
    /// Sends `question` to each provider, each in a task of its own,
    /// with `system` first; one that cannot be asked (`Err`: why) fails at
    /// once. A provider without a model asks the first it offers. The
    /// window is woken through `repaint` when something came; `lost` is
    /// what an answer says when its task stops unexpectedly.
    pub fn start(
        &mut self,
        system: &str,
        providers: Vec<(Provider, Option<Price>, Result<(), String>)>,
        repaint: &Repaint,
        lost: &str,
    ) {
        self.stop();
        let cancel = Arc::new(AtomicBool::new(false));
        let messages = vec![
            Message::new(Role::System, system),
            Message::new(Role::User, self.question.trim()),
        ];
        self.sent = messages.iter().map(|m| m.content.chars().count()).sum();
        self.lanes = providers
            .into_iter()
            .map(|(provider, price, ready)| {
                let (tx, rx) = mpsc::channel();
                let mut lane = Lane::new(provider.clone(), price, rx);
                if let Err(why) = ready {
                    lane.fail(why);
                    return lane;
                }
                let cancel = cancel.clone();
                let messages = messages.clone();
                let woken = repaint.clone();
                let task = Task::spawn("vyron-compare", repaint, move |_| {
                    let wake = || {
                        if let Some(ctx) = woken.get() {
                            ctx.request_repaint();
                        }
                    };
                    let mut provider = provider;
                    if provider.model.is_empty() {
                        let first = vyron_ai::models(&provider)
                            .ok()
                            .and_then(|list| list.into_iter().next())
                            .or_else(|| vyron_ai::usual_models(provider.entry).into_iter().next());
                        if let Some(m) = first {
                            provider.model = m.id;
                        }
                    }
                    vyron_ai::stream(&provider, &messages, &cancel, |e| {
                        let _ = tx.send(e);
                        wake();
                    });
                });
                lane.watched(task, lost.to_owned())
            })
            .collect();
        self.cancel = Some(cancel);
    }

    /// Takes what came for every model.
    pub fn poll(&mut self) {
        let sent = self.sent;
        for lane in &mut self.lanes {
            lane.poll(sent);
        }
    }

    /// Whether a model is still writing.
    pub fn writing(&self) -> bool {
        self.lanes.iter().any(Lane::writing)
    }

    /// Stops every answer.
    pub fn stop(&mut self) {
        if let Some(c) = self.cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
    }

    /// The fastest of the answers done without error, and the cheapest,
    /// once there are two of them: their places.
    pub fn best(&self) -> (Option<usize>, Option<usize>) {
        let done: Vec<(usize, &Lane)> = self
            .lanes
            .iter()
            .enumerate()
            .filter(|(_, l)| l.took.is_some() && l.error.is_none() && !l.text.is_empty())
            .collect();
        if done.len() < 2 {
            return (None, None);
        }
        let fastest = done.iter().min_by_key(|(_, l)| l.took).map(|(i, _)| *i);
        let price = |l: &Lane| match l.cost() {
            Cost::Free => Some(0.0),
            Cost::Paid(c, _) => Some(c),
            Cost::Unknown => None,
        };
        let priced: Vec<(usize, f64)> = done
            .iter()
            .filter_map(|(i, l)| price(l).map(|c| (*i, c)))
            .collect();
        let cheapest = if priced.len() >= 2 {
            let low = priced.iter().map(|(_, c)| *c).fold(f64::INFINITY, f64::min);
            // A tie at the lowest is no winner.
            let at_low: Vec<usize> = priced
                .iter()
                .filter(|(_, c)| (*c - low).abs() < 1e-12)
                .map(|(i, _)| *i)
                .collect();
            (at_low.len() == 1).then(|| at_low[0])
        } else {
            None
        };
        (fastest, cheapest)
    }
}

impl Drop for Comparison {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The models to compare at first: the one in use, then those chosen for
/// the other providers, up to [`MOST`].
pub fn first_picks(ai: &vyron_settings::AiSettings) -> Vec<Pick> {
    let mut picks = vec![Pick {
        provider: ai.provider.clone(),
        model: ai.model().to_owned(),
    }];
    for (provider, model) in &ai.models {
        if picks.len() >= MOST {
            break;
        }
        if model.trim().is_empty() || picks.iter().any(|p| &p.provider == provider) {
            continue;
        }
        picks.push(Pick {
            provider: provider.clone(),
            model: model.clone(),
        });
    }
    if picks.len() == 1 {
        picks.push(Pick {
            provider: ai.provider.clone(),
            model: String::new(),
        });
    }
    picks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lane(provider: &str, model: &str, price: Option<Price>) -> (Lane, mpsc::Sender<Event>) {
        let mut p = Provider::new(vyron_ai::find(provider));
        p.model = model.into();
        let (tx, rx) = mpsc::channel();
        (Lane::new(p, price, rx), tx)
    }

    #[test]
    fn each_answer_keeps_its_time_its_tokens_and_its_cost() {
        let price = Price {
            input: 1.0,
            output: 4.0,
        };
        let (mut a, tx) = lane("openai", "gpt-test", Some(price));
        std::thread::sleep(Duration::from_millis(20));
        tx.send(Event::Text("Hello".into())).unwrap();
        a.poll(400);
        assert!(a.writing());
        let first = a.first.unwrap();
        assert!(first >= Duration::from_millis(20), "{first:?}");
        tx.send(Event::Text(" world".into())).unwrap();
        tx.send(Event::Usage(1000, 500)).unwrap();
        tx.send(Event::Done).unwrap();
        a.poll(400);
        assert!(!a.writing());
        assert_eq!(a.text, "Hello world");
        assert_eq!(a.first, Some(first));
        assert!(a.took.unwrap() >= first);
        assert_eq!(a.cost(), Cost::Paid((1000.0 + 2000.0) / 1e6, false));

        // No count from the provider: guessed from the length.
        let (mut b, tx) = lane("openai", "gpt-test", Some(price));
        tx.send(Event::Text("x".repeat(40))).unwrap();
        drop(tx);
        b.poll(400);
        assert_eq!(b.usage, Some((100, 10, true)));
        assert!(matches!(b.cost(), Cost::Paid(_, true)));

        // A model of this machine costs nothing; an unknown price is said.
        let (c, _tx) = lane("ollama", "qwen", None);
        assert_eq!(c.cost(), Cost::Free);
        let (d, _tx) = lane("openai", "mystery", None);
        assert_eq!(d.cost(), Cost::Unknown);

        // A failure ends it, with why.
        let (mut e, tx) = lane("openai", "gpt-test", Some(price));
        tx.send(Event::Error("401: bad key".into())).unwrap();
        e.poll(10);
        assert_eq!(e.error.as_deref(), Some("401: bad key"));
        assert!(!e.writing());
    }

    #[test]
    fn an_answer_whose_task_stops_unexpectedly_is_not_taken_as_whole() {
        let (tx, rx) = mpsc::channel();
        let task = Task::spawn("vyron-test-lost-lane", &Repaint::default(), move |_| {
            tx.send(Event::Text("Bonjour".into())).unwrap();
            panic!("a bug while answering")
        });
        let mut p = Provider::new(vyron_ai::find("openai"));
        p.model = "gpt-test".into();
        let mut l = Lane::new(p, None, rx).watched(task, "lost".into());
        let start = Instant::now();
        while l.writing() {
            assert!(start.elapsed() < Duration::from_secs(10), "still writing");
            std::thread::sleep(Duration::from_millis(2));
            l.poll(10);
        }
        assert_eq!(l.text, "Bonjour");
        assert_eq!(l.error.as_deref(), Some("lost"));
        // A task that ends as it should leaves no error.
        let (tx, rx) = mpsc::channel();
        let task = Task::spawn("vyron-test-lane", &Repaint::default(), move |_| {
            tx.send(Event::Text("Bonjour".into())).unwrap();
        });
        let mut p = Provider::new(vyron_ai::find("openai"));
        p.model = "gpt-test".into();
        let mut l = Lane::new(p, None, rx).watched(task, "lost".into());
        while l.writing() {
            assert!(start.elapsed() < Duration::from_secs(10), "still writing");
            std::thread::sleep(Duration::from_millis(2));
            l.poll(10);
        }
        assert_eq!((l.text.as_str(), l.error.as_deref()), ("Bonjour", None));
    }

    #[test]
    fn the_fastest_and_the_cheapest_are_told_once_two_are_done() {
        let price = |i, o| {
            Some(Price {
                input: i,
                output: o,
            })
        };
        let mut c = Comparison::default();
        let mut senders = Vec::new();
        for (provider, model, p) in [
            ("openai", "big", price(5.0, 20.0)),
            ("openai", "small", price(0.1, 0.4)),
            ("ollama", "local", None),
        ] {
            let (l, tx) = lane(provider, model, p);
            c.lanes.push(l);
            senders.push(tx);
        }
        c.sent = 400;
        assert_eq!(c.best(), (None, None));
        // The small one ends first.
        senders[1].send(Event::Text("ok".into())).unwrap();
        senders[1].send(Event::Usage(100, 10)).unwrap();
        senders[1].send(Event::Done).unwrap();
        c.poll();
        assert_eq!(c.best(), (None, None));
        assert!(c.writing());
        std::thread::sleep(Duration::from_millis(15));
        senders[0]
            .send(Event::Text("a long answer".into()))
            .unwrap();
        senders[0].send(Event::Usage(100, 300)).unwrap();
        senders[0].send(Event::Done).unwrap();
        c.poll();
        assert_eq!(c.best(), (Some(1), Some(1)));
        // The local one, free, is the cheapest once done.
        std::thread::sleep(Duration::from_millis(15));
        senders[2].send(Event::Text("local".into())).unwrap();
        senders[2].send(Event::Done).unwrap();
        c.poll();
        assert!(!c.writing());
        assert_eq!(c.best(), (Some(1), Some(2)));
    }

    #[test]
    fn the_first_picks_are_the_model_in_use_and_those_of_the_other_providers() {
        let mut ai = vyron_settings::AiSettings {
            provider: "openai".into(),
            ..Default::default()
        };
        ai.models.insert("openai".into(), "gpt-a".into());
        ai.models.insert("groq".into(), "llama-b".into());
        ai.models.insert("mistral".into(), String::new());
        let picks = first_picks(&ai);
        assert_eq!(
            picks,
            [
                Pick {
                    provider: "openai".into(),
                    model: "gpt-a".into()
                },
                Pick {
                    provider: "groq".into(),
                    model: "llama-b".into()
                },
            ]
        );
        // Alone: a second row to fill.
        let ai = vyron_settings::AiSettings {
            provider: "ollama".into(),
            ..Default::default()
        };
        assert_eq!(first_picks(&ai).len(), 2);
    }
}
