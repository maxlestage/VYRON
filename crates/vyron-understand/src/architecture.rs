//! The architecture of a project: its parts (the crates of a Rust workspace,
//! else its folders), which uses which, what would make it simpler, and what
//! a change would give. Everything comes from the links of [`Graph`]:
//! nothing is guessed by a model, and the tests are left out.

use crate::aside::Aside;
use crate::graph::{self, Graph};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use vyron_filesystem::Exclude;
use vyron_git::Repo;
use vyron_security::secrets::is_test_path;

/// A file of the architecture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// Relative to the root.
    pub path: PathBuf,
    /// Its part, in [`Architecture::parts`].
    pub part: usize,
}

/// The parts of a project, and the links between its files.
#[derive(Debug, Clone, Default)]
pub struct Architecture {
    /// The folder of each part, relative to the root.
    pub parts: Vec<PathBuf>,
    /// The files of code that are no tests.
    pub files: Vec<File>,
    /// `(a, b)`: the file `a` uses the file `b`. Each once.
    pub links: Vec<(usize, usize)>,
}

/// What an architecture is worth, in numbers: fewer is simpler.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Measures {
    /// How many parts it has.
    pub parts: usize,
    /// How many pairs of parts are linked, each way counted.
    pub links: usize,
    /// How many groups of parts use each other in a circle.
    pub circles: usize,
    /// The files a change reaches, from near or far, on average: thousandths
    /// of all the files.
    pub reach: usize,
}

/// A change that would make it simpler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A part stops using another: the circle they are in is opened.
    Cut {
        /// The part that uses.
        from: usize,
        /// The part used.
        to: usize,
        /// The parts of the circle.
        circle: Vec<usize>,
        /// The links between files to take away.
        links: Vec<(usize, usize)>,
    },
    /// Files go to the only part that uses them, which then no longer uses
    /// the part they leave.
    Move {
        /// The part they leave.
        from: usize,
        /// Their new part.
        to: usize,
        /// The files.
        files: Vec<usize>,
        /// The links between files that say so: who uses, then one of them.
        links: Vec<(usize, usize)>,
    },
}

/// What differs between two architectures, by the folders of their parts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Difference {
    /// The parts that came.
    pub parts_new: Vec<PathBuf>,
    /// The parts that went.
    pub parts_gone: Vec<PathBuf>,
    /// The links between parts that came: the one that uses, then the one
    /// used.
    pub links_new: Vec<(PathBuf, PathBuf)>,
    /// The links between parts that went.
    pub links_gone: Vec<(PathBuf, PathBuf)>,
}

impl Difference {
    /// Whether both are the same.
    pub fn is_empty(&self) -> bool {
        *self == Difference::default()
    }
}

/// The names of the files that stand for their folder: never moved.
const ENTRANCES: &[&str] = &["lib", "main", "mod", "index", "__init__", "__main__"];

/// The extensions whose links inside a folder are all seen. Not Go, whose
/// files of a package use each other without a word, nor C, whose headers
/// are often in a folder of their own; nor Rust, where what a crate offers
/// may well serve one other only.
const SEEN_INSIDE: &[&str] = &[
    "js", "jsx", "ts", "tsx", "mjs", "cjs", "vue", "svelte", "py", "ry",
];

/// A link between two parts, with how many links between files it stands for.
type Weighed = ((usize, usize), usize);

/// Whether one can go from a part to another by these links.
fn leads(next: &[BTreeSet<usize>], from: usize, to: usize) -> bool {
    let mut seen = vec![false; next.len()];
    let mut left = vec![from];
    while let Some(part) = left.pop() {
        if part == to {
            return true;
        }
        if !std::mem::replace(&mut seen[part], true) {
            left.extend(next[part].iter().filter(|&&one| !seen[one]));
        }
    }
    false
}

impl Architecture {
    /// The architecture of the files of a graph.
    pub fn of(graph: &Graph) -> Architecture {
        let one_crate = one_crate(graph);
        let mut parts: Vec<PathBuf> = Vec::new();
        let mut known: HashMap<PathBuf, usize> = HashMap::new();
        let mut files = Vec::new();
        let mut place = vec![None; graph.nodes.len()];
        for (n, node) in graph.nodes.iter().enumerate() {
            if is_aside(&node.file) {
                continue;
            }
            let folder = part_of(&node.file, one_crate);
            let part = *known.entry(folder.clone()).or_insert_with(|| {
                parts.push(folder);
                parts.len() - 1
            });
            place[n] = Some(files.len());
            files.push(File {
                path: node.file.clone(),
                part,
            });
        }
        let links = graph.edges.iter();
        let links = links.filter_map(|&(a, b)| Some((place[a]?, place[b]?)));
        Architecture {
            parts,
            files,
            links: links.collect(),
        }
    }

