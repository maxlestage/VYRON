//! Which project a folder is: what VYRON keeps of a project is found again
//! once its folder was moved or renamed, and two copies do not mix.
//!
//! The register, `projects.json`, says for each project its identity
//! ([`ProjectId`]), where its folder is, and the mark the disk gave to that
//! folder (see [`mark`]). Nothing is written in the project, and nothing read
//! there gives it an identity: a project can be hostile. What it holds can
//! only refuse a question the person would be asked.
//!
//! An identity finds what is kept, to be shown. It is not a trust, which is
//! asked again wherever the folder goes.
//!
//! All of this waits for the disk, and for the other windows: it is called on
//! a thread, and [`Known`] says to the window when it is done.

mod keep;
mod mark;
mod twins;

use mark::{Disk, Look, Mark, Where};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use vyron_core::safe_file::{self, Found, Held, How, Parsed};

pub use vyron_platform_core::ProjectId;

/// The name of the register, beside the state.
pub const REGISTER: &str = "projects.json";

const VERSION: u32 = 1;
/// The register says where the projects of the person are. Both copies are
/// the same: a project forgotten would lose what is kept of it.
const HOW: How = How {
    private: true,
    previous: true,
};
/// How long another window is waited for: it can be copying what an older
/// VYRON kept.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long the register is left to who waits for it, between two projects
/// that nobody waits for.
const TURN: Duration = Duration::from_millis(50);

/// A project, as the register knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// Its identity.
    pub id: ProjectId,
    /// Since when its folder is where it is, in milliseconds since 1970; 0
    /// when VYRON knew nobody there before.
    pub since: i64,
    /// Where its folder was before, the oldest first.
    pub former: Vec<Former>,
    /// What an older VYRON kept of it, under names made from its path.
    older: Vec<PathBuf>,
    /// The mark of its folder when it was looked at.
    mark: Mark,
}

impl Project {
    /// One that never moved, and that no older VYRON knew.
    pub fn new(id: ProjectId) -> Project {
        Project {
            id,
            since: 0,
            former: Vec::new(),
            older: Vec::new(),
            mark: Mark::default(),
        }
    }

    /// Whether its folder is still the one at this path, that another one can
    /// have taken under an open window. It looks at the disk: on a thread.
    pub fn is_still_in(&self, folder: &Path) -> bool {
        // With none there, nothing took its place.
        let there = mark::RealDisk.look(folder);
        there.is_none_or(|there| self.mark.could_be(&there.mark, &mark::RealDisk))
    }

    /// The file, in `dir`, that keeps something of the project.
    pub fn file(&self, dir: &Path, ending: &str) -> PathBuf {
        dir.join(format!("{}{ending}", self.id))
    }

    /// The files an older VYRON left in `dir` about it: what is forgotten is
    /// forgotten there too, or it would come back.
    pub fn older(&self, dir: &Path) -> Vec<PathBuf> {
        let in_it = self.older.iter().filter(|f| f.parent() == Some(dir));
        in_it.cloned().collect()
    }
}

/// A folder where the project was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Former {
    #[serde(flatten)]
    path: Written,
    /// From when, in milliseconds since 1970; 0 when VYRON knew nobody there
    /// before.
    pub since: i64,
    /// Until when: another project may be there since.
    pub until: i64,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

impl Former {
    /// A folder where a project was between two moments.
    pub fn of(folder: &Path, since: i64, until: i64) -> Former {
        Former {
            path: Written::of(folder),
            since,
            until,
            rest: Map::new(),
        }
    }

    /// The folder.
    pub fn folder(&self) -> PathBuf {
        self.path.read()
    }
}

/// A path as text, and its bytes when the text does not say it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Written {
    path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    raw: Option<String>,
}

impl Written {
    fn of(path: &Path) -> Written {
        Written {
            path: path.to_string_lossy().into_owned(),
            raw: path
                .to_str()
                .map_or_else(|| crate::copies::raw_of(path), |_| None),
        }
    }

    fn read(&self) -> PathBuf {
        crate::copies::read_path(&self.path, self.raw.as_deref())
    }
}

/// Where the folder of a project is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Place {
    #[serde(flatten)]
    path: Written,
    /// See [`Former::since`].
    since: i64,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

