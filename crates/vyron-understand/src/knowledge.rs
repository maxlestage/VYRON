//! The Knowledge Map: who knows which part of the code. Each line a person
//! added or removed in a file is knowledge of it, worth less as it gets
//! older; from that, the people who know each file, the files only one
//! person knows, the files nobody still around knows, and the bus factor
//! of the project.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use vyron_filesystem::exclude::Exclude;
use vyron_git::authorship::Contribution;

/// How long it takes knowledge to be worth half: a year.
pub const HALF_LIFE: f64 = 365.0 * 86_400.0;
/// A person who has not committed for that long is gone: six months.
pub const GONE_AFTER: i64 = 182 * 86_400;
/// The share of a file a person must know for it to be known.
pub const KNOWS: f64 = 0.25;
/// The share above which one person is the only one to know a file.
pub const ALONE: f64 = 0.8;
/// The most commits read.
pub const MOST_COMMITS: usize = 20_000;

/// A person who wrote code of the project.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Person {
    /// The name they last committed with.
    pub name: String,
    /// Their e-mail, which tells them apart.
    pub email: String,
    /// Their commits.
    pub commits: usize,
    /// When they last committed, in seconds.
    pub last: i64,
    /// The files they know best of all.
    pub owned: usize,
    /// Their share of the knowledge of the project, weighted by the lines
    /// of each file, from 0 to 1.
    pub share: f64,
}

/// A file and the people who know it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FileKnowledge {
    /// Relative to the root.
    pub file: PathBuf,
    /// Its lines.
    pub lines: usize,
    /// The people who know it (indexes in [`Knowledge::people`]) and
    /// their share of it, the largest first; empty when Git never saw it.
    pub shares: Vec<(usize, f64)>,
    /// When it last changed, in seconds.
    pub last: i64,
}

impl FileKnowledge {
    /// The person who knows it best.
    pub fn owner(&self) -> Option<usize> {
        self.shares.first().map(|s| s.0)
    }

    /// The share of the person who knows it best.
    pub fn top(&self) -> f64 {
        self.shares.first().map_or(0.0, |s| s.1)
    }

    /// The share of `person`.
    pub fn share_of(&self, person: usize) -> f64 {
        self.shares
            .iter()
            .find(|s| s.0 == person)
            .map_or(0.0, |s| s.1)
    }
}

/// What the Knowledge Map found.
#[derive(Debug, Clone, Default)]
pub struct Knowledge {
    /// The people, who knows the most first.
    pub people: Vec<Person>,
    /// The files of code, the biggest first.
    pub files: Vec<FileKnowledge>,
    /// Whether the project is in Git.
    pub in_git: bool,
    /// Git could not read the history: nobody is known, and that says nothing.
    pub no_history: bool,
    /// When it was read, in seconds.
    pub now: i64,
}

impl Knowledge {
    /// Whether `person` committed lately.
    pub fn active(&self, person: usize) -> bool {
        self.people
            .get(person)
            .is_some_and(|p| self.now - p.last < GONE_AFTER)
    }

    /// The people who committed lately.
    pub fn active_count(&self) -> usize {
        (0..self.people.len()).filter(|&p| self.active(p)).count()
    }

    /// The files with a history.
    fn known(&self) -> impl Iterator<Item = &FileKnowledge> {
        self.files.iter().filter(|f| !f.shares.is_empty())
    }

    /// The share of `file` known by people still around.
    pub fn kept(&self, file: &FileKnowledge) -> f64 {
        file.shares
            .iter()
            .filter(|s| self.active(s.0))
            .map(|s| s.1)
            .sum()
    }

    /// Whether the people who knew `file` are gone.
    pub fn lost(&self, file: &FileKnowledge) -> bool {
        !file.shares.is_empty() && self.kept(file) < KNOWS
    }

    /// The files only one person knows (and who is still around), the
    /// biggest first.
    pub fn islands(&self) -> Vec<&FileKnowledge> {
        self.known()
            .filter(|f| f.top() >= ALONE && !self.lost(f))
            .collect()
    }

    /// The files whose knowledge is gone with the people who left, the
    /// biggest first.
    pub fn gone(&self) -> Vec<&FileKnowledge> {
        self.known().filter(|f| self.lost(f)).collect()
    }

    /// The bus factor: how few people would have to leave for more than
    /// half of the files to be known by nobody (each file known by the
    /// people who hold at least [`KNOWS`] of it). Those who own the most
    /// files leave first; the people are given in that order.
    pub fn bus_factor(&self) -> (usize, Vec<usize>) {
        let files: Vec<&FileKnowledge> = self.known().collect();
        if files.is_empty() {
            return (0, Vec::new());
        }
        let knows = |f: &FileKnowledge, gone: &[usize]| {
            f.shares
                .iter()
                .any(|s| s.1 >= KNOWS && !gone.contains(&s.0))
        };
        let mut gone: Vec<usize> = Vec::new();
        loop {
            let unknown = files.iter().filter(|f| !knows(f, &gone)).count();
            if unknown * 2 > files.len() {
                return (gone.len(), gone);
            }
            // The one who knows the most files still known leaves next.
            let mut count: HashMap<usize, usize> = HashMap::new();
            for f in files.iter().filter(|f| knows(f, &gone)) {
                for s in f.shares.iter().filter(|s| s.1 >= KNOWS) {
                    if !gone.contains(&s.0) {
                        *count.entry(s.0).or_default() += 1;
                    }
                }
            }
            let Some((&next, _)) = count.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
            else {
                return (gone.len(), gone);
            };
            gone.push(next);
        }
    }

