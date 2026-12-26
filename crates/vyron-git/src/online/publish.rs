//! Publishing the changes of an online project.
//!
//! What is sent is what was reviewed: the content is frozen in Git when the
//! review is made, and typing after it changes nothing. The branch of the
//! host is never forced. What is being sent is written down first, so that a
//! lost answer or a restart never sends the same thing twice.

use super::access::{NOT_A_PROJECT, armed, fault, is_commit, list, long};
use super::copy::{
    BASE, Changed, Copy, Entry, Mode, PENDING, Pending, ended, from_git, read_index, spelled,
    to_git,
};
use super::known::SIZES;
use super::lfs::Held;
use super::parts::{NOT_HERE, Theirs, ask_first, give};
use super::take::Tree;
use super::{Access, Address, Fault, OnProgress, Remote, Step, Why};
use crate::{Change, LogCommit, parse_log, run_in_own_with_input as run_with_input};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Where the changes go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A branch that does not exist yet on the host.
    New(String),
    /// The branch the copy is on.
    Current,
}

/// What would be sent, to show to the person. It is frozen: what they write
/// from now on is not in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    dir: PathBuf,
    /// The commit the copy is at.
    parent: String,
    tree: String,
    files: Vec<Changed>,
    earlier: Vec<Changed>,
    past: Vec<Past>,
    commits: Vec<LogCommit>,
    author: Option<String>,
    message: String,
    target: Target,
    branch: String,
}

/// What one of several commits made by hand changes. It can be read online
/// once they are sent, even when a later one takes it away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Past {
    /// The first line of its message.
    pub subject: String,
    /// The files it changes.
    pub files: Vec<Changed>,
}

impl Review {
    /// The files of this publication, before and after:
    /// [`Copy::content`] gives their content.
    pub fn files(&self) -> &[Changed] {
        &self.files
    }

    /// The commits made here by hand and never sent: they go too.
    pub fn commits(&self) -> &[LogCommit] {
        &self.commits
    }

    /// The files these commits change, all together.
    pub fn earlier(&self) -> &[Changed] {
        &self.earlier
    }

    /// The same commits one by one, when there are several: what one adds
    /// and another takes away is not in [`Review::earlier`].
    pub fn past(&self) -> &[Past] {
        &self.past
    }

    /// The name and the address the commit is signed with; none when no
    /// commit is made, those made by hand being sent alone.
    pub fn author(&self) -> Option<&str> {
        self.author.as_deref()
    }

    /// The message, as it was typed.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Where it goes.
    pub fn target(&self) -> &Target {
        &self.target
    }

    /// The branch it goes to.
    pub fn branch(&self) -> &str {
        &self.branch
    }

    /// The person agrees. Only the button that says what is sent, and where,
    /// calls this.
    pub fn confirm(self) -> Confirmed {
        Confirmed(self)
    }
}

/// A review the person agreed to: the only thing [`Copy::publish`] takes.
#[derive(Debug)]
pub struct Confirmed(Review);

/// What was published.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    /// The commit.
    pub commit: String,
    /// The branch it is on. The copy is on it too, from now on.
    pub branch: String,
    /// The page that proposes this branch to the project, when it is not its
    /// first one and the host is known.
    pub propose: Option<String>,
    /// The page of the branch, when the host is known.
    pub page: Option<String>,
    /// The branches of this computer that keep what the person did meanwhile
    /// with Git: their commits are not in what was sent.
    pub kept: Vec<String>,
}

/// How a publication ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sent {
    /// The host has it.
    Done(Published),
    /// The branch has commits the copy does not have: nothing was sent.
    /// Publishing to a new branch is always possible.
    Moved,
    /// The branch is not on the host any more: nothing was sent.
    Gone,
    /// The host already has this branch: nothing was sent. It has the name
    /// that was asked, or one that cannot be beside it: `fix` and
    /// `fix/login`.
    NameTaken(String),
    /// The host does not let this branch be changed this way, with its own
    /// words: nothing was sent.
    Protected(String),
    /// The project does not have the version the copy started from any more:
    /// the host cannot take work made on it, not even on a new branch.
    /// Nothing was sent.
    Restarted,
    /// Of a light copy alone. The project moved forward since the version it
    /// started from, and Git would have to send that one whole again, with
    /// the files that never came here. Once what others did is brought in, it
    /// leaves. A Git older than 2.32 alone says it: the others ask the host
    /// what it has. Nothing was sent.
    Behind,
    /// Nothing was sent.
    NotSent(Fault),
    /// It is not known: the host could not be asked, and this says why, or
    /// what it has is something else. [`Copy::settle`] asks again, and
    /// [`Copy::decide`] is for the person to say.
    Unsure(Option<Fault>),
}

/// What Git said of a push.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Sent,
    /// Refused here: the branch is not as expected.
    Rejected,
    /// The host could not write the branch: it may just have changed.
    Clash(String),
    Protected(String),
    /// What the copy started from is gone from the host.
    Restarted,
    NotSent(Fault),
    Unknown,
}

impl Copy {
    /// Where to publish when the person has not chosen: a new branch, named
    /// after `message`, while the copy is on the first branch of the project;
    /// the branch it is on otherwise.
    pub fn suggested_target(&self, message: &str) -> Target {
        if self.meta.branch != self.default_branch() {
            return Target::Current;
        }
        let line = message.trim().lines().next().unwrap_or_default();
        let short: String = line.to_lowercase().chars().take(40).collect();
        let slug = crate::worktree::slug(&short);
        let name = if crate::valid_branch_name(&slug) && slug != self.meta.branch {
            slug
        } else {
            "changes".to_owned()
        };
        Target::New(name)
    }