/// What another name kept, taken over by this project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Source {
    /// The number of a path, that an older VYRON named its files after; or
    /// the identity of a project the person said is this one.
    name: String,
    /// The files taken, by what they keep, as they were then.
    #[serde(default)]
    taken: BTreeMap<String, keep::Stamp>,
    /// The project left that path: what is added there now may be about
    /// another one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    left: bool,
    /// All it had was taken, once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    done: bool,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

impl Source {
    fn named(name: String) -> Source {
        Source {
            name,
            taken: BTreeMap::new(),
            left: false,
            done: false,
            rest: Map::new(),
        }
    }
}

/// A project of the register.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Record {
    id: ProjectId,
    /// None once another project is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    place: Option<Place>,
    #[serde(flatten)]
    mark: Mark,
    /// The folders near it made at the same moment, where nothing else tells
    /// them from it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    twins: Vec<Written>,
    /// Of an online project: the folder is VYRON's own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    online: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    former: Vec<Former>,
    /// The first and the last commit seen checked out there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    commits: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    from: Vec<Source>,
    /// When it was last opened, in milliseconds since 1970.
    #[serde(default)]
    seen: i64,
    /// Nothing is to be asked any more about where it comes from.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    settled: bool,
    /// The person said another record is what became of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    followed: bool,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

impl Record {
    fn new(id: ProjectId) -> Record {
        Record {
            id,
            place: None,
            mark: Mark::default(),
            twins: Vec::new(),
            online: false,
            former: Vec::new(),
            commits: Vec::new(),
            from: Vec::new(),
            seen: 0,
            settled: false,
            followed: false,
            rest: Map::new(),
        }
    }

    fn folder(&self) -> Option<PathBuf> {
        Some(self.place.as_ref()?.path.read())
    }

    fn is_at(&self, folder: &Path) -> bool {
        self.folder().is_some_and(|f| f == folder)
    }

    fn was_at(&self, folder: &Path) -> bool {
        self.is_at(folder) || self.former.iter().any(|f| f.folder() == folder)
    }

    /// The last folder known.
    fn last(&self) -> Option<PathBuf> {
        self.folder().or_else(|| Some(self.former.last()?.folder()))
    }

    /// Its folder is no longer there, since `until` at the latest.
    fn leaves(&mut self, until: i64) {
        if let Some(place) = self.place.take() {
            self.was_in(Former {
                path: place.path,
                since: place.since,
                until: until.max(place.since),
                rest: place.rest,
            });
            for source in &mut self.from {
                source.left = true;
            }
        }
    }

    /// Notes a folder where it was, the last one until now.
    fn was_in(&mut self, mut new: Former) {
        // The same one without a break: it is one period.
        let follows =
            |f: &Former| f.path == new.path && f.since <= new.until + 1 && new.since <= f.until + 1;
        if let Some(at) = self.former.iter().position(follows) {
            let known = self.former.remove(at);
            new.since = new.since.min(known.since);
            new.until = new.until.max(known.until);
            new.rest.extend(known.rest);
        }
        self.former.push(new);
        // Back and forth between two folders: the oldest periods go, but each
        // folder is still known. Two periods are never made one: another
        // project may have been there between them.
        const MANY: usize = 20;
        if self.former.len() > MANY {
            let again = |(at, f): (usize, &Former)| {
                self.former[at + 1..]
                    .iter()
                    .any(|later| later.path == f.path)
            };
            if let Some(at) = self.former.iter().enumerate().position(again) {
                self.former.remove(at);
            }
        }
    }
}

