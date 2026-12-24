//! Putting the work back as it was before a taking in, and forth again; and
//! the work put aside that is nowhere else.
//!
//! It is a taking in the other way, with the same journal: the folder as it
//! is now is copied aside first, then goes to the copy put aside before, to
//! the byte. Nothing is worked out, so no rule of the project is asked.
//!
//! A file that Git ignores there is not deleted, as it does itself: it was
//! perhaps always here, and only told of since the rules changed.
//!
//! It is also the way out when a taking in was cut and a command moved the
//! branch since. What the person did meanwhile is in the new copy aside, with
//! the commit they made.

use super::{
    Aside, Edits, Entry, Mode, Seen, TRIES, Taking, Tree, aside_ref, clashes_with, edit, is_in,
    on_disk, told,
};
use crate::online::Fault;
use crate::online::copy::{Changed, Copy, Loose, Settling, ended, to_git, unspelled};
use crate::online::parts::Parts;
use crate::online::publish::{free_name, in_the_way};
use crate::worktree::for_git;
use crate::{failure, feed, run_in_own_with_input as run_with_input};
use std::collections::HashSet;
use std::path::PathBuf;

/// Where [`Copy::put_back`] goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Undo {
    /// To the work as it was before the taking in.
    Before,
    /// To what was brought in, that was undone.
    Forth,
}

/// What was put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Back {
    /// The files written or deleted here.
    pub files: Vec<PathBuf>,
    /// Another program was writing these: they stay as it left them, and
    /// what they were to be is kept aside.
    pub left: Vec<PathBuf>,
}

/// A copy put aside whose work is nowhere else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// Its number, for [`Copy::forget_aside`].
    pub number: u32,
    /// When it was made, in seconds since 1970.
    pub time: i64,
    /// What it has and the version online it was made over has not, with both
    /// contents, for [`Copy::content`].
    pub files: Vec<Changed>,
}

/// The state a putting back goes to.
struct Goal {
    /// The work put aside that comes back.
    target: u32,
    /// The commit the copy is at then, and the one of the host before it.
    to: String,
    to_base: String,
    branch: String,
    /// What was asked for then, of a light copy.
    asked: Option<Parts>,
}

impl Copy {
    /// Whether the last taking in, or its undoing, can be undone. Not once
    /// something was published: others can have seen it.
    pub fn undo(&self) -> Option<Undo> {
        let settling = self.meta.settling.as_ref();
        let settling = settling.filter(|_| self.meta.taking.is_none())?;
        Some(if settling.forth {
            Undo::Forth
        } else {
            Undo::Before
        })
    }

    /// Puts the files and the branch back as they were before the last taking
    /// in, or forth again. What is there now is copied aside first: the same
    /// call goes the other way. While a taking in, or a going forth again, is
    /// [cut short](Copy::halfway), it takes back what was done of it, even
    /// when a command moved the branch since; a putting back goes on.
    pub fn put_back(&mut self) -> Result<Back, Fault> {
        for _ in 0..TRIES {
            if let Some(back) = self.put_back_once()? {
                return Ok(back);
            }
        }
        // Another program does not stop writing.
        Err(Fault::Changed)
    }