    /// Freezes the files `paths`, among those of [`Copy::changed`], and says
    /// what would be sent. `executable`: those of them to mark as programs,
    /// for the systems whose disk does not tell. Nothing leaves, and neither
    /// the files nor what the person staged change.
    ///
    /// Without a path, the commits made by hand are sent alone, if there are.
    ///
    /// Refused while a file is in conflict, chosen or not, or still has its
    /// marks.
    pub fn review(
        &self,
        paths: &[PathBuf],
        executable: &[PathBuf],
        message: &str,
        target: Target,
    ) -> Result<Review, Fault> {
        // Half brought in, the old files would leave over the new ones.
        self.idle()?;
        let parent = self.head()?;
        // Ticked or not: what leaves would go against what is not chosen.
        self.all_settled()?;
        let branch = match &target {
            Target::Current => self.meta.branch.clone(),
            Target::New(name) if !crate::valid_branch_name(name) => {
                return Err(Fault::BadBranch(name.clone()));
            }
            Target::New(name) => {
                // One made by hand would be lost, or would stop the copy
                // from having the new one. That of the copy leaves its name.
                let locals = self.locals()?;
                let own = &self.meta.branch;
                let names = locals.iter().map(|(name, _)| name);
                if let Some(taken) = in_the_way(names, name).filter(|n| *n != own || *n == name) {
                    return Err(Fault::BranchTaken(taken.to_owned()));
                }
                name.clone()
            }
        };
        let range = format!("{BASE}..{parent}");
        let log = self.ask(&[
            "log",
            "--no-color",
            "--no-show-signature",
            "--format=%H%x1f%h%x1f%an%x1f%at%x1f%s%x1f%b%x1e",
            &range,
        ])?;
        let commits = parse_log(&String::from_utf8_lossy(&log));
        let theirs = self.theirs()?;
        let index = self.review_index();
        let tree = self.freeze(&index.0, &parent, paths, executable)?;
        let mut files = self.checked(&parent, &tree, theirs.as_ref(), &[])?;
        self.block(&mut files, Some(&index.0))?;
        let mut earlier = if commits.is_empty() {
            Vec::new()
        } else {
            // What others did and was merged here is online already. In a
            // light copy, much of it never came: looked at from there, it is
            // told from what this would take back of it.
            let from = theirs.as_ref().map_or(BASE, |theirs| &theirs.held);
            self.checked(from, &parent, theirs.as_ref(), &[])?
        };
        self.block(&mut earlier, Some(&index.0))?;
        let past = if commits.len() > 1 {
            self.past(&range, theirs.as_ref())?
        } else {
            Vec::new()
        };
        if let Some((path, why)) = files
            .iter()
            .chain(&earlier)
            .find_map(|f| Some((f.path.clone(), f.blocked?)))
        {
            return Err(Fault::Blocked(path, why));
        }
        // It would leave in clear, or without its content, all the same; or
        // over what nobody saw.
        let past_files = past.iter().flat_map(|p| &p.files);
        if let Some((path, why)) = past_files
            .filter_map(|f| Some((&f.path, f.blocked?)))
            .find(|(_, why)| matches!(why, Why::Lfs | Why::Filter | Why::Unseen))
        {
            return Err(Fault::Blocked(path.clone(), why));
        }
        let author = if files.is_empty() {
            if commits.is_empty() {
                return Err(Fault::Nothing);
            }
            None
        } else {
            if message.trim().is_empty() {
                return Err(Fault::NoMessage);
            }
            Some(self.identity().ok_or(Fault::NoIdentity)?)
        };
        let review = Review {
            dir: self.dir().to_path_buf(),
            parent,
            tree,
            files,
            earlier,
            past,
            commits,
            author,
            message: message.to_owned(),
            target,
            branch,
        };
        self.no_marks(&review)?;
        Ok(review)
    }

    /// The branches of the copy, and the commit each is at.
    pub(super) fn locals(&self) -> Result<Vec<(String, String)>, Fault> {
        let format = "--format=%(objectname) %(refname:lstrip=2)";
        let out = self.line(&["for-each-ref", format, "refs/heads"])?;
        Ok(out
            .lines()
            .filter_map(|l| l.split_once(' '))
            .map(|(id, name)| (name.to_owned(), id.to_owned()))
            .collect())
    }

    /// What each commit of `range` changes, those the host has apart.
    fn past(&self, range: &str, theirs: Option<&Theirs>) -> Result<Vec<Past>, Fault> {
        let format = "--format=%H%x1f%P%x1f%s%x1e";
        let mut args = vec!["log", "--no-color", "--no-show-signature", format, range];
        args.extend(["--not", "--remotes=origin"]);
        let out = self.ask(&args)?;
        let mut nothing = None;
        let mut past = Vec::new();
        for entry in String::from_utf8_lossy(&out).split('\x1e') {
            let fields: Vec<&str> = entry.trim_start().splitn(3, '\x1f').collect();
            let [commit, parents, subject] = fields[..] else {
                continue;
            };
            // Of a merge, all it brings: one of those sides may be from here.
            let from = match (parents.split(' ').next(), &nothing) {
                (Some(parent), _) if !parent.is_empty() => parent.to_owned(),
                (_, Some(tree)) => String::clone(tree),
                // A first commit has all its files.
                (_, None) => {
                    let mut c = self.git();
                    c.arg("mktree");
                    let tree = run_with_input(c, b"")?.stdout;
                    let tree = String::from_utf8_lossy(&tree).trim().to_owned();
                    nothing.insert(tree).clone()
                }
            };
            // Taken from the host as it was at one moment, and since by a
            // later merge: nobody here has to have seen it.
            let joined = self.joined_from_host(parents)?;
            let mut files = self.checked(&from, commit, theirs, &joined)?;
            // By the rules it had then.
            let index = self.review_index();
            self.index_of(&index.0, commit)?;
            self.block(&mut files, Some(&index.0))?;
            past.push(Past {
                subject: subject.to_owned(),
                files,
            });
        }
        Ok(past)
    }

    /// Refuses while something is not finished here.
    pub(super) fn idle(&self) -> Result<(), Fault> {
        if self.is_pending() {
            return Err(Fault::Pending);
        }
        if let Some(halfway) = self.halfway() {
            return Err(Fault::Halfway(halfway));
        }
        if self.is_busy() {
            return Err(Fault::Unfinished);
        }
        Ok(())
    }

    /// The branch the copy is on, or an empty name.
    pub(super) fn on(&self) -> String {
        match self.ground.on() {
            Some(name) => name["refs/heads/".len()..].to_owned(),
            None => self
                .line(&["symbolic-ref", "-q", "--short", "HEAD"])
                .unwrap_or_default(),
        }
    }

    /// The commit the copy is at, on its own branch.
    pub(super) fn head(&self) -> Result<String, Fault> {
        let on = self.on();
        if on != self.meta.branch {
            return Err(Fault::Switched(on));
        }
        self.line(&["rev-parse", "--verify", "HEAD^{commit}"])
    }

    /// Puts the content of `paths` in Git, over the commit `parent`, with an
    /// index of its own. Returns the tree this makes.
    fn freeze(
        &self,
        index: &Path,
        parent: &str,
        paths: &[PathBuf],
        executable: &[PathBuf],
    ) -> Result<String, Fault> {
        let mut changes = self.changed()?;
        changes.retain(|c| paths.contains(&c.path));
        for changed in &mut changes {
            if let Some(why) = changed.blocked {
                return Err(Fault::Blocked(changed.path.clone(), why));
            }
            if executable.contains(&changed.path) && changed.mode == Mode::File {
                changed.mode = Mode::Executable;
            }
        }
        let tree = self.snapshot(index, parent, &changes)?;
        if self.is_light() {
            self.only_chosen(parent, &tree, &changes)?;
        }
        Ok(tree)
    }

    /// The files that differ, those that never were on this computer being
    /// blocked, unless they are as in one of the versions `joined`.
    fn checked(
        &self,
        from: &str,
        to: &str,
        theirs: Option<&Theirs>,
        joined: &[Tree],
    ) -> Result<Vec<Changed>, Fault> {
        let (mut files, lacks) = self.compared(from, to)?;
        if let Some(theirs) = theirs {
            theirs.block(&mut files, &lacks, joined);
        }
        Ok(files)
    }