/// A line of the register: one that is not understood stays as it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum Line {
    Known(Box<Record>),
    Other(Value),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Projects {
    version: u32,
    projects: Vec<Line>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

impl Projects {
    fn records(&self) -> impl Iterator<Item = &Record> {
        self.projects.iter().filter_map(|line| match line {
            Line::Known(record) => Some(&**record),
            Line::Other(_) => None,
        })
    }

    fn records_mut(&mut self) -> impl Iterator<Item = &mut Record> {
        self.projects.iter_mut().filter_map(|line| match line {
            Line::Known(record) => Some(&mut **record),
            Line::Other(_) => None,
        })
    }

    fn of(&self, id: ProjectId) -> Option<&Record> {
        self.records().find(|r| r.id == id)
    }

    fn of_mut(&mut self, id: ProjectId) -> Option<&mut Record> {
        self.records_mut().find(|r| r.id == id)
    }
}

/// What Git says of a folder, asked only of one that is trusted.
#[derive(Clone, Copy)]
pub struct Git {
    /// The commit checked out.
    pub head: fn(&Path) -> Option<String>,
    /// Whether it has this commit. The network is not asked.
    pub has: fn(&Path, &str) -> bool,
}

/// The folder whose project is asked for.
#[derive(Clone)]
pub struct Asked {
    /// The folder, as the disk names it.
    pub folder: PathBuf,
    /// Its identity, for an online project.
    pub online: Option<ProjectId>,
    /// The project it starts from, when nothing is known of it: the branch
    /// an online project was on before it was published to another.
    pub from: Option<ProjectId>,
    /// None while the folder is not trusted.
    pub git: Option<Git>,
}

impl Asked {
    /// A folder of this computer, that nobody trusts yet.
    pub fn of(folder: &Path) -> Asked {
        Asked {
            folder: folder.to_path_buf(),
            online: None,
            from: None,
            git: None,
        }
    }
}

/// Something only the person can say: whether this folder is the project
/// another one was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// The project of the folder.
    pub id: ProjectId,
    /// The one that is no longer there.
    pub old: ProjectId,
    /// Where it was.
    pub path: PathBuf,
}

/// Why nothing is kept of a project this time, or what was lost.
#[derive(Debug)]
pub enum Trouble {
    /// A newer VYRON wrote the register: it is left as it is.
    Newer(PathBuf),
    /// It was damaged, and is now there: every project is a new one.
    Lost(PathBuf),
    /// It could not be read or written.
    Disk(io::Error),
}

/// What is known of a folder.
#[derive(Debug, Default)]
pub struct Answer {
    /// Its project; none when nothing can be kept of it this time.
    pub project: Option<Arc<Project>>,
    /// What to ask the person.
    pub question: Option<Question>,
    /// What went wrong.
    pub trouble: Option<Trouble>,
}

impl Answer {
    fn failed(trouble: Trouble) -> Answer {
        Answer {
            trouble: Some(trouble),
            ..Answer::default()
        }
    }
}

/// Which project a folder is, by the rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    /// This one, there already.
    There(ProjectId),
    /// This one, whose folder was moved.
    Moved(ProjectId),
    /// None that is known.
    New,
}

/// The rule: the mark of the folder first, then its path. `twins` are the
/// folders with the same mark near it.
fn which(
    projects: &Projects,
    folder: &Path,
    look: Look,
    twins: &[PathBuf],
    online: Option<ProjectId>,
    disk: &dyn Disk,
) -> Which {
    let place = |r: &Record| match r.folder() {
        Some(there) => mark::place(&there, folder, look, &r.mark, disk),
        None => Where::Gone,
    };
    if let Some(id) = online {
        match projects.of(id) {
            None => return Which::New,
            Some(r) if r.is_at(folder) => return Which::There(id),
            Some(r) if place(r) != Where::Another => return Which::Moved(id),
            // A second copy of the same branch: it has its own.
            Some(_) => {}
        }
    }
    // The folders of the online projects are VYRON's own: none becomes the
    // project of the person, nor the other way.
    let own = |r: &&Record| r.online == online.is_some();
    let marked = || {
        let marked = move |r: &&Record| look.mark.proves(&r.mark);
        projects.records().filter(own).filter(marked)
    };
    if let Some(r) = marked().find(|r| r.is_at(folder)) {
        return Which::There(r.id);
    }
    let free = marked().map(|r| (r, place(r)));
    // Another one has the mark still at its place: the disk was copied.
    let free = free.filter(|(_, place)| *place != Where::Another);
    let (sure, others): (Vec<_>, Vec<_>) = free.partition(|(r, place)| {
        *place == Where::Twice || twins::is_sure(r, folder, &look, twins, disk)
    });
    match sure.as_slice() {
        [(one, place)] if others.iter().all(|(other, _)| twins::knows(one, other)) => {
            return match place {
                Where::Twice => Which::There(one.id),
                _ => Which::Moved(one.id),
            };
        }
        // None, or some that the path alone can still tell.
        [] => {}
        // Two that could be it: none is.
        _ => return Which::New,
    }
    for r in projects.records().filter(own) {
        if r.mark.could_be(&look.mark, disk) {
            if r.is_at(folder) {
                return Which::There(r.id);
            }
            // `Shop` is now `shop`, on a disk that gives no sure mark.
            if r.folder()
                .is_some_and(|f| mark::same_but_case(&f, folder, disk))
            {
                return Which::Moved(r.id);
            }
        }
    }
    Which::New
}