    /// None when another program wrote meanwhile: nothing was changed.
    fn put_back_once(&mut self) -> Result<Option<Back>, Fault> {
        if self.is_pending() {
            return Err(Fault::Pending);
        }
        if self.is_busy() {
            return Err(Fault::Unfinished);
        }
        let cut = self.meta.taking.clone();
        if cut.is_some() {
            self.sweep_locks();
        }
        let goal = match &cut {
            None => {
                let head = self.head();
                let settling = self.meta.settling.clone().ok_or(Fault::Nothing)?;
                head?;
                if settling.branch != self.meta.branch {
                    let locals = self.locals()?;
                    let names = locals.iter().map(|(name, _)| name);
                    if let Some(taken) = in_the_way(names, &settling.branch) {
                        return Err(Fault::BranchTaken(taken.to_owned()));
                    }
                }
                // For the texts already settled to come back so.
                self.clashes()?;
                let mut asked = settling.asked;
                if let (Some(asked), Some(now)) = (&mut asked, &self.meta.parts) {
                    // One asked for since that had nothing to bring.
                    for folder in now.folders.iter().filter_map(|f| unspelled(f)) {
                        asked.add_folder(&folder);
                    }
                }
                Goal {
                    target: settling.aside,
                    to: settling.was,
                    to_base: settling.base,
                    branch: settling.branch,
                    asked,
                }
            }
            // A putting back was cut: it goes where it was going.
            Some(cut) if cut.target.is_some() && !cut.forth => Goal {
                target: cut.target.unwrap_or(cut.aside),
                to: cut.to.clone(),
                to_base: cut.to_base.clone(),
                branch: cut.to_branch.clone(),
                asked: cut.asked.clone(),
            },
            Some(cut) => Goal {
                target: cut.aside,
                to: cut.was.clone(),
                to_base: cut.base.clone(),
                branch: cut.branch.clone(),
                // It only changes once all is in its place.
                asked: self.meta.parts.clone(),
            },
        };
        let target = aside_ref(goal.target);
        let needed = [&target, &goal.to, &goal.to_base];
        if !needed.into_iter().all(|commit| self.has_whole(commit)) {
            return Err(Fault::Gone);
        }
        let tree = |of: &str| self.line(&["rev-parse", "--verify", &format!("{of}^{{tree}}")]);
        let (result, written) = (tree(&format!("{target}^"))?, tree(&target)?);
        // All that can be there: also what the one that was cut had begun to
        // bring.
        let mut there = self.tree(&written)?;
        let mut touched: Vec<Vec<u8>> = there.keys().cloned().collect();
        if let Some(cut) = &cut {
            let steps = self.steps(&aside_ref(cut.aside), &cut.written)?;
            let more = steps.into_iter().map(|step| step.path);
            touched.extend(more.filter(|path| !there.contains_key(path)));
        }
        let aside = self.aside_first(&touched)?;
        self.step()?;
        let mut ours = vec![goal.to.as_str()];
        match &cut {
            Some(cut) => ours.extend([&*cut.was, &*cut.to]),
            None => ours.extend(self.meta.settling.iter().map(|s| &*s.at)),
        }
        let ready = self.stay(&aside, &there, &result, &ours).and_then(|stay| {
            let written = if stay.is_empty() {
                written
            } else {
                self.tree_with(Some(&written), &stay)?
            };
            edit(&mut there, stay.clone());
            self.can_go(&aside, &there, &written)?;
            // Held to the end, as for a taking in.
            Ok((stay, written, self.lock_index()?))
        });
        let (stay, written, lock) = match ready {
            Ok(ready) if self.changed()? == aside.changes => ready,
            // Nothing was touched: the work is where it was.
            other => {
                self.forget_number(aside.number);
                return match other {
                    Ok(_) => Ok(None),
                    Err(Fault::Git(_)) if cut.is_some() => Err(self.still_halfway()),
                    Err(fault) => Err(fault),
                };
            }
        };
        let base = self.line(&["rev-parse", "--verify", super::BASE])?;
        let alone = match &cut {
            Some(cut) => self.is_new_since(&aside, cut, &stay)?,
            None => self.is_alone(&aside, &stay)?,
        };
        let loose = alone.then(|| Loose {
            aside: aside.number,
            against: base.clone(),
        });
        let taking = match cut {
            None => {
                let settling = self.meta.settling.clone().ok_or(Fault::Nothing)?;
                let then = Settling {
                    aside: aside.number,
                    was: aside.head.clone(),
                    base: base.clone(),
                    branch: self.meta.branch.clone(),
                    at: goal.to.clone(),
                    result: result.clone(),
                    forth: !settling.forth,
                    sides: settling.sides.clone(),
                    aside_alone: alone,
                    alone: settling.aside_alone,
                    asked: self.meta.parts.clone(),
                };
                Taking {
                    was: aside.head.clone(),
                    base,
                    branch: self.meta.branch.clone(),
                    sides: settling.sides,
                    forth: settling.forth,
                    then: Some(then),
                    ..goal.taking(&aside, result, written)
                }
            }
            Some(cut) => {
                // Known from now on: the branch is about to leave the commit
                // the person made, that this copy keeps.
                if let Some(loose) = &loose {
                    let old = self.meta.clone();
                    self.meta.loose.push(loose.clone());
                    if let Err(fault) = self.save() {
                        self.meta = old;
                        self.forget_number(aside.number);
                        return Err(fault);
                    }
                }
                self.step()?;
                // The branch may be elsewhere now: it is still halfway.
                self.leave(&cut, &goal, &aside.head)
                    .map_err(|_| self.still_halfway())?;
                // What is undone never was: what could be undone before it
                // still can.
                let then = match cut.target {
                    Some(_) if !cut.forth => cut.then,
                    _ => self.meta.settling.clone(),
                };
                Taking {
                    was: goal.to.clone(),
                    base,
                    branch: goal.branch.clone(),
                    sides: cut.sides,
                    then,
                    ..goal.taking(&aside, result, written)
                }
            }
        };
        let was_cut = self.meta.taking.is_some();
        if let Err(fault) = self.begin(taking, loose) {
            return Err(if was_cut { self.still_halfway() } else { fault });
        }
        let ended = self.end_taking(None, Some(lock), &mut |_| true)?;
        Ok(Some(Back {
            files: ended.files,
            left: ended.left.iter().map(|path| told(path)).collect(),
        }))
    }

