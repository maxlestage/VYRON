//! How long a command takes, before and after a mission changed the code: the
//! same command several times each time, because one run says little.

use std::collections::BTreeMap;
use std::time::Duration;

/// How many times a command runs each time it is measured.
pub(crate) const RUNS: usize = 5;

/// The fewest runs that say something: a slow command gets no more.
pub(crate) const LEAST: usize = 3;

/// How long the runs of one measure took.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Times {
    /// The one in the middle.
    pub median: Duration,
    /// The shortest.
    pub least: Duration,
    /// The longest.
    pub most: Duration,
}

impl Times {
    /// Those of these runs, if there is one.
    pub(crate) fn of(mut all: Vec<Duration>) -> Option<Times> {
        all.sort();
        Some(Times {
            median: *all.get(all.len() / 2)?,
            least: *all.first()?,
            most: *all.last()?,
        })
    }

    /// For the model: « 0.812 s, from 0.798 s to 0.850 s ».
    pub(crate) fn told(&self) -> String {
        let s = |time: Duration| format!("{:.3} s", time.as_secs_f64());
        let (median, least, most) = (s(self.median), s(self.least), s(self.most));
        format!("{median}, from {least} to {most}")
    }
}

/// A command measured during a mission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Speed {
    /// The command.
    pub command: String,
    /// What it took before any file changed.
    pub before: Option<Times>,
    /// What it takes since the last change.
    pub after: Option<Times>,
}

/// What two measures say of each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    /// Half of the runs, or more, are shorter than all those of before.
    Faster,
    /// Half of them, or more, are longer than all those of before.
    Slower,
    /// They are mixed: nothing can be said.
    Alike,
}

impl Speed {
    /// What came of it: none unless it was measured before and after.
    pub fn moved(&self) -> Option<Moved> {
        let (before, after) = (self.before?, self.after?);
        Some(if after.median < before.least {
            Moved::Faster
        } else if after.median > before.most {
            Moved::Slower
        } else {
            Moved::Alike
        })
    }
}

/// The measures of a mission.
#[derive(Debug, Clone, Default)]
pub(crate) struct Watch(BTreeMap<String, Speed>);

impl Watch {
    /// A file changed: what was measured since the last one is over.
    pub(crate) fn changed(&mut self) {
        self.0.values_mut().for_each(|speed| speed.after = None);
    }

    /// A command was measured, `touched` once a file changed: how it is now.
    pub(crate) fn add(&mut self, command: &str, times: Times, touched: bool) -> &Speed {
        let speed = self.0.entry(command.to_owned()).or_insert_with(|| Speed {
            command: command.to_owned(),
            before: None,
            after: None,
        });
        match touched {
            true => speed.after = Some(times),
            false => speed.before = Some(times),
        }
        speed
    }

    pub(crate) fn all(&self) -> Vec<Speed> {
        self.0.values().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(all: &[u64]) -> Times {
        let all = all.iter().map(|ms| Duration::from_millis(*ms));
        Times::of(all.collect()).unwrap()
    }

    #[test]
    fn one_quick_run_makes_nothing_faster() {
        let before = times(&[100, 120, 110, 105, 130]);
        assert_eq!(before.told(), "0.110 s, from 0.100 s to 0.130 s");
        let mut watch = Watch::default();
        assert_eq!(watch.add("bench", before, false).moved(), None);
        watch.changed();
        for (after, moved) in [
            ([50, 60, 55, 200, 70], Moved::Faster),
            ([50, 101, 102, 103, 104], Moved::Alike),
            ([140, 150, 160, 90, 145], Moved::Slower),
        ] {
            let speed = watch.add("bench", times(&after), true);
            assert_eq!(speed.moved(), Some(moved), "{after:?}");
        }
        // The code changed again: it has to be measured again.
        watch.changed();
        assert_eq!(watch.all()[0].moved(), None);
        assert_eq!(watch.all()[0].before, Some(before));
        assert_eq!(Times::of(Vec::new()), None);
    }
}