/// The register of the projects.
#[derive(Debug, Clone)]
pub struct Register {
    file: PathBuf,
}

impl Register {
    /// That of the VYRON whose state is `state`.
    pub fn beside(state: &Path) -> Register {
        Register {
            file: state.with_file_name(REGISTER),
        }
    }

    /// The folder of what is kept.
    fn data(&self) -> &Path {
        self.file.parent().unwrap_or(Path::new("."))
    }

    /// The register, and what is wrong with it. `held` is its lock, if it
    /// was given.
    fn read(&self, held: Option<&Held>) -> (Projects, Option<Trouble>) {
        let found = safe_file::read(&self.file, HOW, |bytes| {
            match serde_json::from_slice::<Value>(bytes) {
                Ok(value) if safe_file::is_newer(&value, VERSION) => Parsed::Newer,
                Ok(value) => serde_json::from_value(value).map_or(Parsed::Bad, Parsed::Good),
                Err(_) => Parsed::Bad,
            }
        });
        let empty = Projects {
            version: VERSION,
            ..Projects::default()
        };
        match found {
            Found::Missing => (empty, None),
            Found::Good(projects) => (projects, None),
            // The copy before is as good, for as long as there is one.
            Found::Previous(projects) => {
                if held.is_some()
                    && let Err(e) = self.write(&projects)
                {
                    tracing::warn!("could not write {} again: {e}", self.file.display());
                }
                (projects, None)
            }
            Found::Damaged(Some(aside)) => (empty, Some(Trouble::Lost(aside))),
            Found::Damaged(None) => (
                empty,
                Some(Trouble::Disk(io::ErrorKind::InvalidData.into())),
            ),
            Found::Newer => (empty, Some(Trouble::Newer(self.file.clone()))),
            Found::Unreadable(e) => (empty, Some(Trouble::Disk(e))),
        }
    }

    fn write(&self, projects: &Projects) -> io::Result<()> {
        cut_here("register");
        let text = serde_json::to_vec_pretty(projects)?;
        safe_file::write_both(&self.file, &text, HOW)
    }

    /// The project of a folder. What an older VYRON kept of it, named after
    /// its path, is taken over the first time.
    pub fn project_of(&self, asked: &Asked) -> Answer {
        self.project_on(asked, &mark::RealDisk)
    }

    fn project_on(&self, asked: &Asked, disk: &dyn Disk) -> Answer {
        let folder = &asked.folder;
        let look = disk.look(folder).unwrap_or_default();
        let twins = twins::of(folder, &look, disk);
        // Without the lock, what is known is still found.
        let held = Held::lock(&self.file, PATIENCE);
        let (mut projects, mut trouble) = self.read(held.as_ref().ok());
        if matches!(trouble, Some(Trouble::Newer(_) | Trouble::Disk(_))) {
            return Answer {
                trouble,
                ..Answer::default()
            };
        }
        let there = projects.clone();
        let which = which(&projects, folder, look, &twins, asked.online, disk);
        let known = match which {
            Which::There(id) | Which::Moved(id) => Some(id),
            Which::New => None,
        };
        if let Err(e) = held {
            let project = known.and_then(|id| projects.of(id));
            return Answer {
                project: project.map(|r| Arc::new(self.project(r))),
                question: None,
                trouble: trouble.or(Some(Trouble::Disk(e))),
            };
        }
        let id = match known {
            Some(id) => id,
            None => match add(&mut projects, asked) {
                Ok(id) => id,
                Err(e) => return Answer::failed(Trouble::Disk(e)),
            },
        };
        if let Which::Moved(_) = which {
            tracing::debug!("the project {id} is now in {}", folder.display());
        }
        let git = asked.git.filter(|_| asked.online.is_none());
        let last = projects.of(id).and_then(Record::last);
        arrives(&mut projects, id, which, asked, look, git, disk);
        if let Some(record) = projects.of_mut(id).filter(|r| r.is_at(folder)) {
            twins::note(record, last.as_deref(), folder, &look, &twins, disk);
        }
        if let Some(from) = asked.from.filter(|from| *from != id) {
            // The files are the same: so are the versions saved of them.
            let former = projects.of(from).map(|from| from.former.clone());
            if let Some(record) = projects.of_mut(id) {
                former.into_iter().flatten().for_each(|f| record.was_in(f));
            }
        }
        if projects != there
            && let Err(e) = self.write(&projects)
        {
            // A new one would have another identity the next time.
            if known.is_none() {
                return Answer::failed(Trouble::Disk(e));
            }
            trouble = trouble.or(Some(Trouble::Disk(e)));
        }
        let mut question = None;
        let before = projects.clone();
        if let Some(record) = projects.of_mut(id) {
            // It has its past: nothing is to be asked.
            record.settled |= keep::take_over(self.data(), record);
        }
        if known.is_none() && asked.online.is_some() {
            self.forget_vectors(&projects);
        }
        if let (Some(git), Some(record)) = (git, projects.of(id))
            && !record.settled
        {
            let settled;
            (question, settled) = self.lost(&projects, record, folder, git, disk);
            if let Some(record) = projects.of_mut(id) {
                record.settled = settled;
            }
        }
        if projects != before
            && let Err(e) = self.write(&projects)
        {
            // Done again the next time.
            tracing::warn!("could not write {}: {e}", self.file.display());
        }
        Answer {
            project: projects.of(id).map(|r| Arc::new(self.project(r))),
            question,
            trouble,
        }
    }

