//! What Git is not started for: its folder tells it at a glance, or it was
//! asked before and would say the same. A taking in asks hundreds of small
//! things, and starting a program for each is slow on Windows.
//!
//! Only what cannot be otherwise is remembered: what a commit or a tree holds,
//! by its name, never by that of a branch; which contents are here, and their
//! size; and what the index and the settings of the copy say, as long as their
//! files are those that were read. For all the rest, and whenever the folder is
//! not as expected, Git is asked.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use super::Fault;
use super::access::is_commit;
use super::copy::{GIT, Ground, LISTING, odd_on_windows};
use super::take::is_absent;

/// How many bytes of answers are kept: enough for a project of ordinary size.
/// In a very large one, starting Git is not what takes the time.
const MOST: usize = 16 << 20;
/// Of how many contents the size is kept.
const MOST_SIZES: usize = 200_000;

/// The settings that tell what the disk does.
pub(super) const DISK: &str = r"^core\.(filemode|ignorecase|symlinks)$";

/// How `git cat-file` is asked for the size of contents.
pub(super) const SIZES: &str = "--batch-check=%(objectname) %(objectsize)";

/// What is asked, and what the answer depends on besides.
type Question = (Vec<String>, Vec<u8>);

/// The answers of Git that stay true.
#[derive(Debug, Clone, Default)]
pub(super) struct Learned(Arc<Mutex<Answers>>, Arc<AtomicU32>);

#[derive(Debug, Default)]
struct Answers {
    size: usize,
    all: HashMap<Question, Vec<u8>>,
    /// The size of contents that are here.
    sizes: HashMap<String, u64>,
    /// Contents that are in no pack.
    missing: HashSet<String>,
    /// The packs of the last time.
    packs: BTreeSet<OsString>,
}

impl Learned {
    /// For the tests: one more Git is started for this copy.
    pub(super) fn count(&self) {
        self.1.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn counted(&self) -> u32 {
        self.1.load(Ordering::Relaxed)
    }

    fn of(&self, question: &Question) -> Option<Vec<u8>> {
        self.0.lock().ok()?.all.get(question).cloned()
    }

    fn keep(&self, question: Question, answer: &[u8]) {
        let Ok(mut answers) = self.0.lock() else {
            return;
        };
        if answer.len() > MOST / 4 {
            return;
        }
        if answers.size + answer.len() > MOST {
            answers.all.clear();
            answers.size = 0;
        }
        answers.size += answer.len();
        answers.all.insert(question, answer.to_vec());
    }

    /// The size of a content that was found here.
    pub(super) fn size(&self, id: &str) -> Option<u64> {
        self.0.lock().ok()?.sizes.get(id).copied()
    }

    /// Whether a content was looked for in vain in the packs.
    pub(super) fn is_in_no_pack(&self, id: &str) -> bool {
        self.0.lock().is_ok_and(|all| all.missing.contains(id))
    }

    /// Remembers those that `git cat-file` did not find.
    pub(super) fn miss<'a>(&self, ids: impl Iterator<Item = &'a String>) {
        if let Ok(mut answers) = self.0.lock() {
            answers.missing.extend(ids.cloned());
        }
    }

    /// Reads what `git cat-file` says of [`SIZES`], and remembers it. One that
    /// is missing is not told.
    pub(super) fn sizes(&self, out: &[u8]) -> HashMap<String, u64> {
        let sizes: HashMap<String, u64> = String::from_utf8_lossy(out)
            .lines()
            .filter_map(|line| line.split_once(' '))
            .filter_map(|(id, size)| Some((id.to_owned(), size.parse().ok()?)))
            .collect();
        if let Ok(mut answers) = self.0.lock() {
            if answers.sizes.len() + sizes.len() > MOST_SIZES {
                answers.sizes.clear();
            }
            answers
                .sizes
                .extend(sizes.iter().map(|(id, size)| (id.clone(), *size)));
        }
        sizes
    }
}

impl Ground {
    /// What was learned of the contents that are here. A pack that came can
    /// have those that were missing; with one that is gone, any can be.
    pub(super) fn here(&self) -> &Learned {
        let objects = self.dir.join(GIT).join("objects");
        let packs = std::fs::read_dir(objects.join("pack")).map(|all| {
            all.flatten()
                .map(|entry| entry.file_name())
                .filter(|name| Path::new(name).extension().is_some_and(|e| e == "pack"))
                .collect::<BTreeSet<_>>()
        });
        let packs = packs.unwrap_or_default();
        if let Ok(mut answers) = self.learned.0.lock()
            && answers.packs != packs
        {
            if !answers.packs.is_subset(&packs) {
                answers.sizes.clear();
            }
            answers.missing.clear();
            answers.packs = packs;
        }
        &self.learned
    }

