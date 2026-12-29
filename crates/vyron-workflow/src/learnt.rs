//! What the runs that were kept teach: how long a workflow takes, when a step
//! takes too long, and what would make it quicker or steadier.
//!
//! All is counted from the runs, without any model, and nothing is changed: a
//! [`Lesson`] gives the [`Sheet`] of its step as it could be, that the person
//! reads, corrects and saves, or not.

use crate::edit::{Sheet, sheet};
use crate::file::{Act, Step, When, Workflow};
use crate::history::{Past, Stands};
use crate::run::{How, Seen, at_once};
use std::collections::HashMap;
use std::time::Duration;

/// How many runs are looked at, the last ones.
const RUNS: usize = 20;
/// Fewer times than that teach nothing.
const ENOUGH: usize = 3;
/// How many of its last times say how long a step takes: more follow a step
/// that grows too late.
const USUAL: usize = 5;
/// How many say how long it can take.
const LONGEST: usize = 10;
/// What is won under that is not worth a word.
const WORTH: Duration = Duration::from_secs(10);
/// Nor under this part of the whole.
const PART: f64 = 0.2;

/// How long a step takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usual {
    /// Most often: half of the last times were shorter.
    pub most: Duration,
    /// The longest of the last times.
    pub longest: Duration,
}

impl Usual {
    /// Whether this is far more than it ever took lately: it may never end.
    ///
    /// Against its usual time, one run out of six would be told too long: the
    /// computer is busy, or there is more to do. Against twice the longest, one
    /// out of forty (measured on 396 steps of the CI of VYRON).
    pub fn is_passed_by(&self, took: Duration) -> bool {
        took > (self.longest * 2).max(self.longest + WORTH)
    }

    fn of(times: &[Duration]) -> Option<Usual> {
        let mut last = times.get(..times.len().min(USUAL))?.to_vec();
        last.sort();
        Some(Usual {
            most: *last.get(last.len() / 2).filter(|_| last.len() >= ENOUGH)?,
            longest: *times.iter().take(LONGEST).max()?,
        })
    }
}

/// What the runs say of a step, and what could be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lesson {
    /// The place of the step in its workflow.
    pub step: usize,
    /// What they say.
    pub what: What,
    /// The step as it could be; none when only the person knows what to do.
    pub better: Option<Sheet>,
}

/// What the runs say of a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// It waits for this one, only because it is written under it. Together,
    /// the whole would be that much shorter.
    Alongside(usize, Duration),
    /// It is done each time, and takes that long: it does not say what it
    /// reads.
    Always(Duration),
    /// It passed and failed on the very same files.
    Unsteady,
    /// It passed only when it was tried again, so many times out of so many.
    Again(usize, usize),
    /// Trying it again never helped, so many times.
    TriedInVain(usize),
    /// Its time was over so many times, and it passes in nearly as long.
    ShortOfTime(usize),
    /// It has no limit, and was stopped once far past its longest time.
    Endless,
    /// It is what stopped the workflow, so many times out of so many.
    Breaks(usize, usize),
}

/// What the runs of a workflow teach.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Learnt {
    /// How many runs taught it.
    pub runs: usize,
    /// How long each step takes when it works; none when it is not known.
    pub steps: Vec<Option<Usual>>,
    /// How long each lasts, even when nothing had to be done.
    lasts: Vec<Option<Duration>>,
    /// What could be better, the most useful first.
    pub lessons: Vec<Lesson>,
}

/// Where a step is, for [`Learnt::left`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Now {
    /// It did not start.
    Waits,
    /// It started that long ago.
    Runs(Duration),
    /// Nothing more comes of it.
    Over,
}

impl Learnt {
    /// What these runs, the last first, teach of this workflow. `text`: its
    /// file, that says what the person wrote and what goes without saying.
    pub fn of(runs: &[Past], workflow: &Workflow, text: &str) -> Learnt {
        let runs: Vec<&Past> = runs
            .iter()
            .filter(|past| past.workflow.id == workflow.id && past.stands == Stands::Over)
            .take(RUNS)
            .collect();
        let heard: Vec<Heard> = workflow
            .steps
            .iter()
            .map(|step| Heard::of(step, &runs))
            .collect();
        let mut learnt = Learnt {
            runs: runs.len(),
            steps: heard.iter().map(|its| Usual::of(&its.passed)).collect(),
            lasts: heard
                .iter()
                // One that never passed still takes its time.
                .map(|its| Usual::of(&its.lasted).or_else(|| Usual::of(&its.missed)))
                .map(|usual| Some(usual?.most))
                .collect(),
            lessons: Vec::new(),
        };
        learnt.lessons = learnt.lessons_of(workflow, text, &heard);
        learnt
    }