    fn project(&self, record: &Record) -> Project {
        Project {
            id: record.id,
            since: record.place.as_ref().map_or(0, |place| place.since),
            former: record.former.clone(),
            older: keep::older(self.data(), record),
            mark: record.mark,
        }
    }

    /// Each branch published has a copy of the vectors of the one before, and
    /// they are large: only the branches opened last keep theirs. The others
    /// make them again.
    fn forget_vectors(&self, projects: &Projects) {
        const MOST: usize = 5;
        let mut online: Vec<&Record> = projects.records().filter(|r| r.online).collect();
        online.sort_by_key(|r| std::cmp::Reverse(r.seen));
        for record in online.iter().skip(MOST) {
            if let Err(e) = keep::forget_vectors(self.data(), record.id) {
                tracing::warn!("could not delete the vectors of {}: {e}", record.id);
            }
        }
    }

    /// A project that is no longer where it was, that `record`, at `folder`,
    /// may well be, and of which something would be lost. And whether there
    /// is nothing to ask, now or later.
    fn lost(
        &self,
        projects: &Projects,
        record: &Record,
        folder: &Path,
        git: Git,
        disk: &dyn Disk,
    ) -> (Option<Question>, bool) {
        let gone = |old: &Record| {
            let there = old.folder().and_then(|there| disk.look(&there));
            !there.is_some_and(|there| old.mark.could_be(&there.mark, disk))
        };
        // Its date alone says it may be this one, whatever its name.
        let same_date = |old: &Record| {
            let twin = old.twins.iter().any(|twin| twin.read() == folder);
            record.mark.only_date().is_some() && record.mark.proves(&old.mark) && !twin
        };
        let mut settled = true;
        let old = projects
            .records()
            .filter(|old| old.id != record.id && !old.followed && !old.online)
            .filter(|old| {
                let last = old.last();
                let same_name = |l: PathBuf| l.file_name() == folder.file_name();
                last.is_some_and(same_name) || same_date(old)
            })
            .filter(|old| keep::is_worth_it(self.data(), old.id) && gone(old))
            .filter(|old| {
                settled = false;
                // At the same place, only the person knows. Elsewhere, the
                // name says little: a project that has none of the commits is
                // not asked about, unless it is given them later.
                old.last().as_deref() == Some(folder)
                    || old.commits.is_empty()
                    || old.commits.iter().any(|c| (git.has)(folder, c))
            })
            .max_by_key(|old| (old.last().as_deref() == Some(folder), old.seen));
        let question = old.and_then(|old| {
            Some(Question {
                id: record.id,
                old: old.id,
                path: old.last()?,
            })
        });
        (question, settled)
    }

