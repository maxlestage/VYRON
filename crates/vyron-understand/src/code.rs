//! Which function uses which, and which test tries it: the definitions of
//! the project ([`crate::symbols`]) and its files ([`crate::graph`]), joined
//! by reading the names each definition uses.
//!
//! No server is needed, so it works in every project, at once. What a name
//! means is decided as its language does: the file itself, what it imports,
//! the package, the type of the thing a method is called on when it is
//! written nearby. A link that one definition alone can explain is sure;
//! another is given as doubtful, never as true. What comes from a library is
//! not guessed to be of the project.

mod apart;
mod breaks;
mod flows;
mod meaning;
mod read;
mod told;

use crate::graph::Graph;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_filesystem::Exclude;
use vyron_filesystem::project::several;

pub use apart::{Apart, Group};
pub use breaks::{Breaks, Watch};
pub use flows::{Flow, Side};
pub use told::told;

/// The largest file read, in bytes: a longer one is made by a tool.
pub const LARGEST: u64 = 1024 * 1024;

/// A function, a type, a constant, a test, or a file as a whole for what is
/// written outside of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Its name; the text that names a test, when it has no other.
    pub name: String,
    /// `fn`, `class`, `const`… as its language says it, `test` or `file`.
    pub kind: String,
    /// The file it is in, in [`Code::files`].
    pub file: usize,
    /// Its first line, from 1.
    pub line: usize,
    /// Its last line.
    pub end: usize,
    /// The definition it is written in, or its file; none for a file.
    pub within: Option<usize>,
    /// The type or the class it is a method of; empty when none.
    pub owner: String,
    /// Whether it is a test, which a tool runs.
    pub test: bool,
}

impl Item {
    /// Its name, after the type it belongs to: `Cart.add`.
    pub fn full_name(&self) -> String {
        match self.owner.as_str() {
            "" => self.name.clone(),
            owner => format!("{owner}.{}", self.name),
        }
    }
}

/// One definition uses another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Link {
    /// The one that uses, in [`Code::items`].
    pub from: usize,
    /// The one used.
    pub to: usize,
    /// The first line that says so, from 1.
    pub line: usize,
    /// Whether it can be no other. False: it may be another of the same
    /// name, or one of a library.
    pub sure: bool,
}

/// A definition reached from another, by the links between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reached {
    /// The definition, in [`Code::items`].
    pub item: usize,
    /// How many links away: 1 for one that uses it itself.
    pub steps: usize,
    /// Whether every link on the way is sure.
    pub sure: bool,
}

/// The definitions of a project, and which uses which.
#[derive(Debug, Clone, Default)]
pub struct Code {
    /// Its files, relative to the root.
    pub files: Vec<PathBuf>,
    /// The definitions: those of a file follow each other, after the file.
    pub items: Vec<Item>,
    /// The links, in the order of the definitions that use.
    pub links: Vec<Link>,
    /// How many files were left out, past [`crate::graph::MOST_FILES`].
    pub left_out: usize,
    /// For each definition, those of the links that lead to it.
    to: Vec<Vec<usize>>,
    /// The functions that give each type, where their language says it.
    givers: HashMap<usize, Vec<usize>>,
}

impl Code {
    fn new(files: Vec<PathBuf>, left_out: usize, joined: meaning::Joined) -> Code {
        let meaning::Joined {
            items,
            links,
            givers,
        } = joined;
        let mut to = vec![Vec::new(); items.len()];
        for (n, link) in links.iter().enumerate() {
            to[link.to].push(n);
        }
        Code {
            files,
            items,
            links,
            left_out,
            to,
            givers,
        }
    }

    /// Whether a definition is a test, or is written for the tests of its
    /// file.
    fn is_of_tests(&self, mut n: usize) -> bool {
        loop {
            let one = &self.items[n];
            if one.test || (one.kind == "mod" && one.name.starts_with("test")) {
                return true;
            }
            match one.within {
                Some(within) => n = within,
                None => return false,
            }
        }
    }

    /// The links to a definition: what uses it.
    pub fn users(&self, item: usize) -> impl Iterator<Item = &Link> {
        self.to
            .get(item)
            .into_iter()
            .flatten()
            .map(|n| &self.links[*n])
    }

    /// The links from a definition: what it uses.
    pub fn uses(&self, item: usize) -> &[Link] {
        let start = self.links.partition_point(|l| l.from < item);
        let end = self.links.partition_point(|l| l.from <= item);
        &self.links[start..end]
    }

    /// The definition a line of a file is in, from 1; none outside of them.
    pub fn at(&self, file: &Path, line: usize) -> Option<usize> {
        let file = self.files.iter().position(|f| f == file)?;
        let start = self.items.partition_point(|i| i.file < file);
        let here = self.items[start..].iter().take_while(|i| i.file == file);
        let holds = |(_, i): &(usize, &Item)| (i.line..=i.end).contains(&line);
        let inner = here.enumerate().skip(1).filter(holds);
        // The one that starts last is the innermost.
        inner.last().map(|(n, _)| start + n)
    }

    /// The definition of this full name in a file, the nearest to a line when
    /// it has several.
    pub fn named_in(&self, file: &Path, name: &str, line: usize) -> Option<usize> {
        let file = self.files.iter().position(|f| f == file)?;
        let is = |i: &&(usize, &Item)| i.1.file == file && i.1.full_name() == name;
        let all: Vec<(usize, &Item)> = self.items.iter().enumerate().collect();
        let nearest = all
            .iter()
            .filter(is)
            .min_by_key(|(_, i)| i.line.abs_diff(line));
        nearest.map(|(n, _)| *n)
    }