    /// Puts what `changes` tells, whatever keeps it from being published, in
    /// Git over the commit or the tree `parent`, with the index `index`, that
    /// is not the one of the person. Returns the tree this makes.
    pub(super) fn snapshot(
        &self,
        index: &Path,
        parent: &str,
        changes: &[Changed],
    ) -> Result<String, Fault> {
        Ok(self.snapshot_apart(index, parent, changes)?.0)
    }

    /// The same, and the large files that the person changed, or made: the
    /// tree has of them what `parent` has. Not one byte of a large file goes
    /// in Git: one that only holds its content is its pointer there.
    pub(super) fn snapshot_apart(
        &self,
        index: &Path,
        parent: &str,
        changes: &[Changed],
    ) -> Result<(String, HashSet<Vec<u8>>), Fault> {
        let on_index = |args: &[&str], input: &[u8]| self.on_index(index, args, input);
        let (mut gone, mut there) = (Vec::new(), Vec::<Vec<u8>>::new());
        let mut modes = HashMap::new();
        for changed in changes {
            let Some(path) = to_git(&changed.path) else {
                return Err(Fault::Blocked(changed.path.clone(), Why::Name));
            };
            if changed.change == Change::Deleted {
                gone.push(path);
            } else {
                modes.insert(path.clone(), changed.mode);
                there.push(path);
            }
        }
        let versions = self.versions_of(&there)?;
        let mut own = self.too_large(&there, &versions)?;
        let mut whole = Vec::new();
        for (path, held) in self.held_at(&versions)? {
            match (held, modes.get(&path)) {
                (Held::Whole(id), Some(mode)) if mode.is_file() => {
                    whole.push((path, Entry { mode: *mode, id }));
                }
                _ => drop(own.insert(path)),
            }
        }
        let pointers: HashSet<&Vec<u8>> = whole.iter().map(|(path, _)| path).collect();
        there.retain(|path| !own.contains(path) && !pointers.contains(path));
        modes.retain(|path, _| !own.contains(path) && !pointers.contains(path));
        if self.is_light() && !there.is_empty() {
            // Git reads the version it has of a text, to know how its lines
            // end, and stops when it misses it. Out of this index, it is a new
            // file for it, that has the same content and its kind from
            // `modes`.
            let had = self.tree(parent)?;
            let had = there.iter().filter_map(|path| had.get_key_value(path));
            gone.extend(self.unreadable(had)?);
        }
        // Those deleted first: a file can have taken the place of a folder.
        self.ground.index_without(index, parent, &gone)?;
        if !there.is_empty() {
            let args = ["update-index", "--add", "--remove", "--replace"];
            on_index(&[&args[..], &["-z", "--stdin"]].concat(), &ended(&there))?;
            // Not every disk holds the right to run, or a link: what was told
            // of it by hand is in the index of the person alone.
            let mut others = Vec::new();
            for (_, path, entry) in read_index(&on_index(&["ls-files", "-s", "-z"], &[])?) {
                if let Some(mode) = modes.get(path).filter(|m| **m != entry.mode) {
                    entry.with(*mode).write(0, path, &mut others);
                }
            }
            if !others.is_empty() {
                on_index(&["update-index", "-z", "--index-info"], &others)?;
            }
        }
        if !whole.is_empty() {
            let mut lines = Vec::new();
            for (path, entry) in &whole {
                entry.write(0, path, &mut lines);
            }
            on_index(&["update-index", "--replace", "-z", "--index-info"], &lines)?;
        }
        Ok((self.tree_of(index)?, own))
    }

    /// The files that differ between two commits, or trees.
    pub(super) fn compare(&self, from: &str, to: &str) -> Result<Vec<Changed>, Fault> {
        Ok(self.compared(from, to)?.0)
    }

    /// The same, and those of their contents that are not here.
    fn compared(&self, from: &str, to: &str) -> Result<(Vec<Changed>, HashSet<String>), Fault> {
        let raw = self.ask(&["diff-tree", "-r", "-z", "--raw", "--no-renames", from, to])?;
        let mut fields = raw.split(|b| *b == 0);
        let (mut found, mut names) = (Vec::new(), Vec::new());
        while let (Some(head), Some(path)) = (fields.next(), fields.next()) {
            // `:100644 100755 <hash> <hash> M`
            let head = String::from_utf8_lossy(head);
            let head: Vec<&str> = head.trim_start_matches(':').split(' ').collect();
            let [was, is, before, after, _] = head[..] else {
                continue;
            };
            let (was, is) = (Mode::read(was), Mode::read(is));
            let kind = |m: Mode| match m {
                Mode::Executable => Mode::File,
                m => m,
            };
            let change = match (was, is) {
                (None, _) => Change::Added,
                (_, None) => Change::Deleted,
                (Some(a), Some(b)) if kind(a) != kind(b) => Change::TypeChanged,
                _ => Change::Modified,
            };
            let mode = is.or(was).unwrap_or(Mode::File);
            names.push(path);
            found.push(Changed {
                path: from_git(path).unwrap_or_default(),
                change,
                mode,
                binary: false,
                blocked: (mode == Mode::Submodule).then_some(Why::Submodule),
                before: was.map(|_| before.to_owned()),
                after: is.map(|_| after.to_owned()),
                before_size: None,
                after_size: None,
            });
        }
        // The rest is in the contents themselves: of a light copy, only those
        // that are here can be asked for.
        let lacks = self.missing(&found)?;
        let counts = if self.is_light() {
            let (from, to) = self.trees_here(&found, &lacks)?;
            self.counts(&from, &to)?
        } else {
            self.counts(from, to)?
        };
        let sizes = self.sizes(&found, &lacks)?;
        let binary: HashSet<&[u8]> = counts
            .split(|b| *b == 0)
            .filter_map(|l| l.strip_prefix(b"-\t-\t"))
            .collect();
        for (f, name) in found.iter_mut().zip(names) {
            f.binary = binary.contains(name);
            let size = |id: &Option<String>| id.as_ref().and_then(|i| sizes.get(i).copied());
            (f.before_size, f.after_size) = (size(&f.before), size(&f.after));
        }
        Ok((found, lacks))
    }

    /// How many lines each file that differs has of its own, as Git tells it.
    fn counts(&self, from: &str, to: &str) -> Result<Vec<u8>, Fault> {
        self.ask(&[
            "diff-tree",
            "-r",
            "-z",
            "--numstat",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            from,
            to,
        ])
    }

    /// The size of each content the files name, but for those of `lacks`.
    fn sizes(
        &self,
        files: &[Changed],
        lacks: &HashSet<String>,
    ) -> Result<HashMap<String, u64>, Fault> {
        let ids: Vec<&String> = files
            .iter()
            .filter(|f| f.mode != Mode::Submodule)
            .flat_map(|f| f.before.iter().chain(&f.after))
            .filter(|id| !lacks.contains(*id))
            .collect();
        self.sizes_of(ids.into_iter().map(String::as_str))
    }