    /// The person answered: the old project is this one, or not. What is kept
    /// of the old one is then joined to what this one has. It is copied: were
    /// its folder to come back, it would still be a project of its own.
    pub fn answer(&self, question: &Question, yes: bool) -> io::Result<()> {
        let held = Held::lock(&self.file, PATIENCE)?;
        let (mut projects, trouble) = self.read(Some(&held));
        match trouble {
            None => {}
            Some(Trouble::Newer(_)) => return Err(io::ErrorKind::Unsupported.into()),
            Some(Trouble::Lost(_)) => return Err(io::ErrorKind::NotFound.into()),
            Some(Trouble::Disk(e)) => return Err(e),
        }
        let mut former = Vec::new();
        let mut settled = true;
        if yes {
            let old = projects.of_mut(question.old);
            let old = old.ok_or(io::ErrorKind::NotFound)?;
            old.leaves(now());
            old.followed = true;
            former.clone_from(&old.former);
            // It may itself follow one the person was not asked about yet.
            settled = old.settled;
        }
        let record = projects.of_mut(question.id);
        let record = record.ok_or(io::ErrorKind::NotFound)?;
        record.settled = settled;
        if yes {
            former.append(&mut record.former);
            record.former = former;
            record.from.push(Source::named(question.old.to_string()));
        }
        self.write(&projects)?;
        if yes && let Some(record) = projects.of_mut(question.id) {
            keep::take_over(self.data(), record);
            self.write(&projects)?;
        }
        Ok(())
    }

    /// Writes down the folders of `recent` that are still there and that the
    /// register does not know yet: one that is moved before it is opened again
    /// is then found.
    pub fn note(&self, recent: &[PathBuf]) -> Option<Trouble> {
        if recent.is_empty() {
            return None;
        }
        let (projects, trouble) = {
            let held = Held::lock(&self.file, PATIENCE).ok();
            self.read(held.as_ref())
        };
        if trouble.is_some() {
            return trouble;
        }
        let known = |folder: &Path| projects.records().any(|r| r.is_at(folder));
        let new = recent.iter().filter(|f| !known(f) && f.is_dir());
        let troubles = new.filter_map(|f| {
            let trouble = self.project_of(&Asked::of(f)).trouble;
            // What was taken over can be long to copy: the project that is
            // being opened, in this window or another, goes first.
            std::thread::sleep(TURN);
            trouble
        });
        // The first: a register put aside is not damaged any more after.
        troubles.fold(None, |first, next| first.or(Some(next)))
    }
}

/// Adds a project nobody knew.
fn add(projects: &mut Projects, asked: &Asked) -> io::Result<ProjectId> {
    let free = |id: &ProjectId| projects.of(*id).is_none();
    let (id, online) = match asked.online.filter(free) {
        Some(id) => (id, true),
        None => (ProjectId::random()?, false),
    };
    let mut record = Record::new(id);
    // A second copy of a branch, too, is in a folder of VYRON's own.
    record.online = online || asked.online.is_some();
    // What is named after this path is about the first project that was there.
    if !projects.records().any(|r| r.was_at(&asked.folder)) {
        record.from = keep::names(&asked.folder);
    }
    if let Some(from) = asked.from.filter(|from| *from != id) {
        record.from.push(Source::named(from.to_string()));
    }
    projects.projects.push(Line::Known(Box::new(record)));
    Ok(id)
}

/// Writes down that the project is in this folder, and no other one.
fn arrives(
    projects: &mut Projects,
    id: ProjectId,
    which: Which,
    asked: &Asked,
    look: Look,
    git: Option<Git>,
    disk: &dyn Disk,
) {
    let now = now();
    let folder = asked.folder.as_path();
    for other in projects.records_mut() {
        if other.id != id && other.is_at(folder) {
            // Published to a new branch, the folder is still the same.
            let until = match asked.from {
                Some(from) if from == other.id => now,
                _ => given_up(&look, other.seen, now),
            };
            other.leaves(until);
        }
    }
    let since = since_of(projects, folder, &look.mark, now);
    let Some(record) = projects.of_mut(id) else {
        return;
    };
    let mut before = None;
    // Seen by two ways that lead there, it stays where it is.
    if !matches!(which, Which::There(_)) {
        let last = record.last().filter(|last| last != folder);
        // The folder itself was moved: it had left by then.
        let moved = look.changed.filter(|_| look.mark.proves(&record.mark));
        let moved = moved.unwrap_or(now).min(now);
        if record.place.is_some() {
            let there = last.as_ref().and_then(|last| disk.look(last));
            let given_up = there.map_or(now, |there| given_up(&there, record.seen, now));
            record.leaves(moved.min(given_up));
        } else if last.is_some()
            && let Some(last) = record.former.last_mut()
        {
            // Another one was seen there first, some time after.
            last.until = last.until.min(moved).max(last.since);
        }
        record.place = Some(Place {
            path: Written::of(folder),
            since,
            rest: Map::new(),
        });
        before = last;
    }
    if look.mark != Mark::default() {
        record.mark = look.mark;
    }
    // Known by its date alone, one that left keeps the moment it was last seen
    // there: this tells whether another folder arrived since.
    let has_left = record.mark.only_date().is_some() && disk.look(folder).is_none();
    if !has_left {
        record.seen = now;
    }
    if let Some(head) = git.and_then(|git| (git.head)(folder)) {
        record.commits.truncate(2);
        match record.commits.as_mut_slice() {
            [first] if *first == head => {}
            [_, last] => *last = head,
            _ => record.commits.push(head),
        }
    }
    // Who took its place may have been there for longer than VYRON knew.
    if let Some(before) = before {
        let next = projects.records().find(|r| r.is_at(&before));
        let next = next.map(|r| (r.id, since_of(projects, &before, &r.mark, now)));
        if let Some((next, since)) = next
            && let Some(place) = projects.of_mut(next).and_then(|r| r.place.as_mut())
        {
            place.since = place.since.min(since);
        }
    }
}

