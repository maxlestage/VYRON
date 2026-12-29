//! One mission that several agents do one after the other: each has its own
//! work, starts from what those before gave back, and never does more than it
//! would alone. The person chose them and their order; nothing is written in
//! the project before they accept it.

use crate::rule::{Autonomy, Reach, Specialty};
use crate::tools::{Change, Proposed};
use crate::verdict::{Given, Proof};

/// The most agents of one mission.
pub const MOST: usize = 5;

/// The most characters told of what an agent gave back.
const TOLD: usize = 4_000;

/// The most files named to the next one.
const NAMED: usize = 60;

/// What an agent gave back, before the next one starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handed {
    /// Which one.
    pub specialty: Specialty,
    /// What it says of its work.
    pub said: String,
    /// What VYRON saw of it.
    pub given: Option<Given>,
    /// It asks for something to be corrected.
    pub again: bool,
}

/// How far a mission of these agents can go: as far as the one of them that
/// goes the furthest.
pub fn most(first: Specialty, then: &[Specialty]) -> Autonomy {
    let then = then.iter().map(|each| each.most());
    then.fold(first.most(), Autonomy::max)
}

/// How far each agent of a mission goes: the first one, then the others. One
/// alone goes as the mission does; several write only in a copy, or propose.
pub(crate) fn legs(reach: &Reach, then: &[Specialty], in_copy: bool) -> Vec<Reach> {
    let mut all = vec![reach.specialty];
    all.extend(then.iter().take(MOST - 1));
    let most = match all.len() > 1 && !in_copy {
        true => Autonomy::Propose,
        false => Autonomy::Act,
    };
    let each = all.into_iter().map(|specialty| {
        let leg = Reach {
            specialty,
            level: reach.level.min(most),
            folders: reach.folders.clone(),
        };
        leg.kept_to_its_work(in_copy)
    });
    each.collect()
}

/// The place of the agents in the mission.
pub(crate) struct Relay {
    legs: Vec<Reach>,
    at: usize,
    /// The work went back once already.
    returned: bool,
    handed: Vec<Handed>,
}

/// What comes after an agent gave its work back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    /// Another one starts.
    Agent,
    /// It was the last one.
    Over {
        /// It still asks for something to be corrected.
        again: bool,
    },
}

impl Relay {
    pub(crate) fn new(legs: Vec<Reach>) -> Relay {
        Relay {
            legs,
            at: 0,
            returned: false,
            handed: Vec::new(),
        }
    }

    /// Whether there is more than one agent.
    pub(crate) fn has_others(&self) -> bool {
        self.legs.len() > 1
    }

    /// How far each of them goes.
    pub(crate) fn all(&self) -> &[Reach] {
        &self.legs
    }

    /// How far the one at work goes.
    pub(crate) fn now(&self) -> &Reach {
        &self.legs[self.at]
    }

    /// Whether any of them acts.
    pub(crate) fn acts(&self) -> bool {
        self.legs.iter().any(|leg| leg.level == Autonomy::Act)
    }

    /// The one the whole mission is judged by, of those that worked: the last
    /// that changes files, or else the last.
    pub(crate) fn judged_by(&self) -> Specialty {
        let writes = |leg: &&Reach| leg.specialty.most() != Autonomy::Advise;
        let judged = self.legs[..=self.at].iter().rev().find(writes);
        judged.unwrap_or(self.now()).specialty
    }

    /// The one before that would correct the work of the mission: the last
    /// that changes files.
    fn before(&self) -> Option<usize> {
        let writes = |leg: &Reach| leg.level != Autonomy::Advise;
        self.legs[..self.at].iter().rposition(writes)
    }

    /// Whether the one at work may send the work back.
    fn may_return(&self) -> bool {
        self.now().level == Autonomy::Advise && self.before().is_some()
    }

    /// Takes what the one at work gave back: what comes next. The work goes
    /// back once, not more: two that never agree would go on for ever.
    pub(crate) fn hand(&mut self, handed: Handed) -> Next {
        let again = handed.again && self.may_return();
        self.handed.push(handed);
        if let Some(before) = self.before().filter(|_| again && !self.returned) {
            self.returned = true;
            self.at = before;
            return Next::Agent;
        }
        if self.at + 1 == self.legs.len() {
            return Next::Over { again };
        }
        self.at += 1;
        Next::Agent
    }

    /// What the one about to work is told of the others: who they are, what
    /// they gave back, and what changed so far.
    pub(crate) fn told(&self, changes: &[Change], proof: Proof, room: usize) -> String {
        if !self.has_others() {
            return String::new();
        }
        let names: Vec<&str> = self.legs.iter().map(|leg| leg.specialty.id()).collect();
        let mut out = format!(
            "Several agents do this mission one after the other: {}. You are number {} of {}: do your own work, and leave theirs to them.\n",
            names.join(", "),
            self.at + 1,
            names.len()
        );
        // What the last ones said counts most.
        let mut told: Vec<String> = Vec::new();
        let mut left = room;
        for handed in self.handed.iter().rev() {
            let said: String = handed.said.chars().take(TOLD.min(left)).collect();
            if said.trim().is_empty() {
                continue;
            }
            left -= said.chars().count();
            let mut text = format!("The {} said:\n{}\n", handed.specialty.id(), said.trim());
            let absent = handed.given.as_ref().map_or(0, Given::absent);
            if absent > 0 {
                text.push_str(&format!(
                    "The editor checked: {absent} of the places it names are not there. Do not rely on it alone.\n"
                ));
            }
            told.push(text);
        }
        told.reverse();
        out.extend(told);
        if !changes.is_empty() {
            let files: Vec<String> = changes.iter().take(NAMED).map(file).collect();
            out.push_str(&format!("Changed so far: {}", files.join(", ")));
            if changes.len() > NAMED {
                out.push_str(&format!(" and {} others", changes.len() - NAMED));
            }
            out.push_str(".\n");
            out.push_str(match proof {
                Proof::Passed => "The editor saw the tests pass after the last change.\n",
                Proof::Failing => "The editor saw tests fail after the last change.\n",
                Proof::Broken => "The tests did not get to their end after the last change.\n",
                Proof::Older => "Files changed since the last tests.\n",
                Proof::Missing | Proof::Nothing => "The editor saw no test of these changes.\n",
            });
        }
        if self.may_return() {
            out.push_str(match self.returned {
                false => "When something must be corrected before the person accepts this work, add \"again\":true to your finish action, and say what, `path:line`: the work goes back, once, to the agent that changes the files. Not for a matter of taste.\n",
                true => "The work came back corrected. Look whether what was asked is done. When something must still be corrected, add \"again\":true to your finish action: the person is told, and nobody works after you.\n",
            });
        } else if self.returned && self.now().level != Autonomy::Advise {
            out.push_str(
                "The work came back to be corrected: do what was asked just above, and nothing else.\n",
            );
        }
        out.push('\n');
        out
    }
}