    /// The files that going back would delete and that Git ignores there: they
    /// stay, as they are now. Not those of the commits `ours`, that VYRON put
    /// there itself. `there`: what the folder is to have, of `project`.
    fn stay(
        &self,
        aside: &Aside,
        there: &Tree,
        project: &str,
        ours: &[&str],
    ) -> Result<Edits, Fault> {
        let mut stay = self.tree(&aside.kept)?;
        stay.retain(|path, entry| {
            entry.mode != Mode::Submodule && !there.contains_key(path) && !clashes_with(path, there)
        });
        for commit in ours {
            if !stay.is_empty() {
                let known = self.tree(commit)?;
                stay.retain(|path, _| !known.contains_key(path));
            }
        }
        if stay.is_empty() {
            return Ok(Edits::new());
        }
        // The rules of then, in a folder of their own: those of now can be
        // others.
        let mut away = Tree::new();
        if self.is_light() {
            // Those of a folder that is only online count too.
            away = self.tree(project)?;
            let lacks = self.lacks(away.values().map(|e| e.id.as_str()))?;
            away.retain(|path, e| !there.contains_key(path) && !lacks.contains(&e.id));
        }
        let work = self.work()?;
        let mut rules = Vec::new();
        for (path, entry) in there.iter().chain(&away) {
            let name = path.rsplit(|b| *b == b'/').next();
            if name == Some(b".gitignore") && entry.mode.is_file() {
                let file = work.0.join(on_disk(path)?);
                std::fs::create_dir_all(file.parent().unwrap_or(&work.0))?;
                rules.push((entry.clone(), file));
            }
        }
        self.bring_out(&rules, false, |_| false)?;
        // This command knows no literal path: with that before it, a name that
        // begins as a rule of its own is a name all the same.
        let paths = stay.keys().map(|path| [&b"./"[..], path].concat());
        let paths: Vec<Vec<u8>> = paths.collect();
        let mut c = self.git();
        let mut folder = std::ffi::OsString::from("--work-tree=");
        folder.push(for_git(&work.0));
        c.arg(folder).args([
            "--no-literal-pathspecs",
            "check-ignore",
            "-z",
            "--stdin",
            "--no-index",
        ]);
        let out = feed(c, &ended(&paths))?;
        // It ends with 1 when it ignores none of them.
        if !matches!(out.status.code(), Some(0 | 1)) {
            return Err(failure(&out).into());
        }
        let told = out.stdout.split(|b| *b == 0);
        let ignored: HashSet<&[u8]> = told.filter_map(|p| p.strip_prefix(b"./")).collect();
        stay.retain(|path, _| ignored.contains(&path[..]));
        Ok(stay
            .into_iter()
            .map(|(p, entry)| (p, Some(entry)))
            .collect())
    }

    /// Checks that each file that comes back finds its place, and makes them
    /// ready beside the folder. `there`: what is in the tree `written`.
    fn can_go(&self, aside: &Aside, there: &Tree, written: &str) -> Result<(), Fault> {
        let steps = self.steps(&aside.kept, written)?;
        aside.leaves_own(&steps)?;
        let mut folders = aside.left_out.clone();
        let filled = self.filled_submodules()?;
        folders.extend(filled.iter().filter_map(|p| to_git(p)));
        for step in &steps {
            // Another repository is there: VYRON does not write in it.
            if folders.iter().any(|f| is_in(&step.path, f)) {
                return Err(Fault::InTheWay(told(&step.path)));
            }
        }
        let now = self.tree(&aside.kept)?;
        let goes: HashSet<Vec<u8>> = now
            .into_keys()
            .filter(|path| !there.contains_key(path))
            .collect();
        let comes = steps.iter().filter(|step| step.after.is_some());
        self.room(comes.map(|step| &step.path), &goes, self.names()?)?;
        self.ready(&steps, |_| true)
    }

