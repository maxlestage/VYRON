//! What a mission may spend: steps, tokens, time, files, commands.
//!
//! The model is told how many steps are left, and that is all it can do
//! about it: these limits are held here, whatever it writes. One that is
//! reached stops the work until the person gives as much again, or ends the
//! mission. The time they take to answer is not counted.

use crate::{Approval, Permit, Update};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// The most a mission may spend before the person is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// The replies of the model.
    pub steps: usize,
    /// The tokens sent and received; 0: no limit.
    pub tokens: u64,
    /// The time at work, the questions to the person left out; zero: no
    /// limit.
    pub time: Duration,
    /// The files changed, made or deleted by its tools; 0: no limit. What a
    /// command changes is not counted: nobody knows whose it is.
    pub files: usize,
    /// The commands and the tests run; 0: no limit.
    pub commands: usize,
}

impl Budget {
    /// These steps, and no other limit.
    pub fn steps(steps: usize) -> Budget {
        Budget {
            steps,
            tokens: 0,
            time: Duration::ZERO,
            files: 0,
            commands: 0,
        }
    }

    /// Whether nothing of `limit` is left. Without a limit there always is.
    fn is_over(&self, limit: Limit, spent: &Spent) -> bool {
        match limit {
            Limit::Steps => spent.steps >= self.steps,
            Limit::Tokens => self.tokens > 0 && spent.tokens >= self.tokens,
            Limit::Time => !self.time.is_zero() && spent.time >= self.time,
            Limit::Files => self.files > 0 && spent.files >= self.files,
            Limit::Commands => self.commands > 0 && spent.commands >= self.commands,
        }
    }

    /// Gives as much of `limit` again as the mission had at first, from what
    /// it spent: more than the limit may have gone in one step.
    fn extend(&mut self, limit: Limit, first: &Budget, spent: &Spent) {
        match limit {
            Limit::Steps => self.steps = spent.steps + first.steps.max(1),
            Limit::Tokens => self.tokens = spent.tokens + first.tokens,
            Limit::Time => self.time = spent.time + first.time,
            Limit::Files => self.files = spent.files + first.files,
            Limit::Commands => self.commands = spent.commands + first.commands,
        }
    }
}

/// What a mission spent so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Spent {
    /// The replies of the model.
    pub steps: usize,
    /// The tokens sent and received, estimated when the provider says
    /// nothing of them.
    pub tokens: u64,
    /// The time at work.
    pub time: Duration,
    /// The files changed, made or deleted by its tools.
    pub files: usize,
    /// The commands and the tests run.
    pub commands: usize,
}

/// What a mission has no more of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// The replies of the model.
    Steps,
    /// The tokens.
    Tokens,
    /// The time.
    Time,
    /// The files changed.
    Files,
    /// The commands and the tests.
    Commands,
}

/// The person, who answers the questions of the agent: the time they take is
/// theirs, not that of the mission.
pub(crate) struct Person<'a> {
    answers: &'a Receiver<Approval>,
    took: Cell<Duration>,
}