    /// The file at `rel`.
    pub fn file(&self, rel: &Path) -> Option<&FileKnowledge> {
        self.files.iter().find(|f| f.file == rel)
    }
}

/// What a line changed `age` seconds ago is still worth.
pub fn decay(age: i64) -> f64 {
    0.5_f64.powf(age.max(0) as f64 / HALF_LIFE)
}

/// Builds the map from the commits (paths relative to the repository),
/// the files of code (relative to the project), where the project is in
/// the repository (`prefix`), and the time now.
pub fn build<'a>(
    contributions: impl IntoIterator<Item = &'a Contribution>,
    files: Vec<(PathBuf, usize)>,
    prefix: &Path,
    now: i64,
) -> Knowledge {
    let mut people: Vec<Person> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    // File → person → weight, and when it last changed.
    let mut weights: HashMap<PathBuf, HashMap<usize, f64>> = HashMap::new();
    let mut last: HashMap<PathBuf, i64> = HashMap::new();
    let wanted: std::collections::HashSet<&Path> = files.iter().map(|f| f.0.as_path()).collect();
    for c in contributions {
        let key = if c.email.is_empty() {
            c.name.to_lowercase()
        } else {
            c.email.to_lowercase()
        };
        let p = *index.entry(key).or_insert_with(|| {
            people.push(Person {
                name: c.name.clone(),
                email: c.email.clone(),
                ..Person::default()
            });
            people.len() - 1
        });
        let person = &mut people[p];
        person.commits += 1;
        if c.when >= person.last {
            person.last = c.when;
            person.name = c.name.clone();
        }
        let worth = decay(now - c.when);
        for (path, added, removed) in &c.files {
            let Ok(rel) = path.strip_prefix(prefix) else {
                continue;
            };
            if !wanted.contains(rel) {
                continue;
            }
            let lines = (added + removed).max(1) as f64;
            *weights
                .entry(rel.to_path_buf())
                .or_default()
                .entry(p)
                .or_default() += lines * worth;
            let l = last.entry(rel.to_path_buf()).or_default();
            *l = (*l).max(c.when);
        }
    }
    let mut out: Vec<FileKnowledge> = files
        .into_iter()
        .map(|(file, lines)| {
            let mut shares: Vec<(usize, f64)> = Vec::new();
            if let Some(w) = weights.get(&file) {
                let total: f64 = w.values().sum();
                if total > 0.0 {
                    shares = w.iter().map(|(&p, &v)| (p, v / total)).collect();
                    shares.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
                }
            }
            let last = last.get(&file).copied().unwrap_or(0);
            FileKnowledge {
                file,
                lines,
                shares,
                last,
            }
        })
        .collect();
    out.sort_by(|a, b| b.lines.cmp(&a.lines).then(a.file.cmp(&b.file)));
    // What each person knows of the whole.
    let total: f64 = out
        .iter()
        .filter(|f| !f.shares.is_empty())
        .map(|f| f.lines as f64)
        .sum();
    for f in &out {
        if let Some(o) = f.owner() {
            people[o].owned += 1;
        }
        if total > 0.0 {
            for &(p, s) in &f.shares {
                people[p].share += s * f.lines as f64 / total;
            }
        }
    }
    // Who knows the most first; the indexes follow.
    let mut order: Vec<usize> = (0..people.len()).collect();
    order.sort_by(|&a, &b| {
        people[b]
            .share
            .total_cmp(&people[a].share)
            .then(people[b].commits.cmp(&people[a].commits))
            .then(a.cmp(&b))
    });
    let mut new_index = vec![0; people.len()];
    for (new, &old) in order.iter().enumerate() {
        new_index[old] = new;
    }
    let people: Vec<Person> = order.iter().map(|&i| people[i].clone()).collect();
    for f in &mut out {
        for s in &mut f.shares {
            s.0 = new_index[s.0];
        }
    }
    Knowledge {
        people,
        files: out,
        in_git: true,
        no_history: false,
        now,
    }
}