    /// How long the whole takes from the first step to the last; none when a
    /// step is not known well enough. What waits for the person is not
    /// counted.
    pub fn whole(&self, workflow: &Workflow) -> Option<Duration> {
        self.left(workflow, &vec![Now::Waits; workflow.steps.len()])
    }

    /// How long is left once its steps are there.
    pub fn left(&self, workflow: &Workflow, now: &[Now]) -> Option<Duration> {
        let mut left = Vec::new();
        for (at, step) in workflow.steps.iter().enumerate() {
            let its = now.get(at).copied().unwrap_or(Now::Waits);
            left.push(match its {
                Now::Over => None,
                // It only comes after a failure.
                Now::Waits if step.when == When::Failed => None,
                Now::Waits if !step.is_here() => None,
                Now::Waits => Some((*self.lasts.get(at)?)?),
                Now::Runs(since) => Some((*self.lasts.get(at)?)?.saturating_sub(since)),
            });
        }
        let going: Vec<bool> = (0..workflow.steps.len())
            .map(|at| matches!(now.get(at), Some(Now::Runs(_))))
            .collect();
        let needs: Vec<&[usize]> = workflow.steps.iter().map(|s| &*s.needs).collect();
        Some(lasts(&needs, &left, &going, at_once(workflow)))
    }

    fn lessons_of(&self, workflow: &Workflow, text: &str, heard: &[Heard]) -> Vec<Lesson> {
        let whole = self.whole(workflow);
        let part = |time: Duration| {
            let whole = whole.map_or(f64::MAX, |whole| whole.as_secs_f64());
            time >= WORTH && time.as_secs_f64() >= whole * PART
        };
        let mut found: Vec<(Duration, Lesson)> = Vec::new();
        for (at, (step, its)) in workflow.steps.iter().zip(heard).enumerate() {
            let Some(written) = sheet(text, &workflow.id, &step.id) else {
                continue;
            };
            let usual = self.steps[at];
            let most = usual.map_or(Duration::ZERO, |usual| usual.most);
            let changed = |change: &dyn Fn(&mut Sheet)| {
                let mut better = written.clone();
                change(&mut better);
                Some(better)
            };
            let mut say = |weight, what, better| {
                let lesson = Lesson {
                    step: at,
                    what,
                    better,
                };
                found.push((weight, lesson));
            };
            if let Some((before, won)) = self.alongside(workflow, text, at, whole)
                && part(won)
            {
                let after: Vec<String> = workflow.steps[before]
                    .needs
                    .iter()
                    .map(|need| workflow.steps[*need].id.clone())
                    .collect();
                let better = changed(&|sheet| sheet.needs = after.clone());
                say(won, What::Alongside(before, won), better);
            }
            if its.can_be_spared(step, workflow) && part(most) {
                // Only the person knows what it reads.
                say(most / 2, What::Always(most), changed(&|_| {}));
            }
            if its.unsteady {
                say(most, What::Unsteady, None);
            } else if its.again >= 2 {
                say(most, What::Again(its.again, its.ran()), None);
            } else if its.in_vain >= ENOUGH && its.again == 0 {
                let better = changed(&|sheet| sheet.tries = 1);
                say(most, What::TriedInVain(its.in_vain), better);
            }
            if let (Some(limit), Some(usual)) = (step.limit, usual)
                && its.late >= 2
                && usual.longest.as_secs_f64() >= limit.as_secs_f64() * 0.7
            {
                let better = changed(&|sheet| sheet.limit = written_time(limit * 2));
                say(limit, What::ShortOfTime(its.late), better);
            }
            if let (None, Some(usual)) = (step.limit, usual)
                && its.stopped.iter().any(|took| usual.is_passed_by(*took))
            {
                let limit = (usual.longest * 3).max(Duration::from_secs(60));
                let better = changed(&|sheet| sheet.limit = written_time(limit));
                say(limit, What::Endless, better);
            }
            if its.broke >= ENOUGH && its.broke * 4 >= its.ran() {
                say(most, What::Breaks(its.broke, its.ran()), None);
            }
        }
        found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.step.cmp(&b.1.step)));
        found.into_iter().map(|(_, lesson)| lesson).collect()
    }

    /// The step this one waits for without the person having said so, and what
    /// would be won if they went together.
    fn alongside(
        &self,
        workflow: &Workflow,
        text: &str,
        at: usize,
        whole: Option<Duration>,
    ) -> Option<(usize, Duration)> {
        let step = &workflow.steps[at];
        let [before] = step.needs[..] else {
            return None;
        };
        let first = &workflow.steps[before];
        // What makes something is waited for because of it, and what the person
        // agrees to, or what goes elsewhere, comes last on purpose.
        let makes = !first.makes.is_empty() || !first.keep.is_empty();
        let apart = step.ask.is_some() || first.ask.is_some() || workflow.target.is_some();
        let when = step.when != When::Passed;
        if makes || apart || when || !crate::edit::goes_without_saying(text, &workflow.id, &step.id)
        {
            return None;
        }
        let mut other = workflow.clone();
        other.steps[at].needs = first.needs.clone();
        let won = whole?.checked_sub(self.whole(&other)?)?;
        Some((before, won))
    }
}