/// Until when a project last opened at `seen` can have been where this other
/// folder is now. A folder made since took its place: nothing is known of
/// the time between. One made before was somewhere else then, and only `now`
/// is sure.
fn given_up(there: &Look, seen: i64, now: i64) -> i64 {
    // The date of the move says more, where the disk has it.
    let made = there.mark.made_ms().filter(|_| there.changed.is_none());
    made.filter(|made| seen < *made)
        .map_or(now, |made| made.min(now))
}

/// Since when the folder with this mark is known to be there, and no other
/// project.
fn since_of(projects: &Projects, folder: &Path, mark: &Mark, now: i64) -> i64 {
    let former = projects.records().flat_map(|r| &r.former);
    let there = former.filter(|f| f.folder() == folder);
    let Some(last) = there.map(|f| f.until).max() else {
        return 0;
    };
    // Made once the last one had left, it is alone there since. Unless its date
    // is all that says when the last one left: it may have come there later.
    match mark.made_ms() {
        Some(made) if last <= made + mark::LATE && last != made => last.min(now) + 1,
        _ => now,
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// The project of a folder, once it is known: it is looked for on a thread.
#[derive(Clone, Default)]
pub struct Known(Arc<Slot>);

#[derive(Default)]
struct Slot {
    found: Mutex<Option<Option<Arc<Project>>>>,
    told: Condvar,
}

impl std::fmt::Debug for Known {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Known").field(&self.now()).finish()
    }
}

impl Known {
    /// Known at once; none when nothing is kept.
    pub fn at_once(project: Option<Arc<Project>>) -> Known {
        let (known, teller) = Known::later();
        teller.tell(project);
        known
    }

    /// Known when the other half tells it.
    pub fn later() -> (Known, Teller) {
        let known = Known::default();
        (known.clone(), Teller(known))
    }

    /// The project, for the window: none while it is looked for. Then none in
    /// it when nothing can be kept of this one.
    pub fn now(&self) -> Option<Option<Arc<Project>>> {
        let found = self.0.found.lock();
        found.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The project, for work on a thread, that waits for it.
    pub fn wait(&self) -> Option<Arc<Project>> {
        let found = self.0.found.lock().unwrap_or_else(PoisonError::into_inner);
        let found = self.0.told.wait_while(found, |found| found.is_none());
        found
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .flatten()
    }

    fn tell(&self, project: Option<Arc<Project>>) {
        let mut found = self.0.found.lock().unwrap_or_else(PoisonError::into_inner);
        found.get_or_insert(project);
        self.0.told.notify_all();
    }
}

/// Tells which project it is. Dropped before, as when its thread stops, it
/// tells there is none: nobody waits for ever.
#[derive(Debug)]
pub struct Teller(Known);

impl Teller {
    /// Tells it.
    pub fn tell(self, project: Option<Arc<Project>>) {
        self.0.tell(project);
    }
}

impl Drop for Teller {
    fn drop(&mut self) {
        self.0.tell(None);
    }
}

#[cfg(not(test))]
fn cut_here(_name: &str) {}

#[cfg(test)]
mod tests;
#[cfg(test)]
use tests::cut_here;
