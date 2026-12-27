//! « If I change this function, what may break? »: what depends on it, the
//! tests that would say so, and those that cannot be believed. No model is
//! asked: it is counted in the links of the project.

use super::{Code, Reached};
use crate::test_radar::{Outcome, Stats};
use std::collections::BTreeSet;

/// What changing a definition may break.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Breaks {
    /// What depends on it, by one link or by several, the tests left out:
    /// through sure links alone.
    pub depend: usize,
    /// The files they are in.
    pub files: usize,
    /// What may depend on it: another of the same name may be meant.
    pub may_depend: usize,
    /// The tests that try it, through sure links first, the nearest first.
    pub tests: Vec<Reached>,
    /// Those of them that failed in their last run: they already say
    /// something is broken.
    pub failing: Vec<usize>,
    /// Those of them that pass or fail by chance.
    pub unstable: Vec<usize>,
}

/// How well what is changed is watched over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watch {
    /// A test tries it.
    Tested,
    /// Only tests that may be about another of the same name.
    Perhaps,
    /// It is used, and no test would say that it broke.
    Blind,
    /// Nothing found uses it.
    Alone,
}

impl Breaks {
    /// How well it is watched over.
    pub fn watch(&self) -> Watch {
        match self.tests.first() {
            Some(first) if first.sure => Watch::Tested,
            Some(_) => Watch::Perhaps,
            None if self.depend + self.may_depend > 0 => Watch::Blind,
            None => Watch::Alone,
        }
    }
}

impl Code {
    /// What changing a definition may break, with what Test Radar knows of
    /// the tests.
    pub fn breaks(&self, item: usize, known: &[Stats]) -> Breaks {
        let reached = self.reach(item);
        let (tests, others): (Vec<Reached>, Vec<Reached>) =
            reached.into_iter().partition(|r| self.items[r.item].test);
        let sure = || others.iter().filter(|r| r.sure);
        let files: BTreeSet<usize> = sure().map(|r| self.items[r.item].file).collect();
        let among = |wanted: &dyn Fn(&Stats) -> bool| -> Vec<usize> {
            let named = |r: &&Reached| {
                let name = &self.items[r.item].name;
                known.iter().any(|s| wanted(s) && is_named(&s.name, name))
            };
            tests.iter().filter(named).map(|r| r.item).collect()
        };
        Breaks {
            depend: sure().count(),
            files: files.len(),
            may_depend: others.len() - sure().count(),
            failing: among(&|s| s.last == Outcome::Failed),
            unstable: among(&|s| s.flaky && s.last != Outcome::Failed),
            tests,
        }
    }
}

/// Whether what a runner calls `cart::tests::adds` or `Cart > adds` is the
/// test `adds` of the code.
fn is_named(said: &str, name: &str) -> bool {
    said.strip_suffix(name).is_some_and(|before| {
        let last = before.chars().next_back();
        last.is_none_or(|c| !c.is_alphanumeric() && c != '_')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_test_is_told_from_the_end_of_another() {
        assert!(is_named("adds", "adds"));
        assert!(is_named("cart::tests::adds", "adds"));
        assert!(is_named("Cart > adds a line", "adds a line"));
        assert!(!is_named("cart::it_adds", "adds"));
        assert!(!is_named("cart::adds_two", "adds"));
    }
}