/// Reads the project in `root` and its history. Blocks.
pub fn scan(root: &Path, exclude: &Exclude, cancel: &AtomicBool) -> Knowledge {
    let (files, _) = vyron_filesystem::project::list_files(root, exclude, cancel);
    let files = crate::hotspots::code_files(files, root, cancel);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let Some(repo) = vyron_git::Repo::discover(root) else {
        let mut files: Vec<FileKnowledge> = files
            .into_iter()
            .map(|(file, lines)| FileKnowledge {
                file,
                lines,
                ..FileKnowledge::default()
            })
            .collect();
        files.sort_by(|a, b| b.lines.cmp(&a.lines).then(a.file.cmp(&b.file)));
        return Knowledge {
            files,
            now,
            ..Knowledge::default()
        };
    };
    let prefix = crate::inside(root, repo.root());
    let read = repo.contributions(MOST_COMMITS);
    let no_history = read.is_err();
    Knowledge {
        no_history,
        ..build(&read.unwrap_or_default(), files, &prefix, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;
    const NOW: i64 = 1_800_000_000;

    fn commit(name: &str, days_ago: i64, files: &[(&str, usize)]) -> Contribution {
        Contribution {
            name: name.into(),
            email: format!("{}@example.com", name.to_lowercase()),
            when: NOW - days_ago * DAY,
            files: files
                .iter()
                .map(|(f, n)| (PathBuf::from(f), *n, 0))
                .collect(),
        }
    }

    fn files(list: &[(&str, usize)]) -> Vec<(PathBuf, usize)> {
        list.iter().map(|(f, n)| (PathBuf::from(f), *n)).collect()
    }

    #[test]
    fn knowledge_fades_with_time() {
        assert_eq!(decay(0), 1.0);
        assert!((decay(365 * DAY) - 0.5).abs() < 1e-9);
        assert!((decay(730 * DAY) - 0.25).abs() < 1e-9);
        assert_eq!(decay(-5), 1.0);
    }

    #[test]
    fn tells_who_knows_each_file() {
        let history = [
            commit("Ada", 10, &[("src/core.rs", 300), ("src/ui.rs", 50)]),
            commit("Bob", 20, &[("src/ui.rs", 50)]),
            // A year ago, Bob's 100 lines are worth 50 today.
            commit("Bob", 365, &[("src/ui.rs", 100)]),
            commit("Eve", 400, &[("src/old.rs", 80)]),
            // Outside the project, and a file that is no more.
            commit("Ada", 5, &[("other/x.rs", 9), ("src/gone.rs", 9)]),
        ];
        let k = build(
            &history,
            files(&[
                ("core.rs", 300),
                ("ui.rs", 200),
                ("old.rs", 80),
                ("new.rs", 10),
            ]),
            Path::new("src"),
            NOW,
        );
        let names: Vec<&str> = k.people.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Ada", "Bob", "Eve"]);
        let ui = k.file(Path::new("ui.rs")).unwrap();
        // Bob: 50 + 50 = 100, Ada: 50.
        assert_eq!(ui.owner(), Some(1));
        assert!((ui.top() - 2.0 / 3.0).abs() < 1e-3, "{}", ui.top());
        assert!((ui.share_of(0) - 1.0 / 3.0).abs() < 1e-3);
        assert_eq!(ui.last, NOW - 10 * DAY);
        assert!(k.file(Path::new("new.rs")).unwrap().shares.is_empty());
        assert_eq!(k.people[1].commits, 2);
        assert_eq!(k.people[0].owned, 1);
        // Eve has been gone for more than six months: old.rs is lost.
        assert!(!k.active(2) && k.active(0));
        assert_eq!(k.active_count(), 2);
        let gone: Vec<&Path> = k.gone().iter().map(|f| f.file.as_path()).collect();
        assert_eq!(gone, [Path::new("old.rs")]);
        // core.rs: Ada alone.
        let islands: Vec<&Path> = k.islands().iter().map(|f| f.file.as_path()).collect();
        assert_eq!(islands, [Path::new("core.rs")]);
        let total: f64 = k.people.iter().map(|p| p.share).sum();
        assert!((total - 1.0).abs() < 1e-9);
    }

    #[test]
    fn counts_the_bus_factor() {
        // Ada knows everything: if she leaves, nobody knows anything.
        let alone = build(
            &[commit(
                "Ada",
                1,
                &[("a.rs", 10), ("b.rs", 10), ("c.rs", 10)],
            )],
            files(&[("a.rs", 10), ("b.rs", 10), ("c.rs", 10)]),
            Path::new(""),
            NOW,
        );
        assert_eq!(alone.bus_factor(), (1, vec![0]));
        // Each file known by two of three people: two can leave, and a
        // third of the files is still known.
        let shared = build(
            &[
                commit("Ada", 1, &[("a.rs", 10), ("b.rs", 10)]),
                commit("Bob", 1, &[("b.rs", 10), ("c.rs", 10)]),
                commit("Cy", 1, &[("c.rs", 10), ("a.rs", 10)]),
            ],
            files(&[("a.rs", 10), ("b.rs", 10), ("c.rs", 10)]),
            Path::new(""),
            NOW,
        );
        assert_eq!(shared.bus_factor().0, 3);
        assert_eq!(Knowledge::default().bus_factor().0, 0);
    }
}