    /// Whether a content was looked for already, and is still not here: it did
    /// not come alone either.
    pub(super) fn still_lacks(&self, id: &str) -> bool {
        let Some((folder, file)) = id.split_at_checked(2) else {
            return false;
        };
        self.learned.is_in_no_pack(id) && self.has_no(&format!("objects/{folder}/{file}"))
    }

    /// The answer to `args`, when Git need not be started for it.
    pub(super) fn known(&self, args: &[&str]) -> Option<Vec<u8>> {
        if let ["rev-parse", "--verify", name] | ["rev-parse", "-q", "--verify", name] = args {
            // Git lets a branch lead to nothing else.
            let name = if *name == "HEAD^{commit}" {
                "HEAD"
            } else {
                name
            };
            if let Some(id) = self.at(name) {
                return Some(id.into_bytes());
            }
        }
        self.learned.of(&self.lasting(args)?)
    }

    /// Asks Git, and remembers what it says when that cannot change.
    pub(super) fn learn(
        &self,
        args: &[&str],
        ask: impl Fn(&[&str]) -> Result<Vec<u8>, Fault>,
    ) -> Result<Vec<u8>, Fault> {
        let Some(question) = self.lasting(args) else {
            return ask(args);
        };
        // By the names of the commits: a branch can move meanwhile.
        let fixed: Vec<&str> = question.0.iter().map(String::as_str).collect();
        let answer = ask(&fixed)?;
        // The same for the index and the settings, that have one name.
        if self.lasting(args).as_ref() == Some(&question) {
            self.learned.keep(question, &answer);
        }
        Ok(answer)
    }

    /// What to remember the answer under. None when it can change.
    fn lasting(&self, args: &[&str]) -> Option<Question> {
        let as_they_are = || args.iter().map(|arg| (*arg).to_owned()).collect();
        let by_commits = |rest: &[&str]| {
            let fixed = rest.iter().map(|arg| match arg.starts_with('-') {
                true => Some((*arg).to_owned()),
                false => self.fixed(arg),
            });
            let mut all = vec![args[0].to_owned()];
            all.extend(fixed.collect::<Option<Vec<String>>>()?);
            Some(all)
        };
        match args {
            ["ls-tree" | "diff-tree", rest @ ..] if !rest.contains(&"--") => {
                Some((by_commits(rest)?, Vec::new()))
            }
            ["rev-parse", rest @ ..] if rest.contains(&"--verify") => {
                Some((by_commits(rest)?, Vec::new()))
            }
            // The commits before one: as far as this file lets Git see.
            ["rev-parse", name] if name.ends_with("^@") => {
                Some((by_commits(&[name])?, self.past_mark()?))
            }
            ["merge-base", rest @ ..] => Some((by_commits(rest)?, self.past_mark()?)),
            _ if args == LISTING => Some((as_they_are(), self.index_mark()?)),
            ["config", "-z", .., "--get-regexp", _] => {
                let settings = std::fs::read(self.dir.join(GIT).join("config")).ok()?;
                let text = String::from_utf8_lossy(&settings).to_lowercase();
                // What another file says could change.
                let is_alone = !text.contains("[include") && !text.contains("worktreeconfig");
                is_alone.then(|| (as_they_are(), settings))
            }
            _ => None,
        }
    }

    /// A name that always leads to the same: that of a commit, and what is
    /// said after it (`^{tree}`).
    fn fixed(&self, name: &str) -> Option<String> {
        let (from, rest) = name.split_at(name.find('^').unwrap_or(name.len()));
        Some(format!("{}{rest}", self.at(from)?))
    }

    /// Where a name leads, when its file tells it: that one counts before all
    /// that Git keeps together.
    pub(super) fn at(&self, name: &str) -> Option<String> {
        if is_commit(name) {
            return Some(name.to_owned());
        }
        let text = self.told(name)?;
        let id = match text.strip_prefix("ref: ") {
            Some(branch) => self.told(branch)?,
            None => text,
        };
        is_commit(&id).then_some(id)
    }