    /// All that uses a definition, by one link or by several, the nearest
    /// first: through sure links alone when there is such a way.
    pub fn reach(&self, item: usize) -> Vec<Reached> {
        self.reach_from(item..item + 1)
    }

    /// All that uses one of several definitions, those left out.
    fn reach_from(&self, items: std::ops::Range<usize>) -> Vec<Reached> {
        let mut found: BTreeMap<usize, Reached> = BTreeMap::new();
        for only_sure in [true, false] {
            let mut next: VecDeque<(usize, usize)> = items.clone().map(|i| (i, 0)).collect();
            let mut seen = vec![false; self.items.len()];
            seen[items.clone()].fill(true);
            while let Some((at, steps)) = next.pop_front() {
                for link in self.users(at).filter(|l| l.sure || !only_sure) {
                    if std::mem::replace(&mut seen[link.from], true) {
                        continue;
                    }
                    let steps = steps + 1;
                    found.entry(link.from).or_insert(Reached {
                        item: link.from,
                        steps,
                        sure: only_sure,
                    });
                    next.push_back((link.from, steps));
                }
            }
        }
        let mut found: Vec<Reached> = found.into_values().collect();
        found.sort_by_key(|r| (!r.sure, r.steps, r.item));
        found
    }

    /// The tests that try a definition, itself or through what uses it, the
    /// nearest first.
    pub fn tests_of(&self, item: usize) -> Vec<Reached> {
        let mut found = self.reach(item);
        found.retain(|r| self.items[r.item].test);
        found
    }

    /// The tests that try something of a file, its own included, the nearest
    /// first.
    pub fn tests_of_file(&self, file: &Path) -> Vec<Reached> {
        let Some(file) = self.files.iter().position(|f| f == file) else {
            return Vec::new();
        };
        let start = self.items.partition_point(|i| i.file < file);
        let end = self.items.partition_point(|i| i.file <= file);
        // Those written in it first: nothing uses them.
        let own = (start..end).map(|item| Reached {
            item,
            steps: 1,
            sure: true,
        });
        let mut found: Vec<Reached> = own.chain(self.reach_from(start..end)).collect();
        found.retain(|r| self.items[r.item].test);
        found
    }
}

/// The definition a line is in, from 1, in the text of a file as it is being
/// written: its full name, and its first line. None outside of them.
pub fn written_at(rel: &Path, text: &str, line: usize) -> Option<(String, usize)> {
    let items = read::written(rel, text);
    let inside = |i: &&Item| i.kind != "file" && (i.line..=i.end).contains(&line);
    let found = items.iter().rfind(inside)?;
    Some((found.full_name(), found.line))
}

/// The definition of this name in the text of a file, when only one has it:
/// its full name, and its first line.
pub fn written_as(rel: &Path, text: &str, name: &str) -> Option<(String, usize)> {
    let last = |name: &str| name.rsplit(['.', ':']).next().unwrap_or(name).to_owned();
    let wanted = last(name);
    let items = read::written(rel, text);
    let mut found = (items.iter())
        .filter(|i| i.kind != "file")
        .map(|i| (i.full_name(), i.line))
        .filter(|(full, _)| last(full) == wanted);
    let only = found.next()?;
    found.next().is_none().then_some(only)
}

/// Reads the project in `root`. Blocks: run it on a thread.
pub fn build(root: &Path, exclude: &Exclude, cancel: &AtomicBool) -> Code {
    of_graph(
        root,
        &crate::graph::build(root, exclude, cancel),
        exclude,
        cancel,
    )
}

/// The same, with the graph of its files already read.
pub fn of_graph(root: &Path, graph: &Graph, exclude: &Exclude, cancel: &AtomicBool) -> Code {
    let mut files = files(root, graph, exclude, cancel);
    let more = files.len().saturating_sub(crate::graph::MOST_FILES);
    files.truncate(crate::graph::MOST_FILES);
    let numbers: Vec<usize> = (0..files.len()).collect();
    let read = several(&numbers, cancel, |n| {
        Some((*n, read::file(root, &files[*n])))
    });
    let texts: Vec<read::Text> = in_order(files.len(), read);
    let known = read::names(&texts);
    let words = several(&numbers, cancel, |n| {
        Some((*n, read::words(&files[*n], &texts[*n], &known)))
    });
    let words: Vec<read::Words> = in_order(files.len(), words);
    drop(texts);
    if cancel.load(Ordering::Relaxed) {
        return Code::default();
    }
    let joined = meaning::join(
        &files,
        words,
        graph,
        crate::graph::crate_roots(root),
        cancel,
    );
    // Those the graph left out are not in the list.
    Code::new(files, graph.left_out + more, joined)
}

/// The files of the graph, and those of the languages it does not follow
/// from one file to another, sorted.
fn files(root: &Path, graph: &Graph, exclude: &Exclude, cancel: &AtomicBool) -> Vec<PathBuf> {
    let mut files = vyron_filesystem::project::list_files(root, exclude, cancel).0;
    let followed: HashSet<&Path> = graph.nodes.iter().map(|n| n.file.as_path()).collect();
    files.retain(|f| {
        let path = f.to_string_lossy();
        let read = crate::symbols::knows(&path) && !vyron_filesystem::is_private(&path);
        read && (followed.contains(f.as_path()) || !crate::graph::is_followed(f))
    });
    files
}

/// What was made of each number, at its place; nothing for those missing.
fn in_order<T: Default>(count: usize, made: Vec<(usize, T)>) -> Vec<T> {
    let mut out = Vec::new();
    out.resize_with(count, T::default);
    for (n, one) in made {
        out[n] = one;
    }
    out
}

#[cfg(test)]
mod tests;