    /// The links between parts, each with those between their files.
    pub fn between(&self) -> BTreeMap<(usize, usize), Vec<(usize, usize)>> {
        let mut between: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for &(a, b) in &self.links {
            let (from, to) = (self.files[a].part, self.files[b].part);
            if from != to {
                between.entry((from, to)).or_default().push((a, b));
            }
        }
        between
    }

    /// The groups of parts that use each other in a circle.
    pub fn circles(&self) -> Vec<Vec<usize>> {
        self.circles_of(&self.between())
    }

    /// The circles of parts linked so. A folder and one inside it are no
    /// circle: the second is a detail of the first.
    fn circles_of<T>(&self, between: &BTreeMap<(usize, usize), T>) -> Vec<Vec<usize>> {
        let links = between.keys().copied();
        let links: Vec<_> = links.filter(|&(a, b)| !self.is_detail(a, b)).collect();
        let groups = crate::graph::tarjan(self.parts.len(), &links).into_iter();
        let mut circles: Vec<Vec<usize>> = groups.filter(|group| group.len() > 1).collect();
        circles.sort();
        circles
    }

    /// Whether one of these parts is in the other, that is not the root.
    fn is_detail(&self, a: usize, b: usize) -> bool {
        let (a, b) = (&self.parts[a], &self.parts[b]);
        let holds = |out: &Path, inside: &Path| out != Path::new("") && inside.starts_with(out);
        holds(a, b) || holds(b, a)
    }

    /// What it is worth.
    pub fn measures(&self) -> Measures {
        let between = self.between();
        let lived: BTreeSet<usize> = self.files.iter().map(|file| file.part).collect();
        Measures {
            parts: lived.len(),
            links: between.len(),
            circles: self.circles_of(&between).len(),
            reach: self.reach(),
        }
    }

    /// The share of the files a change reaches on average, in thousandths.
    fn reach(&self) -> usize {
        let count = self.files.len();
        if count < 2 {
            return 0;
        }
        let mut users: Vec<Vec<usize>> = vec![Vec::new(); count];
        for &(a, b) in &self.links {
            users[b].push(a);
        }
        // Who was seen last from where: nothing to empty between two files.
        let mut seen = vec![usize::MAX; count];
        let mut reached = 0;
        for start in 0..count {
            let mut left = vec![start];
            seen[start] = start;
            while let Some(file) = left.pop() {
                for &user in &users[file] {
                    if seen[user] != start {
                        seen[user] = start;
                        reached += 1;
                        left.push(user);
                    }
                }
            }
        }
        reached * 1000 / (count * (count - 1))
    }

