//! The data that go from one part of the project to another: the types that
//! a part defines, those that give them, and those that receive them.

use super::Code;
use crate::architecture::{Architecture, is_aside};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The kinds of definitions that say what data are made of. Not a trait nor
/// a module, which hold none.
const DATA: &[&str] = &[
    "struct",
    "enum",
    "union",
    "class",
    "record",
    "interface",
    "type",
];

/// A type that goes from one part to another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flow {
    /// The type, in [`Code::items`].
    pub item: usize,
    /// The folder of the part that defines it.
    pub home: PathBuf,
    /// The parts whose functions give it, the one that defines it included.
    /// Known where a language writes what a function gives.
    pub given: Vec<Side>,
    /// The other parts, whose definitions only receive it or read it.
    pub taken: Vec<Side>,
}

/// A part, on one side of a flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Side {
    /// The folder of the part.
    pub part: PathBuf,
    /// Its definitions, in [`Code::items`]: one at least.
    pub items: Vec<usize>,
}

impl Code {
    /// The types that go from one part to another, the ones most parts see
    /// first. Only what is sure is told, and the tests are left out.
    pub fn flows(&self, parts: &Architecture) -> Vec<Flow> {
        let of: BTreeMap<_, usize> = (parts.files.iter())
            .map(|file| (file.path.as_path(), file.part))
            .collect();
        let part = |item: usize| {
            let file = self.files[self.items[item].file].as_path();
            of.get(file).copied().filter(|_| !is_aside(file))
        };
        let mut flows: Vec<Flow> = Vec::new();
        for (item, one) in self.items.iter().enumerate() {
            let Some(home) = part(item).filter(|_| DATA.contains(&one.kind.as_str())) else {
                continue;
            };
            if self.is_of_tests(item) {
                continue;
            }
            let mut given: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            let mut taken: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            for &from in self.givers(item).iter().filter(|n| !self.is_of_tests(**n)) {
                if let Some(part) = part(from) {
                    given.entry(part).or_default().push(from);
                }
            }
            for link in self.users(item).filter(|link| link.sure) {
                let from = link.from;
                if let Some(part) = part(from).filter(|part| *part != home)
                    && !self.is_of_tests(from)
                    && !self.givers(item).contains(&from)
                {
                    taken.entry(part).or_default().push(from);
                }
            }
            if taken.is_empty() && given.keys().all(|part| *part == home) {
                continue;
            }
            let sides = |all: BTreeMap<usize, Vec<usize>>| {
                let mut all: Vec<Side> = all
                    .into_iter()
                    .map(|(part, items)| Side {
                        part: parts.parts[part].clone(),
                        items,
                    })
                    .collect();
                all.sort_by(|a, b| (b.items.len().cmp(&a.items.len())).then(a.part.cmp(&b.part)));
                all
            };
            flows.push(Flow {
                item,
                home: parts.parts[home].clone(),
                given: sides(given),
                taken: sides(taken),
            });
        }
        flows.sort_by_key(|flow| std::cmp::Reverse(flow.reached()));
        flows
    }

    /// The functions that give a type.
    fn givers(&self, item: usize) -> &[usize] {
        self.givers.get(&item).map_or(&[], Vec::as_slice)
    }
}

impl Flow {
    /// How many parts see it beside its own, then how many definitions.
    fn reached(&self) -> (usize, usize) {
        let sides = || self.given.iter().chain(&self.taken);
        let others: std::collections::BTreeSet<_> = sides()
            .map(|side| &side.part)
            .filter(|part| **part != self.home)
            .collect();
        (others.len(), sides().map(|side| side.items.len()).sum())
    }
}