impl<'a> Person<'a> {
    pub(crate) fn new(answers: &'a Receiver<Approval>) -> Person<'a> {
        Person {
            answers,
            took: Cell::default(),
        }
    }

    /// Waits for the answer about a command, a file or a limit. A `permit`
    /// withdrawn ends the wait: the question has no meaning any more, and
    /// the window took it off the screen.
    pub(crate) fn answer(&self, cancel: &AtomicBool, permit: Option<&Permit>) -> Option<Approval> {
        let asked = Instant::now();
        let answer = loop {
            if cancel.load(Ordering::Relaxed) {
                break None;
            }
            match self.answers.recv_timeout(Duration::from_millis(100)) {
                Ok(a) => break Some(a),
                Err(RecvTimeoutError::Timeout) => {
                    if permit.is_some_and(|p| !p.may_run()) {
                        // An answer given just before is not one for the
                        // next question.
                        while self.answers.try_recv().is_ok() {}
                        break None;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break None,
            }
        };
        self.took.set(self.took.get() + asked.elapsed());
        answer
    }

    /// Counts as theirs the time another agent took.
    pub(crate) fn waited(&self, since: Instant) {
        self.took.set(self.took.get() + since.elapsed());
    }
}

/// Counts what a mission spends, and stops it at its limits.
#[derive(Debug)]
pub(crate) struct Meter {
    /// What it had at first: what a yes gives again.
    first: Budget,
    /// What it may spend now.
    budget: Budget,
    spent: Spent,
    /// The time spent before it was taken up again.
    before: Duration,
    started: Instant,
    /// The files it changed.
    files: BTreeSet<String>,
    /// The limit the person did not lift: the mission ends.
    ended: Option<Limit>,
}

impl Meter {
    /// Starts counting, after what was `spent` before.
    pub(crate) fn start(budget: Budget, spent: Spent) -> Meter {
        Meter {
            first: budget,
            budget,
            spent,
            before: spent.time,
            started: Instant::now(),
            files: BTreeSet::new(),
            ended: None,
        }
    }

    /// The steps left.
    pub(crate) fn steps_left(&self) -> usize {
        self.budget.steps.saturating_sub(self.spent.steps)
    }

    /// Whether this step is the one that leaves half of them.
    pub(crate) fn is_half(&self) -> bool {
        self.steps_left() == self.first.steps / 2
    }

    /// The limit that ended the mission, if any.
    pub(crate) fn ended(&self) -> Option<Limit> {
        self.ended
    }

    /// Counts a reply of the model that is about to be asked: its number.
    pub(crate) fn step(&mut self) -> usize {
        self.spent.steps += 1;
        self.spent.steps
    }

    /// Counts the tokens of a reply.
    pub(crate) fn tokens(&mut self, tokens: u64) {
        self.spent.tokens += tokens;
    }

    /// Counts a command, or tests, about to run.
    pub(crate) fn command(&mut self) {
        self.spent.commands += 1;
    }

    /// Counts a file changed, once however often it is.
    pub(crate) fn changed(&mut self, path: String) {
        if self.files.insert(path) {
            self.spent.files += 1;
        }
    }

    /// Whether the mission changed this file already: it may again.
    pub(crate) fn has_changed(&self, path: &str) -> bool {
        self.files.contains(path)
    }

    /// Tells the window what is spent, and of how much.
    pub(crate) fn tell(&mut self, person: &Person, send: &mut impl FnMut(Update)) {
        let since = self.started.elapsed().saturating_sub(person.took.get());
        self.spent.time = self.before + since;
        send(Update::Spent(self.spent, self.budget));
    }

    /// Whether the mission may spend more of `limit`: with nothing left, the
    /// person is asked. Their no ends it.
    pub(crate) fn has_room(
        &mut self,
        limit: Limit,
        person: &Person,
        cancel: &AtomicBool,
        send: &mut impl FnMut(Update),
    ) -> bool {
        if !self.budget.is_over(limit, &self.spent) {
            return true;
        }
        send(Update::Reached(limit));
        match person.answer(cancel, None) {
            Some(Approval::Once | Approval::Always) => {
                self.budget.extend(limit, &self.first, &self.spent);
                self.tell(person, send);
                true
            }
            Some(Approval::Refused) | None => {
                self.ended = Some(limit);
                false
            }
        }
    }
}

/// What the model is told when a limit ended the mission: it reads it only
/// if the work is taken up again.
pub(crate) const ENDED: &str = "The person ended the mission here: a limit was reached.";

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    const LIMITS: [Limit; 5] = [
        Limit::Steps,
        Limit::Tokens,
        Limit::Time,
        Limit::Files,
        Limit::Commands,
    ];

    fn budget() -> Budget {
        Budget {
            steps: 2,
            tokens: 100,
            time: Duration::from_secs(60),
            files: 2,
            commands: 2,
        }
    }

    fn spent() -> Spent {
        Spent {
            steps: 2,
            tokens: 250,
            time: Duration::from_secs(61),
            files: 2,
            commands: 2,
        }
    }

    /// Asks about `limit`, the person answering `answer`: whether it goes on,
    /// and what was sent.
    fn asked(meter: &mut Meter, limit: Limit, answer: Approval) -> (bool, Vec<Update>) {
        let (answers, given) = mpsc::channel();
        answers.send(answer).unwrap();
        let mut sent = Vec::new();
        let person = Person::new(&given);
        let on = meter.has_room(limit, &person, &AtomicBool::new(false), &mut |u| {
            sent.push(u);
        });
        (on, sent)
    }

    #[test]
    fn each_limit_reached_asks_and_a_yes_gives_as_much_again() {
        for limit in LIMITS {
            let mut meter = Meter::start(budget(), spent());
            let (on, sent) = asked(&mut meter, limit, Approval::Once);
            assert!(on, "{limit:?}");
            assert_eq!(sent[0], Update::Reached(limit));
            // Enough for the next one, though one step spent more than all.
            let (on, sent) = asked(&mut meter, limit, Approval::Refused);
            assert!(on && sent.is_empty(), "{limit:?}: {sent:?}");
            assert_eq!(meter.ended(), None);
        }
    }

    #[test]
    fn a_no_ends_the_mission_and_nothing_is_asked_before_the_limit() {
        for limit in LIMITS {
            let mut meter = Meter::start(budget(), Spent::default());
            assert_eq!(asked(&mut meter, limit, Approval::Refused), (true, vec![]));
            let mut meter = Meter::start(budget(), spent());
            let (on, sent) = asked(&mut meter, limit, Approval::Refused);
            assert!(!on);
            assert_eq!(sent, [Update::Reached(limit)]);
            assert_eq!(meter.ended(), Some(limit));
        }
    }

    #[test]
    fn without_a_limit_only_the_steps_end() {
        for limit in LIMITS {
            let mut meter = Meter::start(Budget::steps(2), spent());
            let (on, _) = asked(&mut meter, limit, Approval::Refused);
            assert_eq!(on, limit != Limit::Steps, "{limit:?}");
        }
    }

    #[test]
    fn a_file_counts_once_and_the_time_of_the_person_does_not() {
        let mut meter = Meter::start(budget(), Spent::default());
        for path in ["a.rs", "b.rs", "a.rs"] {
            meter.changed(path.to_owned());
        }
        assert!(meter.has_changed("a.rs") && !meter.has_changed("c.rs"));
        let (_answers, given) = mpsc::channel();
        let person = Person::new(&given);
        let cancel = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(400));
                cancel.store(true, Ordering::Relaxed);
            });
            assert_eq!(person.answer(&cancel, None), None);
        });
        let mut told = Vec::new();
        meter.tell(&person, &mut |u| told.push(u));
        let [Update::Spent(spent, _)] = &told[..] else {
            panic!("{told:?}");
        };
        assert_eq!(spent.files, 2);
        assert!(spent.time < Duration::from_millis(300), "{spent:?}");
    }
}