    /// The branch Git is on, as `refs/heads/…`, when its file tells it.
    pub(super) fn on(&self) -> Option<String> {
        let branch = self.told("HEAD")?.strip_prefix("ref: ")?.to_owned();
        // This name is what a Git that keeps its branches otherwise writes.
        (branch.starts_with("refs/heads/") && branch != "refs/heads/.invalid").then_some(branch)
    }

    /// The text of the file of a name.
    fn told(&self, name: &str) -> Option<String> {
        let file = self.dir.join(GIT).join(name);
        let text = is_name(name, cfg!(windows)).then(|| std::fs::read_to_string(file).ok())??;
        Some(text.trim_end().to_owned())
    }

    /// Lets go of a name, if it is there.
    pub(super) fn forget(&self, name: &str) -> Result<(), Fault> {
        if !self.lacks_name(name) {
            self.ask(&["update-ref", "-d", name])?;
        }
        Ok(())
    }

    /// Whether nothing is at this place of the folder of Git.
    fn has_no(&self, place: &str) -> bool {
        let place = self.dir.join(GIT).join(place);
        std::fs::symlink_metadata(place).is_err_and(|e| is_absent(&e))
    }

    /// Whether a name, or all those of a folder, can only be in files of their
    /// own: Git can also keep many together.
    fn is_loose(&self, name: &str) -> bool {
        let together = match std::fs::read(self.dir.join(GIT).join("packed-refs")) {
            Ok(all) => all.windows(name.len()).any(|w| w == name.as_bytes()),
            Err(e) => !is_absent(&e),
        };
        !together && self.has_no("reftable")
    }

    /// Whether a name is not there, as far as the files tell.
    pub(super) fn lacks_name(&self, name: &str) -> bool {
        self.has_no(name) && self.is_loose(name)
    }

    /// The names of a folder of names that has no other in it, when their
    /// files tell them all.
    pub(super) fn names_in(&self, folder: &str) -> Option<Vec<String>> {
        if !self.is_loose(folder) {
            return None;
        }
        if self.has_no(folder) {
            return Some(Vec::new());
        }
        let names = std::fs::read_dir(self.dir.join(GIT).join(folder)).ok()?;
        names
            .map(|entry| {
                let name = entry.ok()?.file_name().into_string().ok()?;
                // One being written, or that a power cut left empty: Git knows
                // what to do of it.
                self.at(&format!("{folder}/{name}")).map(|_| name)
            })
            .collect()
    }

    /// Has a name lead to a commit, if it does not yet.
    pub(super) fn point(&self, name: &str, commit: &str) -> Result<(), Fault> {
        if self.at(name).as_deref() != Some(commit) {
            self.ask(&["update-ref", name, commit])?;
        }
        Ok(())
    }

    /// How far back Git sees: the commits whose past is not here.
    fn past_mark(&self) -> Option<Vec<u8>> {
        match std::fs::read(self.dir.join(GIT).join("shallow")) {
            Err(e) if is_absent(&e) => Some(Vec::new()),
            other => other.ok(),
        }
    }

    /// What the index is known by: Git ends its file with the sum of all that
    /// it holds. None when it was told not to, or when the folder counts too.
    fn index_mark(&self) -> Option<Vec<u8>> {
        use std::io::{Read, Seek, SeekFrom};
        let git = self.dir.join(GIT);
        if git.join("info/sparse-checkout").exists() {
            return None;
        }
        let mut file = std::fs::File::open(git.join("index")).ok()?;
        let mut mark = file.metadata().ok()?.len().to_le_bytes().to_vec();
        file.seek(SeekFrom::End(-20)).ok()?;
        file.read_to_end(&mut mark).ok()?;
        let is_told = mark.get(8..)?.iter().any(|b| *b != 0);
        is_told.then_some(mark)
    }
}