/// What the runs say of a step, before anything is made of it.
#[derive(Default)]
struct Heard {
    /// How long it took each time it passed, the last first.
    passed: Vec<Duration>,
    /// The same, with the times when nothing had to be done.
    lasted: Vec<Duration>,
    /// How long it ran when the person stopped it.
    stopped: Vec<Duration>,
    /// How long it took each time it failed.
    missed: Vec<Duration>,
    /// How many times it passed, but not at once.
    again: usize,
    /// How many times it failed after all its tries.
    in_vain: usize,
    /// How many times its time was over.
    late: usize,
    /// How many times it is what stopped the workflow.
    broke: usize,
    /// Whether it passed and failed on the same files.
    unsteady: bool,
}

impl Heard {
    fn of(step: &Step, runs: &[&Past]) -> Heard {
        let mut heard = Heard::default();
        let mut prints: HashMap<&str, bool> = HashMap::new();
        for past in runs {
            let same = |its: &Step| its.id == step.id && its.act == step.act;
            let Some(at) = past.workflow.steps.iter().position(same) else {
                continue;
            };
            let Some(left) = &past.steps[at].left else {
                continue;
            };
            let passed = match left.how {
                How::Passed => {
                    heard.passed.push(left.took);
                    heard.lasted.push(left.took);
                    heard.again += usize::from(left.tries > 1);
                    true
                }
                How::Unchanged(_) => {
                    heard.lasted.push(left.took);
                    continue;
                }
                How::Failed(_) | How::Found(..) => {
                    heard.in_vain += usize::from(left.tries > 1);
                    false
                }
                How::TimedOut(_) => {
                    heard.late += 1;
                    false
                }
                How::Stopped => {
                    heard.stopped.push(left.took);
                    continue;
                }
                _ => continue,
            };
            if !passed {
                heard.missed.push(left.took);
                heard.broke += usize::from(past.broken == Some(at));
            }
            // Out of time, it says nothing of the files.
            if let (Seen::Print(print), true) = (&left.seen, !matches!(left.how, How::TimedOut(_)))
            {
                let before = prints.insert(&print.read, passed);
                heard.unsteady |= before.is_some_and(|before| before != passed);
            }
        }
        heard
    }

    /// How many times it ran to its end.
    fn ran(&self) -> usize {
        self.passed.len() + self.missed.len()
    }

    /// Whether it could be left alone when nothing changed, if it said what it
    /// reads. One that goes on the Internet, or elsewhere, depends on more.
    fn can_be_spared(&self, step: &Step, workflow: &Workflow) -> bool {
        self.passed.len() >= USUAL
            && matches!(step.act, Act::Command(_))
            && step.files.is_empty()
            && step.ask.is_none()
            && step.keys.is_empty()
            && step.tries == 1
            && step.when == When::Passed
            && !step.inside.as_ref().is_some_and(|inside| inside.internet)
            && workflow.target.is_none()
    }
}

/// How long steps last when each waits for others, and only some run at the
/// same time. None: it is over, or is not done. `going`: those that already
/// run.
fn lasts(
    needs: &[&[usize]],
    left: &[Option<Duration>],
    going: &[bool],
    at_once: usize,
) -> Duration {
    let mut left = left.to_vec();
    let mut runs: Vec<bool> = going.to_vec();
    let mut clock = Duration::ZERO;
    loop {
        for at in 0..left.len() {
            let free = runs.iter().filter(|runs| **runs).count() < at_once;
            let ready = needs[at].iter().all(|need| left[*need].is_none());
            if free && ready && left[at].is_some() {
                runs[at] = true;
            }
        }
        let next = (0..left.len()).filter(|at| runs[*at]);
        let Some(next) = next.filter_map(|at| left[at]).min() else {
            return clock;
        };
        clock += next;
        for at in 0..left.len() {
            if runs[at] {
                left[at] = left[at]
                    .and_then(|its| its.checked_sub(next))
                    .filter(|t| !t.is_zero());
                runs[at] = left[at].is_some();
            }
        }
    }
}

/// A time as the file writes it, never shorter: whole minutes, or hours.
fn written_time(time: Duration) -> String {
    let minutes = time.as_secs().div_ceil(60).max(1);
    match minutes % 60 {
        0 => format!("{}h", minutes / 60),
        _ => format!("{minutes}m"),
    }
}

#[cfg(test)]
mod tests;