    /// The same project once these changes are made.
    pub fn with<'a>(&self, changes: impl IntoIterator<Item = &'a Change>) -> Architecture {
        let mut after = self.clone();
        for change in changes {
            match change {
                Change::Cut { links, .. } => after.links.retain(|link| !links.contains(link)),
                Change::Move { files, to, .. } => {
                    for &file in files {
                        after.files[file].part = *to;
                    }
                }
            }
        }
        after
    }

    /// What would make it simpler, all together: the files to move first,
    /// as this may open a circle too, then the links to cut. Each one lowers
    /// a number of [`Architecture::measures`], a move even alone.
    pub fn changes(&self) -> Vec<Change> {
        // How many links between parts, and how many circles.
        let weigh = |one: &Architecture| {
            let between = one.between();
            (between.len(), one.circles_of(&between).len())
        };
        let is_simpler =
            |before: (usize, usize), then: (usize, usize)| then.0 < before.0 && then.1 <= before.1;
        let now = weigh(self);
        let mut all = Vec::new();
        let (mut after, mut weight) = (self.clone(), now);
        for change in self.moves() {
            if !is_simpler(now, weigh(&self.with([&change]))) {
                continue;
            }
            let then = after.with([&change]);
            let lighter = weigh(&then);
            if is_simpler(weight, lighter) {
                all.push(change);
                (after, weight) = (then, lighter);
            }
        }
        all.extend(after.cuts());
        all
    }

    /// For each circle, the thinnest links that open it.
    fn cuts(&self) -> Vec<Change> {
        let between = self.between();
        // The links that can make a circle, with how many files each has.
        let linked = between.iter().map(|(&link, links)| (link, links.len()));
        let linked: Vec<_> = linked
            .filter(|((a, b), _)| !self.is_detail(*a, *b))
            .collect();
        let mut place = vec![usize::MAX; self.parts.len()];
        // Each circle, with its links: opening one says nothing of the others.
        let mut inside = |circle: &[usize], links: &[Weighed]| {
            for (n, &part) in circle.iter().enumerate() {
                place[part] = n;
            }
            let own = |part: usize| circle.get(place[part]) == Some(&part);
            let links = links.iter().filter(|((a, b), _)| own(*a) && own(*b));
            let links: Vec<Weighed> = links.copied().collect();
            let near = links.iter().map(|((a, b), _)| (place[*a], place[*b]));
            let groups = crate::graph::tarjan(circle.len(), &near.collect::<Vec<_>>());
            let named = |group: Vec<usize>| group.into_iter().map(|n| circle[n]).collect();
            let groups = groups.into_iter().filter(|group| group.len() > 1);
            (groups.map(named).collect::<Vec<Vec<usize>>>(), links)
        };
        let whole: Vec<usize> = (0..self.parts.len()).collect();
        let (circles, links) = inside(&whole, &linked);
        let links = Rc::new(links);
        let mut left: BTreeMap<Vec<usize>, Rc<Vec<Weighed>>> = circles
            .into_iter()
            .map(|one| (one, links.clone()))
            .collect();
        let mut cut: Vec<((usize, usize), Vec<usize>)> = Vec::new();
        while let Some((circle, links)) = left.pop_first() {
            let (_, mut links) = inside(&circle, &links);
            let Some(thinnest) = (0..links.len()).min_by_key(|&n| links[n].1) else {
                continue;
            };
            cut.push((links.remove(thinnest).0, circle.clone()));
            let (circles, links) = inside(&circle, &links);
            let links = Rc::new(links);
            left.extend(circles.into_iter().map(|one| (one, links.clone())));
        }
        // One taken away early may be of no use once the others are.
        let mut next: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); self.parts.len()];
        for &((a, b), _) in &linked {
            next[a].insert(b);
        }
        for ((a, b), _) in &cut {
            next[*a].remove(b);
        }
        let mut kept: Vec<((usize, usize), Vec<usize>)> = Vec::new();
        for ((from, to), circle) in cut.into_iter().rev() {
            if leads(&next, to, from) {
                kept.push(((from, to), circle));
            } else {
                next[from].insert(to);
            }
        }
        kept.reverse();
        let change = |((from, to), circle)| Change::Cut {
            from,
            to,
            circle,
            links: between[&(from, to)].clone(),
        };
        kept.into_iter().map(change).collect()
    }

    /// The files that only another part uses, and that use nothing at home,
    /// when they are all this part uses there.
    fn moves(&self) -> Vec<Change> {
        let is_home = |a: usize, b: usize| self.files[a].part == self.files[b].part;
        let mut used_by: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); self.files.len()];
        let mut at_home = vec![false; self.files.len()];
        for &(a, b) in &self.links {
            used_by[b].insert(self.files[a].part);
            at_home[a] |= is_home(a, b);
            at_home[b] |= is_home(a, b);
        }
        let mut count = vec![0; self.parts.len()];
        for file in &self.files {
            count[file.part] += 1;
        }
        let may_go = |n: usize| {
            let path = &self.files[n].path;
            let extension = path.extension().and_then(|e| e.to_str());
            let seen = extension.is_some_and(|e| SEEN_INSIDE.contains(&e));
            seen && !at_home[n] && used_by[n].len() == 1 && !is_entrance(path)
        };
        let mut moves = Vec::new();
        for ((to, from), links) in self.between() {
            let files: BTreeSet<usize> = links.iter().map(|&(_, used)| used).collect();
            // A folder made for another one stays as it is.
            if files.len() * 3 <= count[from] && files.iter().all(|&n| may_go(n)) {
                moves.push(Change::Move {
                    from,
                    to,
                    files: files.into_iter().collect(),
                    links,
                });
            }
        }
        moves
    }

    /// What came and what went since `before`.
    pub fn since(&self, before: &Architecture) -> Difference {
        let named = |one: &Architecture| {
            let lived: BTreeSet<usize> = one.files.iter().map(|file| file.part).collect();
            let parts = lived.into_iter().map(|part| one.parts[part].clone());
            let links = one.between().into_keys();
            let links = links.map(|(a, b)| (one.parts[a].clone(), one.parts[b].clone()));
            (
                parts.collect::<BTreeSet<_>>(),
                links.collect::<BTreeSet<_>>(),
            )
        };
        let ((parts, links), (old_parts, old_links)) = (named(self), named(before));
        Difference {
            parts_new: parts.difference(&old_parts).cloned().collect(),
            parts_gone: old_parts.difference(&parts).cloned().collect(),
            links_new: links.difference(&old_links).cloned().collect(),
            links_gone: old_links.difference(&links).cloned().collect(),
        }
    }
}

/// A state of the project that Git keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Version {
    /// The last commit: what is not in it yet makes the difference.
    LastCommit,
    /// What this tag names.
    Tag(String),
    /// The end of this branch: `main`, or `origin/main`.
    Branch(String),
}

