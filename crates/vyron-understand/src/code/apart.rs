//! The files that do several things: groups of definitions that share
//! nothing, and could each have a file of its own.

use super::{Code, Item};
use std::collections::{BTreeMap, BTreeSet};

/// How many lines a group has at least: a few lines are well where they are.
const LEAST: usize = 100;

/// A file that does several things.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Apart {
    /// The file, in [`Code::files`].
    pub file: usize,
    /// The things it does, the longest first: two at least.
    pub groups: Vec<Group>,
}

/// Definitions of a file that use each other, and none of the others there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// The definitions, in [`Code::items`], in the order of the file.
    pub items: Vec<usize>,
    /// How many lines they take.
    pub lines: usize,
    /// How many other files use them.
    pub users: usize,
}

impl Code {
    /// The files that do several things, first those that would gain most
    /// from being divided. A doubtful link joins as a sure one does: what is
    /// told apart shares nothing that was seen. The tests are left out.
    pub fn apart(&self) -> Vec<Apart> {
        let mut all: Vec<Apart> = Vec::new();
        for (file, groups) in self.groups() {
            if crate::architecture::is_aside(&self.files[file]) {
                continue;
            }
            let groups = groups.into_values().map(|items| self.group(file, items));
            let mut groups: Vec<Group> = groups.filter(|one| one.lines >= LEAST).collect();
            if groups.len() > 1 {
                groups.sort_by_key(|one| std::cmp::Reverse(one.lines));
                all.push(Apart { file, groups });
            }
        }
        all.sort_by_key(|one| std::cmp::Reverse(one.groups[1].lines));
        all
    }

    /// The definitions of each file, gathered: those written in one another,
    /// those of a same type, those that use one another.
    fn groups(&self) -> BTreeMap<usize, BTreeMap<usize, Vec<usize>>> {
        let count = self.items.len();
        let told: Vec<bool> = (0..count).map(|n| self.is_told(n)).collect();
        let mut leads: Vec<usize> = (0..count).collect();
        let mut types: BTreeMap<(usize, &str), usize> = BTreeMap::new();
        for (n, one) in self.items.iter().enumerate().filter(|(n, _)| told[*n]) {
            if let Some(within) = one.within.filter(|within| told[*within]) {
                join(&mut leads, n, within);
            }
            let name = match one.owner.as_str() {
                "" => &one.name,
                owner => owner,
            };
            let first = *types.entry((one.file, name)).or_insert(n);
            join(&mut leads, n, first);
        }
        for link in &self.links {
            let here = self.items[link.from].file == self.items[link.to].file;
            if here && told[link.from] && told[link.to] {
                join(&mut leads, link.from, link.to);
            }
        }
        let mut groups: BTreeMap<usize, BTreeMap<usize, Vec<usize>>> = BTreeMap::new();
        for n in (0..count).filter(|n| told[*n]) {
            let of_file = groups.entry(self.items[n].file).or_default();
            of_file.entry(lead(&mut leads, n)).or_default().push(n);
        }
        groups
    }

    fn group(&self, file: usize, items: Vec<usize>) -> Group {
        let is_inside = |one: &Item| {
            let within = one.within.map(|within| &self.items[within]);
            within.is_some_and(|within| within.kind != "file")
        };
        let own = items.iter().map(|&n| &self.items[n]);
        let own = own.filter(|one| !is_inside(one));
        let users = items.iter().flat_map(|&n| self.users(n));
        let users = users.map(|link| self.items[link.from].file);
        let users: BTreeSet<usize> = users.filter(|user| *user != file).collect();
        Group {
            lines: own.map(|one| one.end + 1 - one.line).sum(),
            users: users.len(),
            items,
        }
    }

    /// Whether a definition is one of those told apart: not the file itself,
    /// a module in it, nor a test and what is written for it.
    fn is_told(&self, mut n: usize) -> bool {
        loop {
            let one = &self.items[n];
            if one.test || matches!(one.kind.as_str(), "file" | "mod") {
                return false;
            }
            match one.within {
                Some(within) if self.items[within].kind != "file" => n = within,
                _ => return true,
            }
        }
    }
}

/// The one that stands for the group of `n`.
fn lead(leads: &mut [usize], mut n: usize) -> usize {
    while leads[n] != n {
        leads[n] = leads[leads[n]];
        n = leads[n];
    }
    n
}

fn join(leads: &mut [usize], a: usize, b: usize) {
    let (a, b) = (lead(leads, a), lead(leads, b));
    leads[a.max(b)] = a.min(b);
}