    /// Whether what is there now is not what VYRON left: the person worked
    /// since, and it is nowhere else once it is put aside. The files `stay`
    /// are still in the folder.
    fn is_alone(&self, aside: &Aside, stay: &Edits) -> Result<bool, Fault> {
        let Some(settling) = &self.meta.settling else {
            return Ok(true);
        };
        if settling.alone || aside.staged_alone || aside.head != settling.at {
            return Ok(true);
        }
        // One settled as the person had it, that Git was told again to not
        // look at, is as it was too.
        let moved = self.moves(&settling.result, &aside.mine)?;
        let is_known = |(path, (was, _)): (&Vec<u8>, &(Option<Entry>, _))| {
            stay.contains_key(path) || was.is_some() && aside.hidden.get(path) == was.as_ref()
        };
        if !moved.iter().all(is_known) {
            return Ok(true);
        }
        // The files Git does not follow, or does not look at: VYRON wrote none
        // of them.
        let before = self.tree(&aside_ref(settling.aside))?;
        let mut unseen = aside.strays.clone();
        if !aside.hidden.is_empty() {
            let mut now = self.tree(&aside.kept)?;
            now.retain(|path, _| aside.hidden.contains_key(path));
            unseen.extend(now);
        }
        Ok(unseen.iter().any(|(path, now)| {
            !stay.contains_key(path) && before.get(path).is_none_or(|was| was.id != now.id)
        }))
    }

    /// The same when a taking in was cut: each file is as it was before, or
    /// as it was to be, but for those the person wrote since.
    fn is_new_since(&self, aside: &Aside, cut: &Taking, stay: &Edits) -> Result<bool, Fault> {
        if aside.head != cut.was && aside.head != cut.to {
            return Ok(true);
        }
        let old = aside_ref(cut.aside);
        // The index can be that of before, or already that of after.
        let known = [&cut.was, &cut.to, &cut.result, &format!("{old}^")];
        let known: Result<Vec<Tree>, Fault> = known.map(|t| self.tree(t)).into_iter().collect();
        let mut known = known?;
        known.push(self.staged(&old)?);
        // What was staged there comes back too.
        if let Some(target) = cut.target {
            known.push(self.staged(&aside_ref(target))?);
        }
        let staged = self.staged(&aside_ref(aside.number))?;
        let is_known = |(path, entry)| known.iter().any(|tree| tree.get(path) == Some(entry));
        if !staged.iter().all(is_known) {
            return Ok(true);
        }
        let after = self.tree(&cut.written)?;
        let moves = self.moves(&old, &aside.kept)?;
        Ok(moves
            .iter()
            .any(|(path, (_, is))| !stay.contains_key(path) && after.get(path) != is.as_ref()))
    }

    /// Leaves where a taking in cut short, or a command since, put the
    /// branch, for the one to go back to. The commit `head`, where the person
    /// is, is in the copy just put aside; one made on a branch they left since
    /// gets a branch of its own.
    fn leave(&self, cut: &Taking, goal: &Goal, head: &str) -> Result<(), Fault> {
        let locals = self.locals()?;
        let is_ours = |name: &str| name == cut.branch || name == cut.to_branch;
        let mut names: Vec<String> = locals.iter().map(|(name, _)| name.clone()).collect();
        let mut saves = String::new();
        for (name, id) in locals.iter().filter(|(name, _)| is_ours(name)) {
            let known = [cut.was.as_str(), cut.to.as_str(), head].contains(&id.as_str());
            if !known && !locals.iter().any(|(n, i)| i == id && !is_ours(n)) {
                let name = free_name(name, &goal.branch, &names);
                saves.push_str(&format!("create refs/heads/{name} {id}\n"));
                names.push(name);
            }
        }
        let change = |text: &str| -> Result<(), Fault> {
            let mut c = self.git();
            c.args(["update-ref", "--stdin"]);
            run_with_input(c, text.as_bytes())?;
            Ok(())
        };
        if !saves.is_empty() {
            change(&saves)?;
            self.step()?;
        }
        let here = format!("refs/heads/{}", goal.branch);
        let at = |name: &str| locals.iter().find(|(n, _)| n == name).map(|(_, id)| id);
        change(&match at(&goal.branch) {
            Some(id) => format!("update {here} {} {id}\n", goal.to),
            None => format!("create {here} {}\n", goal.to),
        })?;
        self.step()?;
        self.ask(&["symbolic-ref", "HEAD", &here])?;
        self.step()?;
        for other in [&cut.branch, &cut.to_branch] {
            if *other == goal.branch {
                continue;
            }
            if let Some(id) = at(other) {
                change(&format!("delete refs/heads/{other} {id}\n"))?;
            }
            let _ = self.ask(&["update-ref", "-d", &format!("refs/remotes/origin/{other}")]);
        }
        self.secure_names(&[&here, "HEAD"])
    }