    /// The size of each of these contents.
    pub(super) fn sizes_of<'a>(
        &self,
        ids: impl Iterator<Item = &'a str>,
    ) -> Result<HashMap<String, u64>, Fault> {
        let learned = self.ground.here();
        let mut sizes = HashMap::new();
        let mut input = String::new();
        for id in ids {
            match learned.size(id) {
                Some(size) => drop(sizes.insert(id.to_owned(), size)),
                None => input.extend([id, "\n"]),
            }
        }
        if !input.is_empty() {
            let mut c = self.git();
            c.args(["cat-file", SIZES]);
            sizes.extend(learned.sizes(&run_with_input(c, input.as_bytes())?.stdout));
        }
        Ok(sizes)
    }

    /// Sends what the person agreed to, once: again only when Git said that
    /// nothing left, for want of a content. When the answer is lost, the
    /// host is asked what it has, and nothing is sent again.
    pub fn publish(&mut self, confirmed: Confirmed, access: &Access, on: OnProgress) -> Sent {
        self.send(confirmed.0, access, on)
            .unwrap_or_else(Sent::NotSent)
    }

    fn send(&mut self, review: Review, access: &Access, on: OnProgress) -> Result<Sent, Fault> {
        if self.is_pending() {
            return Err(Fault::Pending);
        }
        if let Some(halfway) = self.halfway() {
            return Err(Fault::Halfway(halfway));
        }
        if review.dir != self.dir() || self.head()? != review.parent {
            return Err(Fault::Changed);
        }
        self.all_settled()?;
        let new = matches!(review.target, Target::New(_));
        let known = if new {
            self.line(&["rev-parse", "--verify", BASE])?
        } else {
            // Asked first: a branch deleted on the host would be made again
            // without a word.
            match self.on_host(&review.branch, access, on)? {
                None => return Ok(Sent::Gone),
                // Moved back, it does not have the commits the copy started
                // from any more: they would go there again without a word.
                Some(there)
                    if !self.is_behind(&self.held()?, &there)
                        || !self.is_behind(&there, &review.parent) =>
                {
                    return Ok(Sent::Moved);
                }
                Some(there) => there,
            }
        };
        let commit = if review.files.is_empty() {
            review.parent.clone()
        } else {
            self.commit(&review)?
        };
        self.ask(&["update-ref", PENDING, &commit])?;
        self.meta.pending = Some(Pending {
            commit: commit.clone(),
            parent: known,
            branch: review.branch.clone(),
            new,
            arrived: false,
        });
        if let Err(e) = self.save() {
            self.forget();
            return Err(e);
        }
        let to = format!("refs/heads/{}", review.branch);
        let mut push = |asks_first: bool| -> Result<Verdict, Fault> {
            let mut c = armed(self.git(), self.address(), access)?;
            if asks_first {
                ask_first(&mut c);
            }
            c.args(push_args(self.address().url(), &commit, &to, new));
            let said = long(c, access, Step::Sending, on)?;
            let out = access.mask(&String::from_utf8_lossy(&said.out));
            Ok(verdict(&out, &said.err, &to, self.address()))
        };
        let mut said = push(false);
        if self.is_light() && said == Ok(Verdict::Restarted) {
            // Nothing left. Not at once: it asks the host one thing more, and
            // the first Git that knew how to do it did not over HTTP.
            said = push(true);
        }
        let said = match said {
            Ok(said) => said,
            // Stopped on the way: the host may have it all.
            Err(Fault::Cancelled) => return Ok(Sent::Unsure(Some(Fault::Cancelled))),
            Err(e) => {
                self.forget();
                return Err(e);
            }
        };
        let sent = match said {
            Verdict::Sent => return Ok(self.finish_or_say(true)),
            Verdict::Unknown => {
                let ended = self.ended(true, access, on);
                return Ok(ended.unwrap_or(Sent::Unsure(None)));
            }
            Verdict::Rejected if new => Sent::NameTaken(review.branch),
            Verdict::Rejected => Sent::Moved,
            Verdict::Clash(words) => self.clash(words, access, on),
            Verdict::Protected(words) => Sent::Protected(words),
            Verdict::Restarted if self.is_light() => self.behind(access, on),
            Verdict::Restarted => Sent::Restarted,
            Verdict::NotSent(fault) => Sent::NotSent(fault),
        };
        self.forget();
        Ok(sent)
    }

    /// Why a light copy could not send: the host lost the version it started
    /// from, or has it under what others published since.
    fn behind(&self, access: &Access, on: OnProgress) -> Sent {
        match self.is_known(BASE, access, on) {
            Ok(true) => Sent::Behind,
            Ok(false) => Sent::Restarted,
            Err(fault) => Sent::NotSent(fault),
        }
    }

    /// Whether the host still has a commit, wherever it is. It alone comes, in
    /// a repository thrown away after.
    fn is_known(&self, commit: &str, access: &Access, on: OnProgress) -> Result<bool, Fault> {
        let commit = self.line(&["rev-parse", "--verify", commit])?;
        let folder = self.asking()?;
        let mut c = armed(self.git_asking(&folder), self.address(), access)?;
        // The one where a commit can be asked for by its name.
        give(&mut c, &[("protocol.version".to_owned(), "2")]);
        c.args(["fetch", "--progress", "--no-tags", "--no-write-fetch-head"])
            .args(["--no-auto-maintenance", "--filter=tree:0", "--depth=1"])
            .args(["--", self.address().url(), &commit]);
        let said = long(c, access, Step::Asking, on)?;
        if said.ok {
            Ok(true)
        } else if said.err.contains("not our ref") {
            Ok(false)
        } else {
            Err(fault(&said.err, self.address()))
        }
    }

    /// The commit a branch is at on the host, if it is there.
    pub(super) fn on_host(
        &self,
        branch: &str,
        access: &Access,
        on: OnProgress,
    ) -> Result<Option<String>, Fault> {
        match list(self.address(), access, on) {
            Ok(remote) => Ok(remote.commit(branch).map(str::to_owned)),
            Err(Fault::Empty) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Whether `commit` is one the copy has, and `of` follows it.
    pub(super) fn is_behind(&self, commit: &str, of: &str) -> bool {
        self.ask(&["merge-base", "--is-ancestor", commit, of])
            .is_ok()
    }

    /// Makes the commit of a review, with the message as it was typed and
    /// nothing added.
    fn commit(&self, review: &Review) -> Result<String, Fault> {
        let mut c = self.git();
        c.args(["-c", "i18n.commitEncoding=UTF-8", "commit-tree"])
            .args([&review.tree, "-p", &review.parent]);
        let signs = self
            .line(&["config", "--type=bool", "--default=false", "commit.gpgSign"])
            .is_ok_and(|v| v == "true");
        if signs {
            c.arg("-S");
        }
        c.args(["-F", "-"]);
        let out = run_with_input(c, review.message.as_bytes())?;
        let commit = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if is_commit(&commit) {
            Ok(commit)
        } else {
            Err(Fault::Git(commit))
        }
    }

    /// The host could not write the branch: because another one is there, or
    /// for a reason of its own.
    fn clash(&self, words: String, access: &Access, on: OnProgress) -> Sent {
        let (Some(pending), Ok(remote)) =
            (self.meta.pending.as_ref(), list(self.address(), access, on))
        else {
            return Sent::NotSent(Fault::Refused(words));
        };
        if pending.new
            && let Some(taken) = clashes(&remote, &pending.branch)
        {
            return Sent::NameTaken(taken.to_owned());
        }
        if !pending.new && remote.commit(&pending.branch) != Some(pending.parent.as_str()) {
            return Sent::Moved;
        }
        Sent::NotSent(Fault::Refused(words))
    }

    /// Asks the host how a publication ended, when the answer was lost or
    /// VYRON was closed. Nothing is sent. None when there is nothing to know.
    pub fn settle(&mut self, access: &Access, on: OnProgress) -> Option<Sent> {
        self.ended(false, access, on)
    }

    /// How the last publication ended. `now`: it was sent a moment ago, and
    /// nobody had the time to do anything of it.
    fn ended(&mut self, now: bool, access: &Access, on: OnProgress) -> Option<Sent> {
        let pending = self.meta.pending.clone()?;
        if pending.arrived {
            return Some(self.finish_or_say(true));
        }
        let remote = match list(self.address(), access, on) {
            Ok(remote) => Some(remote),
            Err(Fault::Empty) => None,
            Err(e) => return Some(Sent::Unsure(Some(e))),
        };
        let there = remote.as_ref().and_then(|r| r.commit(&pending.branch));
        let sent = match there {
            Some(id) if id == pending.commit => return Some(self.finish_or_say(true)),
            None if pending.new => {
                let merged = match &remote {
                    Some(remote) if !now => self.merged(remote, &pending, access, on),
                    _ => Ok(Some(false)),
                };
                match merged {
                    Ok(Some(true)) => return Some(self.finish_or_say(false)),
                    Ok(Some(false)) => Sent::NotSent(Fault::Lost),
                    Ok(None) => return Some(Sent::Unsure(None)),
                    Err(e) => return Some(Sent::Unsure(Some(e))),
                }
            }
            None => Sent::Gone,
            Some(id) if id == pending.parent => {
                if pending.new {
                    Sent::NameTaken(pending.branch)
                } else {
                    Sent::NotSent(Fault::Lost)
                }
            }
            // Someone went on from there, or it is something else.
            Some(id) => {
                return Some(
                    match self.has_it(&pending.branch, id, &pending, access, on) {
                        Ok(true) => self.finish_or_say(true),
                        Ok(false) => Sent::Unsure(None),
                        Err(e) => Sent::Unsure(Some(e)),
                    },
                );
            }
        };
        self.forget();
        Some(sent)
    }

    /// Whether a new branch the host does not have was there, and was merged
    /// then deleted since, as many projects do. None when it cannot be told:
    /// only a project where nothing moved tells that it never came.
    fn merged(
        &self,
        remote: &Remote,
        pending: &Pending,
        access: &Access,
        on: OnProgress,
    ) -> Result<Option<bool>, Fault> {
        let own = self.meta.branch.as_str();
        let mut names = vec![own];
        if remote.default != own {
            names.push(&remote.default);
        }
        let mut told = true;
        for name in names {
            let there = remote.commit(name);
            if name == own && there == Some(pending.parent.as_str()) {
                continue;
            }
            told = false;
            if let Some(there) = there
                && self.has_it(name, there, pending, access, on)?
            {
                return Ok(Some(true));
            }
        }
        Ok(told.then_some(false))
    }

    /// Whether the commit `there`, that the branch `branch` of the host is
    /// at, has every published file as it was sent.
    fn has_it(
        &self,
        branch: &str,
        there: &str,
        pending: &Pending,
        access: &Access,
        on: OnProgress,
    ) -> Result<bool, Fault> {
        const SEEN: &str = "refs/vyron/seen";
        // Not brought again when it is here: at this depth, Git would forget
        // what comes before it.
        if !self.has_whole(there) {
            self.fetch(branch, SEEN, access, on)?;
            let _ = self.ground.forget(SEEN);
        }
        let names = |a: &str, b: &str| -> Result<Vec<Vec<u8>>, Fault> {
            let out = self.ask(&["diff-tree", "-r", "-z", "--name-only", "--no-renames", a, b])?;
            Ok(out
                .split(|b| *b == 0)
                .filter(|p| !p.is_empty())
                .map(<[u8]>::to_vec)
                .collect())
        };
        let other = names(&pending.commit, there)?;
        let sent = names(&pending.parent, &pending.commit)?;
        // Commits that change no file leave no trace to look for.
        Ok(!sent.is_empty() && !sent.iter().any(|p| other.contains(p)))
    }

    /// The person looked at the host, and says whether the last publication
    /// is there. For when it cannot be told. When it is, what was published.
    pub fn decide(&mut self, sent: bool) -> Result<Option<Published>, Fault> {
        let Some(pending) = &self.meta.pending else {
            return Ok(None);
        };
        // The host itself said it before: the copy may be halfway.
        if sent || pending.arrived {
            return self.finish(true).map(Some);
        }
        self.forget();
        Ok(None)
    }

    /// Nothing was sent: the copy is as before.
    fn forget(&mut self) {
        self.meta.pending = None;
        // Were it not written, the host would be asked again next time, and
        // would say the same.
        let _ = self.save();
        let _ = self.ground.forget(PENDING);
    }

    fn finish_or_say(&mut self, online: bool) -> Sent {
        match self.finish(online) {
            Ok(done) => Sent::Done(done),
            // It is there, but the copy could not follow: next time.
            Err(e) => Sent::Unsure(Some(e)),
        }
    }

    /// Frees the name of the branch `to` for `commit`, and lets go of the
    /// branch the copy was on. What the person did there since the review is
    /// in no commit sent: it stays, on a branch of its own. Returns the
    /// names of those branches.
    fn make_way(&self, to: &str, commit: &str) -> Result<Vec<String>, Fault> {
        let own = &self.meta.branch;
        let locals = self.locals()?;
        let mut names: Vec<String> = locals.iter().map(|(name, _)| name.clone()).collect();
        let (mut kept, mut saves, mut leaves) = (Vec::new(), String::new(), String::new());
        let mut keep = |name: &str, id: &str| {
            // Done again after a stop, or on a branch the person made: there
            // already.
            let stays = |n: &str| n != own && in_the_way([&n.to_owned()], to).is_none();
            if let Some((there, _)) = locals.iter().find(|(n, i)| i == id && stays(n)) {
                kept.push(there.clone());
                return;
            }
            let name = free_name(name, to, &names);
            saves.push_str(&format!("create refs/heads/{name} {id}\n"));
            names.push(name.clone());
            kept.push(name);
        };
        for (name, id) in &locals {
            let mine = name == own || name == to;
            if !mine && in_the_way([name], to).is_none() {
                continue;
            }
            if !mine || !self.is_behind(id, commit) {
                keep(name, id);
            }
            if name != to {
                leaves.push_str(&format!("delete refs/heads/{name} {id}\n"));
            }
        }
        // On no branch at all, the commits have no other name.
        if self.line(&["symbolic-ref", "-q", "HEAD"]).is_err() {
            let id = self.line(&["rev-parse", "--verify", "HEAD^{commit}"])?;
            let named = locals.iter().any(|(_, i)| *i == id);
            if !named && !self.is_behind(&id, commit) {
                keep(own, &id);
            }
        }
        let change = |text: &str| -> Result<(), Fault> {
            let mut c = self.git();
            c.args(["update-ref", "--stdin"]);
            run_with_input(c, text.as_bytes())?;
            Ok(())
        };
        // First what keeps the work; and a branch that moves right now is
        // not let go.
        change(&saves)?;
        self.ask(&["update-ref", "--no-deref", "HEAD", commit])?;
        change(&leaves)?;
        Ok(kept)
    }

    /// Has the settings of the copy name the branch it is on, for the Git of
    /// the person.
    pub(super) fn set_branch(&self, branch: &str) -> Result<(), Fault> {
        let here = format!("refs/heads/{branch}");
        let fetched = format!("+{here}:refs/remotes/origin/{branch}");
        let wanted = [
            (format!("branch.{branch}.remote"), "origin"),
            (format!("branch.{branch}.merge"), &here),
            ("remote.origin.fetch".to_owned(), &fetched),
        ];
        // Most often, they do already. When it cannot be told, they are set.
        let said = ["config", "-z", "--get-regexp", r"^(branch|remote)\."];
        let said = self.ask(&said).unwrap_or_default();
        let said = String::from_utf8_lossy(&said);
        for (key, value) in &wanted {
            let mut had = said.split('\0').filter_map(|entry| entry.split_once('\n'));
            // The last one counts.
            if had.rfind(|(name, _)| name == key) != Some((key, value)) {
                self.set(key, value)?;
            }
        }
        Ok(())
    }

    /// The host has the commit: the copy goes on from it, on its branch. The
    /// files are not touched. Done again after a stop, it ends the same.
    /// `online`: the branch is still there.
    fn finish(&mut self, online: bool) -> Result<Published, Fault> {
        let Some(pending) = &mut self.meta.pending else {
            return Err(Fault::Nothing);
        };
        // Known from now on, whatever happens to that branch on the host.
        pending.arrived = true;
        let pending = pending.clone();
        self.save()?;
        let Pending {
            commit,
            parent,
            branch,
            ..
        } = pending;
        let here = format!("refs/heads/{branch}");
        let there = format!("refs/remotes/origin/{branch}");
        // On no branch for a moment: the old one leaves its name first, as
        // `fix` and `fix/login` cannot both be there.
        let kept = self.make_way(&branch, &commit)?;
        if self.meta.branch != branch {
            let old = format!("refs/remotes/origin/{}", self.meta.branch);
            let _ = self.ground.forget(&old);
        }
        self.ask(&["update-ref", &here, &commit])?;
        self.ask(&["update-ref", &there, &commit])?;
        self.ask(&["symbolic-ref", "HEAD", &here])?;
        self.set_branch(&branch)?;
        // What was published is not a change any more; what else the person
        // staged stays so.
        let sent = self.ask(&[
            "diff-tree",
            "-r",
            "-z",
            "--name-only",
            "--no-renames",
            &parent,
            &commit,
        ])?;
        self.parts_follow(&parent, &commit)?;
        // One that is marked did not change here, and an old Git would take
        // its mark away: it would then be told as deleted.
        let not_here = self.skipped()?;
        let back = sent.split(|b| *b == 0).filter(|p| !p.is_empty());
        let back: Vec<&[u8]> = back.filter(|p| !not_here.contains(*p)).collect();
        if !back.is_empty() {
            let mut c = self.git();
            c.args(["reset", "-q", "--pathspec-from-file=-"])
                .arg("--pathspec-file-nul");
            run_with_input(c, &ended(&back))?;
            // It says no when a file is changed: only the dates matter.
            let _ = self.ask(&["update-index", "-q", "--refresh"]);
        }
        self.ask(&["update-ref", BASE, &commit])?;
        self.meta.branch = branch.clone();
        self.meta.pending = None;
        // Others can see it now: what was brought in is not undone any more.
        self.meta.settling = None;
        // The person ticked them: they are files as any other from now on.
        for path in sent.split(|b| *b == 0) {
            self.meta.unticked.remove(&spelled(path));
        }
        self.save()?;
        let _ = self.ground.forget(PENDING);
        let first = self.default_branch();
        Ok(Published {
            propose: (online && branch != first)
                .then(|| self.address().propose_page(first, &branch))
                .flatten(),
            page: online
                .then(|| self.address().branch_page(&branch))
                .flatten(),
            commit,
            branch,
            kept,
        })
    }
}

/// The branch of the host that keeps it from having a new one of this name.
fn clashes<'a>(remote: &'a Remote, branch: &str) -> Option<&'a str> {
    in_the_way(&remote.branches, branch)
}