/// The most tags, and the most branches, that are offered.
const MOST_VERSIONS: usize = 30;

impl Version {
    /// Those of a repository: its tags, the newest first, then its other
    /// branches.
    pub fn all(repo: &Repo) -> Vec<Version> {
        if repo.head().is_none() {
            return Vec::new();
        }
        let tags = repo.tags().into_iter().take(MOST_VERSIONS);
        let branches = repo.branches().unwrap_or_default().into_iter();
        let branches = branches.filter(|one| !one.current).take(MOST_VERSIONS);
        let mut all = vec![Version::LastCommit];
        all.extend(tags.map(Version::Tag));
        all.extend(branches.map(|one| Version::Branch(one.name)));
        all
    }

    /// The commit it is.
    fn commit(&self, repo: &Repo) -> Option<String> {
        let named = |name: String| {
            let name = format!("{name}^{{commit}}");
            let said = repo.output(&["rev-parse", "--verify", "--quiet", &name]);
            let commit = String::from_utf8_lossy(&said.ok()?).trim().to_owned();
            (!commit.is_empty()).then_some(commit)
        };
        match self {
            Version::LastCommit => named("HEAD".to_owned()),
            Version::Tag(name) => repo.commit_of_tag(name),
            Version::Branch(name) => named(format!("refs/heads/{name}"))
                .or_else(|| named(format!("refs/remotes/{name}"))),
        }
    }

    /// The architecture of the project in `root` as it was then: its files
    /// are written in a folder aside, read, and removed. Or what Git says.
    /// Blocks: run it on a thread.
    pub fn read(
        &self,
        repo: &Repo,
        root: &Path,
        exclude: &Exclude,
        stop: &AtomicBool,
    ) -> Result<Architecture, String> {
        let commit = self.commit(repo).unwrap_or_default();
        Aside::sweep("architecture");
        let aside = Aside::new("architecture").map_err(|e| e.to_string())?;
        // Under its own name: this is how it is told in what Git says.
        let name = repo.root().file_name().unwrap_or("project".as_ref());
        let there = aside.folder().join(name);
        repo.copy_at(&commit, &there).map_err(|e| e.to_string())?;
        // The project may be a folder of its repository.
        let there = there.join(repo.relative(root).unwrap_or_default());
        Ok(Architecture::of(&graph::build(&there, exclude, stop)))
    }
}

/// Whether a file is not part of what the project is made of: a test, an
/// example, a measure, or what prepares a construction.
pub(crate) fn is_aside(file: &Path) -> bool {
    let folder = |name: &str| matches!(name, "examples" | "benches" | "example" | "bench");
    let parents = file.parent().into_iter().flat_map(Path::components);
    is_test_path(file)
        || file.file_name().is_some_and(|name| name == "build.rs")
        || parents
            .into_iter()
            .any(|one| one.as_os_str().to_str().is_some_and(folder))
}

/// Whether a file stands for its folder.
fn is_entrance(file: &Path) -> bool {
    let stem = file.file_stem().and_then(|stem| stem.to_str());
    stem.is_some_and(|stem| ENTRANCES.contains(&stem))
}

/// The folder of the crate of a Rust file: the one its `src` is in.
fn crate_of(file: &Path) -> Option<&Path> {
    let source = file.ancestors().skip(1);
    let mut source = source.filter(|one| one.file_name().is_some_and(|name| name == "src"));
    source.next().and_then(Path::parent)
}

/// Whether the Rust of the project is one crate only.
fn one_crate(graph: &Graph) -> bool {
    let rust = graph.nodes.iter().map(|node| node.file.as_path());
    let rust = rust.filter(|file| file.extension().is_some_and(|e| e == "rs") && !is_aside(file));
    let crates: BTreeSet<_> = rust.map(crate_of).collect();
    crates.len() < 2
}

/// The part a file is of. In Rust, its crate; or, when there is one only,
/// the module of the crate it is in. Elsewhere, its folder.
fn part_of(file: &Path, one_crate: bool) -> PathBuf {
    let folder = file.parent().unwrap_or(Path::new(""));
    if file.extension().is_none_or(|e| e != "rs") {
        return folder.to_owned();
    }
    let Some(home) = crate_of(file) else {
        return folder.to_owned();
    };
    if !one_crate {
        return home.to_owned();
    }
    let source = home.join("src");
    match file
        .strip_prefix(&source)
        .map(|rest| rest.components().next())
    {
        Ok(Some(module)) if !is_entrance(Path::new(module.as_os_str())) => {
            source.join(Path::new(module.as_os_str()).with_extension(""))
        }
        _ => source,
    }
}

#[cfg(test)]
mod tests;