    /// The copies put aside whose work is nowhere else: the oldest first.
    pub fn kept_aside(&self) -> Result<Vec<Kept>, Fault> {
        self.meta.loose.iter().map(|one| self.kept(one)).collect()
    }

    fn kept(&self, loose: &Loose) -> Result<Kept, Fault> {
        let mut kept = Kept {
            number: loose.aside,
            time: 0,
            files: Vec::new(),
        };
        let aside = aside_ref(loose.aside);
        if !self.has_whole(&aside) {
            // A command took it away: it is told all the same, for the person
            // to be able to forget it.
            return Ok(kept);
        }
        let time = self.line(&["log", "-1", "--no-show-signature", "--format=%ct", &aside])?;
        kept.time = time.parse().unwrap_or(0);
        // A cleaning by hand can have taken that one.
        let against = if self.has_whole(&loose.against) {
            loose.against.clone()
        } else {
            format!("{aside}^^")
        };
        let mut edits = Edits::new();
        // The files Git does not follow, or was told to not look at, but for
        // those that are in the folder too.
        let project = format!("{aside}^");
        let moves = self.moves(&project, &aside)?;
        let hidden = self.hidden_in(&aside)?;
        let strays = moves
            .into_iter()
            .filter(|(path, (was, _))| was.is_none() || hidden.contains_key(path));
        let (paths, strays): (Vec<_>, Vec<_>) = strays.map(|(path, (_, is))| (path, is)).unzip();
        for ((path, stray), now) in paths.iter().zip(strays).zip(self.scan(&paths, false)?) {
            let there = match &now {
                Seen::There(now, _) => stray.as_ref().is_some_and(|s| s.id == now.id),
                _ => false,
            };
            if !there {
                edits.insert(path.clone(), stray);
            }
        }
        // What was only staged, where the project tells nothing.
        let mut tree = self.tree(&project)?;
        let before = self.tree(&against)?;
        for (path, staged) in self.staged(&aside)? {
            if tree.get(&path) == before.get(&path) {
                edits.insert(path, Some(staged));
            }
        }
        // One tree cannot have a file and a folder of the same name.
        edit(&mut tree, edits.clone());
        edits.retain(|path, _| !clashes_with(path, &tree));
        let shown = self.tree_with(Some(&project), &edits)?;
        kept.files = self.compare(&against, &shown)?;
        Ok(kept)
    }

    /// Lets go of a copy put aside: what it holds is lost, unless putting the
    /// work back still needs it.
    pub fn forget_aside(&mut self, number: u32) -> Result<(), Fault> {
        if let Some(halfway) = self.halfway() {
            return Err(Fault::Halfway(halfway));
        }
        let old = self.meta.clone();
        self.meta.loose.retain(|one| one.aside != number);
        if self.meta == old {
            return Ok(());
        }
        if let Err(fault) = self.save() {
            self.meta = old;
            return Err(fault);
        }
        let needed = self.meta.settling.as_ref().map(|s| s.aside);
        if needed != Some(number) {
            self.forget_number(number);
        }
        Ok(())
    }
}

impl Goal {
    /// The journal to go there. Nothing is brought in: both sides are told to
    /// start from the same.
    fn taking(self, aside: &Aside, result: String, written: String) -> Taking {
        Taking {
            was: aside.head.clone(),
            base: self.to_base.clone(),
            before: self.to_base.clone(),
            online: self.to_base.clone(),
            to: self.to,
            to_base: self.to_base,
            aside: aside.number,
            result,
            written,
            branch: self.branch.clone(),
            to_branch: self.branch,
            apart: false,
            target: Some(self.target),
            forth: false,
            sides: super::Sides {
                mine: String::new(),
                before: String::new(),
                online: String::new(),
            },
            asked: self.asked,
            then: None,
        }
    }
}