/// Among `names`, the one that keeps a branch `wanted` from being beside it:
/// the same, or `fix` for `fix/login`, or the other way.
pub(super) fn in_the_way<'a>(
    names: impl IntoIterator<Item = &'a String>,
    wanted: &str,
) -> Option<&'a str> {
    let above = |a: &str, b: &str| a.strip_prefix(b).is_some_and(|r| r.starts_with('/'));
    names
        .into_iter()
        .map(String::as_str)
        .find(|n| *n == wanted || above(n, wanted) || above(wanted, n))
}

/// A name for the branch that keeps what was on `name`: `fix/login` gives
/// `fix-login-saved`, then `fix-login-saved-2`. It can be beside `to` and all
/// of `names`.
pub(super) fn free_name(name: &str, to: &str, names: &[String]) -> String {
    let base = format!("{}-saved", name.replace('/', "-"));
    let mut n = 1;
    loop {
        let name = match n {
            1 => base.clone(),
            n => format!("{base}-{n}"),
        };
        if name != to && in_the_way(names, &name).is_none() {
            return name;
        }
        n += 1;
    }
}

/// What a push is given to send `commit` to the branch `to`. Nothing here can
/// replace what the host has.
fn push_args(url: &str, commit: &str, to: &str, new: bool) -> Vec<String> {
    let mut args: Vec<String> = [
        "push",
        "--porcelain",
        "--progress",
        "--no-verify",
        "--no-follow-tags",
        "--recurse-submodules=no",
    ]
    .map(str::to_owned)
    .to_vec();
    if new {
        // Nothing expected there: refused if the branch exists. This is the
        // only use of this option, and it never replaces anything.
        args.push(format!("--force-with-lease={to}:"));
    }
    args.extend(["--".to_owned(), url.to_owned(), format!("{commit}:{to}")]);
    args
}