fn file(change: &Change) -> String {
    let what = match &change.proposed {
        Some(Proposed::Deleted) => " (deleted)",
        _ if change.made() => " (new)",
        _ => "",
    };
    format!("{}{what}", change.path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Specialty; 4] = [
        Specialty::Architect,
        Specialty::Developer,
        Specialty::Tests,
        Specialty::Review,
    ];

    fn relay(level: Autonomy, in_copy: bool) -> Relay {
        let reach = Reach {
            specialty: ALL[0],
            ..Reach::at(level)
        };
        Relay::new(legs(&reach, &ALL[1..], in_copy))
    }

    fn handed(relay: &Relay, again: bool) -> Handed {
        Handed {
            specialty: relay.now().specialty,
            said: format!("said by {}", relay.now().specialty.id()),
            given: None,
            again,
        }
    }

    /// Hands the work on until its end, each asking `again` or not: who
    /// worked, and whether something is still asked at the end.
    fn worked(relay: &mut Relay, again: bool) -> (Vec<Specialty>, bool) {
        let mut who = Vec::new();
        loop {
            who.push(relay.now().specialty);
            if let Next::Over { again } = relay.hand(handed(relay, again)) {
                return (who, again);
            }
        }
    }

    #[test]
    fn each_goes_as_far_as_it_would_alone_and_no_further_than_the_mission() {
        for level in Autonomy::ALL {
            for in_copy in [true, false] {
                let relay = relay(level, in_copy);
                for (leg, specialty) in relay.legs.iter().zip(ALL) {
                    assert_eq!(leg.specialty, specialty);
                    assert!(leg.level <= level && leg.level <= specialty.most());
                    // What one wrote is read by the next before the person
                    // accepts it: never in the project itself.
                    assert!(in_copy || leg.level < Autonomy::Act);
                }
                assert_eq!(relay.acts(), in_copy && level == Autonomy::Act);
            }
        }
        let alone = legs(&Reach::at(Autonomy::Act), &[], false);
        assert_eq!(alone, [Reach::at(Autonomy::Act)], "as before");
        let many = legs(&Reach::at(Autonomy::Act), &[Specialty::Tests; 20], true);
        assert_eq!(many.len(), MOST);
    }

    #[test]
    fn the_work_goes_back_once_and_no_more() {
        let mut one = relay(Autonomy::Act, true);
        assert_eq!(worked(&mut one, false), (ALL.to_vec(), false));

        let mut one = relay(Autonomy::Act, true);
        let (who, again) = worked(&mut one, true);
        let back = [&ALL[..], &[Specialty::Tests, Specialty::Review]].concat();
        assert_eq!(
            who, back,
            "to the last that writes, and it is looked at again"
        );
        assert!(again, "the person is told");

        // Nobody could correct it.
        let mut one = relay(Autonomy::Advise, true);
        assert_eq!(worked(&mut one, true), (ALL.to_vec(), false));
    }

    #[test]
    fn the_next_one_knows_what_was_said_and_done() {
        let mut relay = relay(Autonomy::Act, true);
        let first = relay.told(&[], Proof::Nothing, 10_000);
        assert!(first.contains("number 1 of 4"), "{first}");
        assert!(!first.contains("again"), "nothing to send back: {first}");
        relay.hand(handed(&relay, false));
        relay.hand(handed(&relay, false));
        relay.hand(handed(&relay, false));
        let changes = [Change {
            path: "src/new.rs".into(),
            ..Change::default()
        }];
        let last = relay.told(&changes, Proof::Failing, 10_000);
        for text in [
            "The architect said:\nsaid by architect",
            "The developer said:",
            "src/new.rs (new)",
            "saw tests fail",
            "\"again\":true",
        ] {
            assert!(last.contains(text), "{text}: {last}");
        }
        // With little room, the last ones are told.
        let short = relay.told(&changes, Proof::Failing, 20);
        assert!(short.contains("said by tests") && !short.contains("said by architect"));
    }

    #[test]
    fn the_mission_is_judged_by_the_last_that_writes() {
        let mut all = relay(Autonomy::Act, true);
        assert_eq!(all.judged_by(), Specialty::Architect, "the first, for now");
        worked(&mut all, false);
        assert_eq!(all.judged_by(), Specialty::Tests);
        let only_read = Reach::of(Specialty::Architect);
        let mut read = Relay::new(legs(&only_read, &[Specialty::Review], true));
        worked(&mut read, true);
        assert_eq!(read.judged_by(), Specialty::Review);
    }
}