/// Whether the file of a name can be read: never that of something else, a
/// setting or a file of the project. Nor, on Windows, a branch `aux`: the
/// system would open a device and could wait for it, where Git says no.
fn is_name(name: &str, windows: bool) -> bool {
    let is_odd = || windows && name.split('/').any(odd_on_windows);
    name == "HEAD" || name.starts_with("refs/") && !name.contains("..") && !is_odd()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::super::access::clean;
    use super::super::copy::{delete_folder, tests::ground_in};
    use super::*;
    use crate::run_in_own_with_input as run_with_input;

    /// A copy with one file, `a.txt`, and one commit.
    struct Bench {
        dir: PathBuf,
        ground: Ground,
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = delete_folder(&self.dir);
        }
    }

    impl Bench {
        fn new(name: &str) -> Bench {
            let dir =
                std::env::temp_dir().join(format!("vyron-known-{name}-{}", std::process::id()));
            let _ = delete_folder(&dir);
            fs::create_dir_all(dir.join("app")).unwrap();
            let ground = ground_in(&dir);
            let bench = Bench { dir, ground };
            bench.git(&["init", "-q", "-b", "main"]);
            bench.commit("one");
            bench
        }

        /// Another Git, that the copy knows nothing of.
        fn git(&self, args: &[&str]) -> String {
            let mut c = crate::git(&self.dir);
            clean(&mut c);
            c.arg(format!("--git-dir={GIT}"))
                .args(["--work-tree=app", "-c", "user.name=Nora Petit"])
                .args(["-c", "user.email=nora@example.com"])
                .args(args);
            let out = run_with_input(c, b"").unwrap();
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        }

        fn commit(&self, text: &str) -> String {
            fs::write(self.dir.join("app/a.txt"), text).unwrap();
            self.git(&["add", "a.txt"]);
            self.git(&["commit", "-q", "-m", text]);
            self.git(&["rev-parse", "HEAD"])
        }

        /// The answer, and how many Gits were started for it.
        fn asked(&self, args: &[&str]) -> (String, u32) {
            let before = self.ground.learned.counted();
            let out = self.ground.ask(args).unwrap();
            let text = String::from_utf8(out).unwrap().trim().to_owned();
            (text, self.ground.learned.counted() - before)
        }

        /// Whether it is asked once, and once more after `change`: what is
        /// remembered is always what Git says.
        fn follows(&self, args: &[&str], change: impl Fn()) {
            let (first, _) = self.asked(args);
            assert_eq!(self.asked(args), (first.clone(), 0), "{args:?}");
            change();
            let (second, started) = self.asked(args);
            assert_eq!(started, 1, "{args:?}");
            assert_ne!(first, second, "{args:?}");
            assert_eq!(second, self.git(args), "{args:?}");
            assert_eq!(self.asked(args), (second, 0), "{args:?}");
        }
    }

    #[test]
    fn what_is_remembered_follows_the_copy() {
        let bench = Bench::new("follows");
        let commit = |text| drop(bench.commit(text));
        // By what the branch leads to, not by its name.
        bench.follows(&["ls-tree", "-r", "-z", "HEAD"], || commit("two"));
        bench.follows(&["rev-parse", "--verify", "HEAD^{tree}"], || {
            commit("three")
        });
        bench.follows(&["rev-parse", "HEAD^@"], || commit("four"));
        // Of the same size: the file of the index says so all the same.
        bench.follows(&LISTING, || {
            fs::write(bench.dir.join("app/a.txt"), "FOUR").unwrap();
            bench.git(&["add", "a.txt"]);
        });
        bench.follows(&["config", "-z", "--get-regexp", DISK], || {
            // A word that no system starts with.
            bench.git(&["config", "core.filemode", "no"]);
        });
        // Where the past ends is in a file too.
        let head = bench.git(&["rev-parse", "HEAD"]);
        let all = bench.asked(&["rev-parse", "HEAD^@"]);
        assert_eq!(all.1, 0);
        fs::write(bench.dir.join(GIT).join("shallow"), head + "\n").unwrap();
        assert_eq!(bench.asked(&["rev-parse", "HEAD^@"]), (String::new(), 1));
    }

    #[test]
    fn what_can_change_is_asked_each_time() {
        let bench = Bench::new("asked");
        let twice = |args: &[&str]| (bench.asked(args).1, bench.asked(args).1);
        assert_eq!(twice(&["status", "--porcelain"]), (1, 1));
        // An index that does not say its sum, or whose files are not all here.
        assert_eq!(twice(&LISTING), (1, 0));
        let sparse = bench.dir.join(GIT).join("info/sparse-checkout");
        fs::create_dir_all(sparse.parent().unwrap()).unwrap();
        fs::write(&sparse, "a.txt\n").unwrap();
        assert_eq!(twice(&LISTING), (1, 1));
        fs::remove_file(&sparse).unwrap();
        bench.git(&["config", "index.skipHash", "true"]);
        bench.commit("two");
        let index = fs::read(bench.dir.join(GIT).join("index")).unwrap();
        // An older Git does not know this setting.
        if index.ends_with(&[0; 20]) {
            assert_eq!(twice(&LISTING), (1, 1));
        }
        // Settings that another file completes.
        let settings = ["config", "-z", "--get-regexp", DISK];
        assert_eq!(twice(&settings), (1, 0));
        bench.git(&["config", "include.path", "more"]);
        assert_eq!(twice(&settings), (1, 1));
        bench.git(&["config", "--unset", "include.path"]);
        bench.git(&["config", "extensions.worktreeConfig", "true"]);
        assert_eq!(twice(&settings), (1, 1));
    }

    #[test]
    fn a_name_is_read_in_its_file_and_asked_elsewhere() {
        let bench = Bench::new("names");
        let head = bench.git(&["rev-parse", "HEAD"]);
        let main = ["rev-parse", "--verify", "refs/heads/main"];
        assert_eq!(bench.asked(&main), (head.clone(), 0));
        assert_eq!(bench.ground.on().as_deref(), Some("refs/heads/main"));
        for name in ["refs/kept/1", "refs/kept/2"] {
            bench.ground.point(name, &head).unwrap();
        }
        let mut names = bench.ground.names_in("refs/kept").unwrap();
        names.sort();
        assert_eq!(names, ["1", "2"]);
        assert_eq!(bench.ground.names_in("refs/none"), Some(Vec::new()));
        assert!(!bench.ground.lacks_name("refs/kept/1"));
        assert!(bench.ground.lacks_name("refs/kept/3"));
        bench.ground.forget("refs/kept/2").unwrap();
        assert!(bench.ground.lacks_name("refs/kept/2"));

        // Kept together, they have no file: they are not taken for missing.
        bench.git(&["pack-refs", "--all"]);
        assert_eq!(bench.asked(&main), (head, 1));
        assert_eq!(bench.ground.names_in("refs/kept"), None);
        assert!(!bench.ground.lacks_name("refs/kept/1"));
        bench.ground.forget("refs/kept/1").unwrap();
        assert_eq!(bench.git(&["for-each-ref", "refs/kept"]), "");
        // Nor are those of a Git that keeps them in its own way.
        assert!(bench.ground.lacks_name("refs/kept/1"));
        fs::create_dir(bench.dir.join(GIT).join("reftable")).unwrap();
        assert!(!bench.ground.lacks_name("refs/kept/1"));
        assert_eq!(bench.ground.names_in("refs/kept"), None);
        // Nothing but a name of Git is read.
        fs::write(bench.dir.join(GIT).join("other"), "a1".repeat(20)).unwrap();
        for name in ["other", "refs/../other"] {
            assert_eq!(bench.ground.at(name), None, "{name}");
        }
        // On Windows, some are a device wherever they are.
        for (name, there) in [("aux", false), ("con/a", false), ("auxiliary", true)] {
            let name = format!("refs/heads/{name}");
            assert_eq!((is_name(&name, false), is_name(&name, true)), (true, there));
        }
    }

    #[test]
    fn contents_are_here_as_long_as_their_packs() {
        let bench = Bench::new("packs");
        let id = "a1".repeat(20);
        let packs = bench.dir.join(GIT).join("objects/pack");
        let learn = || {
            let learned = bench.ground.here();
            learned.sizes(format!("{id} 12\n").as_bytes());
            learned.miss([&"b2".repeat(20)].into_iter());
        };
        let known = || {
            let size = bench.ground.here().size(&id);
            (size, bench.ground.still_lacks(&"b2".repeat(20)))
        };
        learn();
        assert_eq!(known(), (Some(12), true));
        // One that comes can have what was missing, and takes nothing away.
        fs::write(packs.join("pack-1.pack"), "").unwrap();
        assert_eq!(known(), (Some(12), false));
        learn();
        assert_eq!(known(), (Some(12), true));
        fs::remove_file(packs.join("pack-1.pack")).unwrap();
        assert_eq!(known(), (None, false));
        // Or it comes alone.
        learn();
        let alone = bench.dir.join(GIT).join("objects/b2");
        fs::create_dir_all(&alone).unwrap();
        fs::write(alone.join("b2".repeat(19)), "").unwrap();
        assert_eq!(known(), (Some(12), false));
    }
}