/// Reads what `git push --porcelain` said of the branch `to`.
fn verdict(out: &str, err: &str, to: &str, address: &Address) -> Verdict {
    let ending = format!(":{to}");
    let line = out.lines().find_map(|l| {
        let mut parts = l.splitn(3, '\t');
        let (flag, names, said) = (parts.next()?, parts.next()?, parts.next()?);
        names.ends_with(&ending).then_some((flag, said))
    });
    let Some((flag, said)) = line else {
        // Before anything was sent, Git says it could not even begin. What
        // the host has it print does not count.
        let own: String = err
            .lines()
            .filter(|l| !l.trim_start().starts_with("remote:"))
            .map(|l| format!("{l}\n"))
            .collect();
        let never = [
            "unable to access",
            "could not read Username",
            "could not read Password",
            "Authentication failed",
            "Could not read from remote repository",
            "' not found",
            "rate limited by '",
        ];
        // For a web page, Git tries another way to send, with a program that
        // first asks whether it can lock, and that some Gits come without. No
        // page gives a lock, and many servers refuse the question itself.
        // Said alone, that this program failed proves nothing: it may have
        // written there before.
        let never_began = [
            "no DAV locking support on",
            "Cannot access URL",
            "Unable to start PROPFIND request on",
            "'http-push' is not a git command",
        ];
        let page = NOT_A_PROJECT.iter().any(|w| own.contains(w))
            || own.contains("git-http-push failed") && never_began.iter().any(|w| own.contains(w));
        return if page {
            Verdict::NotSent(Fault::Page)
        } else if never.iter().any(|w| own.contains(w)) {
            Verdict::NotSent(fault(err, address))
        } else {
            Verdict::Unknown
        };
    };
    if flag != "!" {
        return Verdict::Sent;
    }
    if said.starts_with("[rejected]") {
        return Verdict::Rejected;
    }
    if !said.starts_with("[remote rejected]") {
        return Verdict::Unknown;
    }
    // A content that is not on this computer was looked for: the host does not
    // have the commit the copy started from, and was sent nothing.
    let own = |line: &&str| !line.trim_start().starts_with("remote:");
    if err.lines().filter(own).any(|l| l.contains(NOT_HERE)) {
        return Verdict::Restarted;
    }
    let reason = said
        .split_once('(')
        .map_or(said, |(_, r)| r.trim_end().trim_end_matches(')'));
    // The copy has no history: the host must have the commit it started from.
    if reason.contains("shallow update not allowed") {
        return Verdict::Restarted;
    }
    let words = host_words(err, reason);
    let low = words.to_lowercase();
    let has = |list: &[&str]| list.iter().any(|w| low.contains(w));
    if has(&[
        "protected branch",
        "is protected",
        "must be made through a pull request",
        "must use a pull request",
        "permission denied to update branch",
        // Bitbucket on a server of a company.
        "can only be modified through pull requests",
    ])
        // Azure DevOps, for a right that is missing. When it is that of making
        // a branch, another one would not help.
        || (has(&["tf401027"]) && !has(&["createbranch"]))
        // Such a rule can also refuse what is sent, and not where it goes.
        || (has(&["repository rule violations"]) && !has(&["secret"]))
    {
        Verdict::Protected(words)
    } else if has(&[
        "cannot lock ref",
        // The same, since 2.50.
        "refname conflict",
        "failed to update ref",
        "reference already exists",
        "incorrect old value",
        // Azure DevOps, when others published meanwhile.
        "tf401028",
    ]) {
        Verdict::Clash(words)
    } else {
        Verdict::NotSent(Fault::Refused(words))
    }
}

/// The most lines shown of what a host says.
const MOST_WORDS: usize = 20;

/// What the host said, then its reason.
fn host_words(err: &str, reason: &str) -> String {
    let mut lines: Vec<String> = err
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix("remote:"))
        .map(|l| l.chars().filter(|c| !c.is_control()).collect::<String>())
        .map(|l| l.trim().to_owned())
        .filter(|l| !l.is_empty())
        .take(MOST_WORDS)
        .collect();
    if !lines.iter().any(|l| l.contains(reason)) {
        lines.push(reason.to_owned());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host() -> Address {
        Address::parse("https://git.example.com/nora/app").unwrap()
    }

    fn said(line: &str, err: &str) -> Verdict {
        let out = format!("To https://git.example.com/nora/app.git\n{line}\nDone\n");
        verdict(&out, err, "refs/heads/fix", &host())
    }

    #[test]
    fn reads_how_a_push_ended() {
        let id = "1".repeat(40);
        let line = |flag: &str, said: &str| format!("{flag}\t{id}:refs/heads/fix\t{said}");
        assert_eq!(said(&line("*", "[new branch]"), ""), Verdict::Sent);
        assert_eq!(said(&line(" ", "1111111..2222222"), ""), Verdict::Sent);
        for why in ["stale info", "fetch first", "non-fast-forward"] {
            let l = line("!", &format!("[rejected] ({why})"));
            assert_eq!(said(&l, ""), Verdict::Rejected);
        }
        let l = line("!", "[remote rejected] (protected branch hook declined)");
        assert_eq!(
            said(
                &l,
                "remote: error: GH006: Protected branch update failed.   \nremote:\n"
            ),
            Verdict::Protected(
                "error: GH006: Protected branch update failed.\nprotected branch hook declined"
                    .into()
            )
        );
        let l = line("!", "[remote rejected] (pre-receive hook declined)");
        assert_eq!(
            said(&l, "remote: \u{1b}[31mA key is in this file\n"),
            Verdict::NotSent(Fault::Refused(
                "[31mA key is in this file\npre-receive hook declined".into()
            ))
        );
        assert!(matches!(
            said(&line("!", "[remote rejected] (failed to update ref)"), ""),
            Verdict::Clash(_)
        ));
        // As the last versions of Git say it.
        for why in ["refname conflict", "incorrect old value provided"] {
            let l = line("!", &format!("[remote rejected] ({why})"));
            assert!(matches!(said(&l, ""), Verdict::Clash(_)), "{why}");
        }
        // Of the copy, that has no history.
        let l = line("!", "[remote rejected] (shallow update not allowed)");
        assert_eq!(said(&l, ""), Verdict::Restarted);
        // Of a light one: a content that was never here was looked for. What
        // the host prints does not count.
        let l = line("!", "[remote rejected] (unpacker error)");
        let lost = "fatal: transport 'vyron-file-not-downloaded' not allowed";
        assert_eq!(said(&l, lost), Verdict::Restarted);
        let other = said(&l, &format!("remote: {lost}"));
        assert!(matches!(other, Verdict::NotSent(Fault::Refused(_))));
        // The rules of the large sites, for a branch.
        let l = line(
            "!",
            "[remote rejected] (push declined due to repository rule violations)",
        );
        for words in [
            "Changes must be made through a pull request.",
            "error: GH013: Repository rule violations found for refs/heads/fix.",
            "Cannot update this protected ref: main is protected",
        ] {
            let answer = said(&l, &format!("remote: {words}\n"));
            assert!(matches!(answer, Verdict::Protected(_)), "{words}");
        }
        // And for what is in the files: another branch would not help.
        let words = "remote: - Push cannot contain secrets\n";
        let answer = said(&l, words);
        assert!(matches!(answer, Verdict::NotSent(Fault::Refused(_))));
        // Of another branch: it says nothing of this one.
        let other = format!("*\t{id}:refs/heads/other/refs/heads\t[new branch]");
        assert_eq!(said(&other, ""), Verdict::Unknown);
    }

    #[test]
    fn reads_the_refusals_of_bitbucket_and_azure() {
        let id = "1".repeat(40);
        let refused = |reason: &str, words: &str| {
            let line = format!("!\t{id}:refs/heads/fix\t[remote rejected] ({reason})");
            said(&line, words)
        };
        let hook = "pre-receive hook declined";
        for (reason, words) in [
            (hook, "remote: permission denied to update branch develop\n"),
            (
                hook,
                "remote: Branch refs/heads/fix can only be modified through pull requests.\n",
            ),
            (
                "TF402455: Pushes to this branch are not permitted; you must use a pull \
                 request to update this branch.",
                "",
            ),
            // The right to write there, or the branch is locked.
            (
                "TF401027: You need the Git 'GenericContribute' permission to perform this \
                 action. Details: identity 'nora', scope 'branch'.",
                "",
            ),
        ] {
            let answer = refused(reason, words);
            assert!(matches!(answer, Verdict::Protected(_)), "{answer:?}");
        }
        // Another branch would be refused too: the words of the host are what
        // helps.
        for reason in [
            "TF401027: You need the Git 'CreateBranch' permission to perform this action.",
            "VS403658: The push was rejected because it holds a file that is too large.",
            hook,
        ] {
            let why = Fault::Refused(reason.into());
            assert_eq!(refused(reason, ""), Verdict::NotSent(why));
        }
        let moved = "TF401028: The reference 'refs/heads/fix' has already been updated by \
                     another client, so you cannot update it. Please try again.";
        assert_eq!(refused(moved, ""), Verdict::Clash(moved.into()));
    }

    #[test]
    fn nothing_is_ever_forced() {
        let to = "refs/heads/fix";
        for new in [false, true] {
            let args = push_args("https://git.example.com/app", "1234", to, new);
            for arg in &args {
                let forced = arg == "--force" || arg == "-f" || arg.starts_with('+');
                assert!(!forced && !arg.contains(":+"), "{args:?}");
                // With an empty value, it only says that nothing is there.
                let lease = arg.starts_with("--force-");
                assert!(!lease || new && arg == "--force-with-lease=refs/heads/fix:");
            }
            assert_eq!(args.iter().any(|a| a.starts_with("--force")), new);
            assert_eq!(args.last().unwrap(), "1234:refs/heads/fix");
        }
    }

    #[test]
    fn a_push_that_never_began_is_told_from_one_cut() {
        let to = "refs/heads/fix";
        let url = "https://git.example.com/nora/app.git/";
        let refused =
            format!("fatal: unable to access '{url}': The requested URL returned error: 403");
        assert_eq!(
            verdict("", &refused, to, &host()),
            Verdict::NotSent(Fault::Forbidden)
        );
        for busy in [
            refused.replace("403", "429"),
            format!("fatal: rate limited by '{url}', please try again later"),
        ] {
            let answer = verdict("", &busy, to, &host());
            assert_eq!(answer, Verdict::NotSent(Fault::Busy), "{busy}");
        }
        // The page of Azure DevOps where one signs in.
        let azure = Address::parse("https://dev.azure.com/nora/Web/_git/app").unwrap();
        let sent = refused.replace("403", "302");
        assert_eq!(
            verdict("", &sent, to, &azure),
            Verdict::NotSent(Fault::SignIn)
        );
        for cut in [
            "error: RPC failed; HTTP 502 curl 22 The requested URL returned error: 502",
            "error: RPC failed; HTTP 429 curl 22 The requested URL returned error: 429",
            "fatal: the remote end hung up unexpectedly",
            // Words of the host prove nothing.
            "remote: fatal: unable to access 'x': error: 403\nfatal: the remote end hung up",
        ] {
            assert_eq!(verdict("", cut, to, &host()), Verdict::Unknown, "{cut}");
        }
    }

    #[test]
    fn a_push_answered_by_a_page_never_began() {
        let to = "refs/heads/fix";
        let url = "https://git.example.com/nora/app.git/";
        let locks = format!("error: no DAV locking support on {url}");
        let failed = "fatal: git-http-push failed";
        for page in [
            format!("{locks}\n{failed}\n"),
            // To the same question, a refusal: 405, 501, 403…
            format!("error: Cannot access URL {url}, return code 22\n{failed}\n"),
            format!("git: 'http-push' is not a git command. See 'git --help'.\n{failed}\n"),
            format!("fatal: {url}info/refs not valid: is this a git repository?\n"),
            format!(
                "fatal: {url}info/refs not valid: could not determine hash algorithm; \
                 is this a git repository?\n"
            ),
        ] {
            let answer = verdict("", &page, to, &host());
            assert_eq!(answer, Verdict::NotSent(Fault::Page), "{page}");
        }
        for cut in [
            // It can have written there before it failed.
            failed.to_owned(),
            locks.clone(),
            format!("error: Cannot access URL {url}, return code 22\n"),
            // Words of the host prove nothing.
            format!("remote: {locks}\n{failed}\n"),
        ] {
            assert_eq!(verdict("", &cut, to, &host()), Verdict::Unknown, "{cut}");
        }
    }

    #[test]
    fn two_branches_that_cannot_both_be_there() {
        let address = super::super::Address::parse("https://git.example.com/nora/app").unwrap();
        let remote = Remote {
            address,
            default: "main".into(),
            branches: vec!["main".into(), "fix/login".into()],
            commits: Vec::new(),
        };
        for (name, taken) in [
            ("main", "main"),
            ("fix", "fix/login"),
            ("fix/login/again", "fix/login"),
        ] {
            assert_eq!(clashes(&remote, name), Some(taken), "{name}");
        }
        for name in ["fix/other", "maine", "fixes"] {
            assert_eq!(clashes(&remote, name), None, "{name}");
        }
    }

    #[test]
    fn what_is_kept_has_a_name_of_its_own() {
        let names = |list: &[&str]| -> Vec<String> { list.iter().map(|n| n.to_string()).collect() };
        assert_eq!(free_name("main", "fix", &names(&["main"])), "main-saved");
        let there = names(&["fix/login", "fix-login-saved", "fix-login-saved-2/x"]);
        assert_eq!(free_name("fix/login", "fix", &there), "fix-login-saved-3");
        assert_eq!(free_name("a", "a-saved", &names(&["a"])), "a-saved-2");
    }
}
