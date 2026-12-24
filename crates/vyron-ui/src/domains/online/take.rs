//! Bringing in what others changed in the online project open: the look at
//! what is new, the writing over the work of the person, the files left to
//! settle, and putting the work back.
//!
//! The engine copies the work aside before it changes anything, and writes
//! the files by itself. What is left to the window is its documents: they
//! are saved first, cannot be typed in while the files are written, and are
//! read again after. An old text saved over a file just brought in would
//! take the work of others away without a word.

use super::publish::{Listing, Reply, Stage, left_by_neovim, named};
use super::words::{Trouble, list};
use super::{Accepted, Project};
use crate::workbench::Workbench;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_git::online::{
    Back, ClashKind, Copy, Fault, How, Incoming, Look, Progress, Sent, Side, Sides, Step, Taken,
    Undo, Why,
};
use vyron_panel::task::Worker;

/// What waits for the documents to be saved.
#[derive(Debug, Clone, Default)]
pub(crate) enum Next {
    /// Looking for what to publish.
    #[default]
    List,
    /// Asking the host what is new.
    Look(Wish),
    /// Bringing it in.
    Bring(Arc<Incoming>),
    /// Ending what was cut short.
    Finish,
    /// Undoing it, or going forth again.
    PutBack,
    /// Settling a file. The window stays where it is.
    Choose(PathBuf, Side, Stage),
}

/// What is asked of the host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Wish {
    /// To bring it in at once when the branch only moved forward.
    pub take: bool,
    /// Another branch than that of the copy, its own being gone.
    pub from: Option<String>,
}

impl Next {
    /// Whether it leads to files being written.
    pub fn writes(&self) -> bool {
        match self {
            Next::List => false,
            Next::Look(wish) => wish.take,
            _ => true,
        }
    }

    /// Whether what is on the disk must be what the person sees.
    pub fn needs_saved(&self) -> bool {
        matches!(self, Next::List) || self.writes()
    }
}

/// What was done to the files here.
pub(super) enum Did {
    /// What others changed was brought in.
    Took(Box<Result<Taken, Fault>>),
    /// What was cut short was ended: the files it wrote.
    Finished(Result<Vec<PathBuf>, Fault>),
    /// The work was put back there.
    PutBack(Result<(Undo, Back), Fault>),
    /// A file was settled, or a copy put aside forgotten.
    Settled(Result<(), Fault>),
}

/// The documents of a project held while its files are written: nothing can
/// be typed in them.
pub(super) struct Held {
    folder: PathBuf,
    /// Those that could be typed in before.
    docs: Vec<u64>,
}

impl Held {
    /// For the project opened in `folder`.
    pub fn of(folder: &Path) -> Held {
        Held {
            folder: folder.to_path_buf(),
            docs: Vec::new(),
        }
    }
}

/// What goes on writing in a project that was closed meanwhile.
pub(super) struct Parting {
    held: Held,
    /// Whether it ended.
    ended: Box<dyn FnMut() -> bool>,
}

impl Parting {
    /// Whether the project was in this folder.
    pub fn is_under(&self, folder: &Path) -> bool {
        self.held.folder.starts_with(folder)
    }
}

/// The names written beside the marks of a conflict.
pub(super) fn sides(t: &'static vyron_core::Strings) -> Sides {
    Sides {
        mine: t.ol_side_mine.to_owned(),
        before: t.ol_side_before.to_owned(),
        online: t.ol_side_online.to_owned(),
    }
}

impl Workbench {
    // ── What the person asks ────────────────────────────────────────────

    /// Looks at what others changed online, and brings it in when `take`.
    pub(crate) fn online_take(&mut self, take: bool) {
        self.online_begin(Next::Look(Wish { take, from: None }));
    }

    /// Goes on from another branch, that of the copy being gone.
    pub(crate) fn online_take_from(&mut self, branch: String) {
        self.online_begin(Next::Look(Wish {
            take: true,
            from: Some(branch),
        }));
    }

    /// Brings in what the window shows.
    pub(crate) fn online_bring_in(&mut self) {
        let stage = self.online.project.as_ref().map(|p| &p.publishing.stage);
        if let Some(Stage::New(incoming)) = stage {
            let incoming = incoming.clone();
            self.online_begin(Next::Bring(incoming));
        }
    }

    /// Does again what was not possible.
    pub(crate) fn online_take_again(&mut self) {
        if let Some(p) = &self.online.project {
            let next = p.publishing.again.clone();
            self.online_begin(next);
        }
    }

    /// Ends the bringing in that was cut short.
    pub(crate) fn online_finish_taking(&mut self) {
        self.online_begin(Next::Finish);
    }

    /// Puts the work back as it was, or forth again.
    pub(crate) fn online_put_back(&mut self) {
        self.online_begin(Next::PutBack);
    }

    /// Settles a file.
    pub(crate) fn online_side(&mut self, path: PathBuf, side: Side) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        let w = &mut p.publishing;
        let ignored = |c: &vyron_git::online::Clash| c.path == path && c.kind == ClashKind::Ignored;
        // Git ignored it until now: it may be private.
        if side == Side::Mine && w.clashes.iter().any(ignored) {
            w.tick(&path, false);
        }
        let stage = w.stage.clone();
        self.online_begin(Next::Choose(path, side, stage));
    }

    /// Opens a file to settle at its first conflict: the bar of the editor
    /// does the rest.
    pub(crate) fn online_open_clash(&mut self, path: &Path) {
        let Some(p) = &self.online.project else {
            return;
        };
        let path = p.folder.join(path);
        let text = std::fs::read(&path).unwrap_or_default();
        let marked = |line: &[u8]| line.starts_with(b"<<<<<<< ");
        let line = text.split(|b| *b == b'\n').position(marked);
        self.open_at(path, line.unwrap_or(0), 0);
        self.focus_editor = true;
    }

    /// Lets go of a copy put aside.
    pub(crate) fn online_forget_aside(&mut self, number: u32) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        p.publishing.trouble = None;
        p.publishing.forget_asked = None;
        let stage = p.publishing.stage.clone();
        self.online_task(stage, move |copy, _| {
            let done = copy.forget_aside(number);
            Reply::Did(Did::Settled(done), listed(copy))
        });
    }

    /// Publishes on a new branch rather than bringing the changes in.
    pub(crate) fn online_on_new(&mut self) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        let w = &mut p.publishing;
        w.on_new_branch();
        if w.stage == Stage::Choosing {
            w.refused = None;
        } else {
            self.online_publish(None);
        }
    }

    // ── The work ────────────────────────────────────────────────────────

    /// Does it, the documents being saved. `unsaved` is what Neovim answers.
    pub(super) fn online_do(&mut self, next: Next, unsaved: Option<vyron_nvim::Unsaved>) {
        // It can have begun while the host was asked.
        if next.writes() && self.ai.assistant.agent_running() {
            self.online_trouble(Trouble::Agent);
            return;
        }
        match next {
            Next::List => {}
            Next::Look(wish) => self.online_look_there(wish, unsaved),
            Next::Bring(incoming) => {
                let sides = sides(self.strings());
                self.online_write(Stage::Taking, Step::Joining, unsaved, move |copy, w| {
                    let incoming = Arc::unwrap_or_clone(incoming);
                    let taken = copy.take(incoming, &sides, &mut |p| {
                        w.send(p);
                        !w.stopped()
                    });
                    Did::Took(Box::new(taken))
                });
            }
            Next::Finish => {
                self.online_write(Stage::Taking, Step::Writing, unsaved, |copy, _| {
                    Did::Finished(copy.finish_taking())
                });
            }
            Next::PutBack => {
                self.online_write(Stage::Taking, Step::Writing, unsaved, |copy, _| {
                    // Cut short, it goes back.
                    let undo = copy.undo().unwrap_or(Undo::Before);
                    Did::PutBack(copy.put_back().map(|back| (undo, back)))
                });
            }
            Next::Choose(path, side, stage) => {
                self.online_write(stage, Step::Writing, unsaved, move |copy, _| {
                    Did::Settled(copy.choose(&path, side))
                });
            }
        }
    }

    /// Asks the host what is new.
    fn online_look_there(&mut self, wish: Wish, unsaved: Option<vyron_nvim::Unsaved>) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        let address = p.address.clone();
        // The window may never have shown how to sign in to this host.
        let mut sign_in = std::mem::take(&mut p.publishing.sign_in);
        sign_in.follow(&address, &self.online, &self.state);
        let way = sign_in
            .way(&address, &self.online, &self.state)
            .unwrap_or_else(|| self.online.usual_way(address.account(), &self.state));
        if let Some(p) = &mut self.online.project {
            p.publishing.sign_in = sign_in;
        }
        let keys = self.config.keys.clone();
        let turn = self.online_turn();
        self.online_task_as(Stage::Asking, way.is_token(), move |copy, w| {
            if let Some(names) = left_by_neovim(unsaved) {
                return Reply::Unsaved(names);
            }
            if wish.take
                && let Ok(clashes) = copy.clashes()
                && let Some(clash) = clashes.first()
            {
                // The host is not asked for what could not be brought in.
                let fault = Fault::Blocked(clash.path.clone(), Why::Conflict);
                return Reply::Did(Did::Took(Box::new(Err(fault))), listed(copy));
            }
            let (access, used) = match way.access(&address, &keys) {
                Ok(both) => both,
                Err(trouble) => return Reply::Stopped(trouble),
            };
            let found = copy.look(wish.from.as_deref(), &access, &mut |p| {
                w.send(p);
                !w.stopped()
            });
            let accepted = found.is_ok().then(|| Accepted::new(&address, turn, used));
            Reply::Looked(found, copy.default_branch().to_owned(), accepted)
        });
    }

    /// Starts something that writes in the project, its documents held until
    /// it ends.
    fn online_write(
        &mut self,
        stage: Stage,
        step: Step,
        unsaved: Option<vyron_nvim::Unsaved>,
        work: impl FnOnce(&mut Copy, &Worker<Progress>) -> Did + Send + 'static,
    ) {
        self.online_task(stage, move |copy, w| {
            if let Some(names) = left_by_neovim(unsaved) {
                return Reply::Unsaved(names);
            }
            let did = work(copy, w);
            Reply::Did(did, listed(copy))
        });
        if let Some(p) = &mut self.online.project
            && p.publishing.job.is_some()
        {
            let percent = None;
            p.publishing.progress = Some(Progress {
                step,
                percent,
                received: None,
            });
            p.held = Some(Held::of(&p.folder));
        }
        self.online_hold_documents();
    }

    // ── The documents ───────────────────────────────────────────────────

    /// Keeps the documents of the project from being typed in while its
    /// files are written, those opened since too.
    pub(super) fn online_hold_documents(&mut self) {
        let Some(mut held) = self.online.project.as_mut().and_then(|p| p.held.take()) else {
            return;
        };
        for i in 0..self.docs.len() {
            let d = &self.docs[i];
            let inside = |p: &PathBuf| self.is_under(p, &held.folder);
            if d.buffer.is_read_only() || !d.path.as_ref().is_some_and(inside) {
                continue;
            }
            held.docs.push(d.id);
            // What is in the cells of a notebook could not be written after.
            self.notebook_flush(i);
            self.docs[i].buffer.set_read_only(true);
        }
        if let Some(p) = &mut self.online.project {
            p.held = Some(held);
        }
    }

    /// Whether this document is held.
    pub(crate) fn online_holds(&self, id: u64) -> bool {
        let open = self.online.project.as_ref().and_then(|p| p.held.as_ref());
        let parting = self.online.parting.iter().map(|p| &p.held);
        open.into_iter()
            .chain(parting)
            .any(|held| held.docs.contains(&id))
    }

    /// Reads the documents of the project again, then lets the person type in
    /// them.
    pub(super) fn online_free(&mut self, held: Held) {
        for i in 0..self.docs.len() {
            let d = &self.docs[i];
            let inside = |p: &PathBuf| p.is_file() && self.is_under(p, &held.folder);
            // One with changes came with them, as after a crash: the person
            // is told that its file changed.
            if !d.is_dirty() && d.path.as_ref().is_some_and(inside) {
                self.reload_document(i);
                self.notebook_read_again(i);
            }
        }
        for id in held.docs {
            let Some(i) = self.index_of(id) else {
                continue;
            };
            let path = self.docs[i].path.clone();
            let locked = path.is_some_and(|p| self.opens_read_only(&p));
            self.docs[i].buffer.set_read_only(locked);
        }
        // Neovim has its own; and what is gone from the disk is told.
        if let Some(view) = &mut self.app.nvim.view {
            view.nvim.command("checktime");
        }
        self.check_disk_soon();
        self.refresh_explorer();
        self.git_refresh();
    }

    /// Lets go of the project open. What writes in it goes on, its documents
    /// held to the end.
    pub(super) fn online_let_go(&mut self) {
        self.online_leave_pages();
        let Some(mut project) = self.online.project.take() else {
            return;
        };
        if let Some(copy) = &project.copy {
            self.online.ours.close(&project.dir, copy);
        }
        let Some(held) = project.held.take() else {
            return;
        };
        let Project {
            resuming,
            publishing,
            ..
        } = project;
        let ended: Box<dyn FnMut() -> bool> = match (publishing.job, resuming) {
            (Some(mut job), _) => Box::new(move || job.poll().is_some()),
            (None, Some(mut job)) => Box::new(move || job.poll().is_some()),
            (None, None) => Box::new(|| true),
        };
        self.online.parting.push(Parting { held, ended });
    }

    /// Frees the documents of the projects closed, once nothing writes in
    /// them.
    pub(super) fn online_parting_poll(&mut self) {
        for mut parting in std::mem::take(&mut self.online.parting) {
            if (parting.ended)() {
                self.online_free(parting.held);
            } else {
                self.online.parting.push(parting);
            }
        }
    }

    // ── What the tasks give ─────────────────────────────────────────────

    /// Something could not be done: the window says it, or the status bar
    /// when it is closed.
    pub(super) fn online_trouble(&mut self, trouble: Trouble) {
        let t = self.strings();
        let Some(p) = &mut self.online.project else {
            return;
        };
        let text = trouble.text_at(p.address.kind(), t);
        p.stale = true;
        let w = &mut p.publishing;
        if matches!(w.stage, Stage::Saving | Stage::Asking | Stage::Taking) {
            w.back();
            w.stage = Stage::NotTaken;
        }
        if let Trouble::Fault(Fault::Halfway(halfway)) = &trouble {
            w.halfway = Some(*halfway);
        }
        let open = w.open;
        w.sign_in_open |= trouble.is_sign_in();
        w.trouble = Some(trouble);
        if !open {
            self.say(Level::Warn, text);
        }
    }

    /// Keeps how the copy is now: a bringing in can have changed its branch.
    pub(super) fn online_here(&mut self, list: Listing) {
        let Some(p) = &mut self.online.project else {
            return;
        };
        let moved = p.branch != list.branch;
        list.branch.clone_into(&mut p.branch);
        p.to_settle = list.clashes.len();
        p.halfway = list.halfway;
        p.publishing.keep(list);
        if moved {
            self.online_places();
        }
    }

    /// The host said what is new.
    pub(super) fn online_looked(&mut self, look: Result<Look, Fault>, pending: Option<String>) {
        let t = self.strings();
        let Some(p) = &mut self.online.project else {
            return;
        };
        let w = &mut p.publishing;
        let wish = match &w.again {
            Next::Look(wish) => wish.clone(),
            _ => Wish::default(),
        };
        let text = match look {
            Ok(Look::Nothing) => {
                w.stage = Stage::Latest;
                t.ol_latest.to_owned()
            }
            Ok(Look::New(incoming)) => {
                let incoming = Arc::new(incoming);
                if wish.take && incoming.how == How::Follows {
                    self.online_begin_in_place(Next::Bring(incoming));
                    return;
                }
                let text = fill(t.ol_news, &[&incoming.branch]);
                w.stage = Stage::New(incoming);
                text
            }
            Ok(Look::Gone) => match wish.from {
                Some(from) => {
                    self.online_trouble(Trouble::Fault(Fault::NoBranch(from)));
                    return;
                }
                None => {
                    w.stage = Stage::NotTaken;
                    w.refused = Some(Sent::Gone);
                    w.refused_on = Some((p.branch.clone(), false));
                    let text = if w.is_main_gone(&p.branch) {
                        t.ol_gone_main
                    } else {
                        t.ol_gone
                    };
                    fill(text, &[&p.branch])
                }
            },
            Err(Fault::Pending) => {
                w.stage = Stage::Unsure(None);
                w.pending = pending;
                t.ol_f_pending.to_owned()
            }
            Err(fault) => {
                let trouble = named(fault, &p.branch);
                self.online_trouble(trouble);
                return;
            }
        };
        if !w.open {
            self.say(Level::Info, text);
        }
    }

    /// Goes on with this, whether the window is still open or not.
    fn online_begin_in_place(&mut self, next: Next) {
        let open = self
            .online
            .project
            .as_ref()
            .is_some_and(|p| p.publishing.open);
        self.online_begin(next);
        if let Some(p) = &mut self.online.project {
            p.publishing.open = open;
        }
    }

    /// Something was done to the files here, or not.
    pub(super) fn online_did(&mut self, did: Did, pending: Option<String>) {
        let t = self.strings();
        let Some(p) = &mut self.online.project else {
            return;
        };
        p.stale = true;
        // Files came, and others can have gone.
        p.parts.unsure();
        p.parts.recount = true;
        p.looking = None;
        let mut now_away = Vec::new();
        let mut to_download = Vec::new();
        let branch = p.branch.clone();
        let w = &mut p.publishing;
        let (text, fault) = match did {
            Did::Took(taken) => match *taken {
                Ok(taken) => {
                    now_away.clone_from(&taken.now_away);
                    to_download.clone_from(&taken.to_download);
                    if w.message.trim().is_empty() {
                        w.message = taken.by_hand.join("\n");
                    }
                    w.stage = Stage::Taken(Arc::new(taken));
                    (t.ol_took, None)
                }
                Err(fault) => ("", Some(fault)),
            },
            // It is not known any more what it was, but for where it led.
            Did::Finished(Ok(files)) if w.undo == Some(Undo::Forth) => {
                let left = Vec::new();
                w.stage = Stage::PutBack(Undo::Before, Arc::new(Back { files, left }));
                (t.ol_put_back_done, None)
            }
            Did::Finished(Ok(files)) => {
                w.stage = Stage::Taken(Arc::new(Taken {
                    branch,
                    left: None,
                    left_work: false,
                    commits: Vec::new(),
                    more: 0,
                    files,
                    joined: Vec::new(),
                    clashes: Vec::new(),
                    by_hand: Vec::new(),
                    submodules: Vec::new(),
                    now_away: Vec::new(),
                    to_download: Vec::new(),
                }));
                (t.ol_took, None)
            }
            Did::PutBack(Ok((undo, back))) => {
                w.stage = Stage::PutBack(undo, Arc::new(back));
                let text = match undo {
                    Undo::Before => t.ol_put_back_done,
                    Undo::Forth => t.ol_forth_done,
                };
                (text, None)
            }
            Did::Settled(Ok(())) => return,
            Did::Finished(Err(fault)) | Did::PutBack(Err(fault)) | Did::Settled(Err(fault)) => {
                ("", Some(fault))
            }
        };
        match fault {
            Some(Fault::Pending) => {
                w.stage = Stage::Unsure(None);
                w.pending = pending;
            }
            Some(fault) => {
                let trouble = named(fault, &p.branch);
                self.online_trouble(trouble);
            }
            None if !w.open => {
                let mut text = text.to_owned();
                if !w.clashes.is_empty() {
                    text = format!("{text} {}", fill(t.ol_settle, &[&w.clashes.len()]));
                }
                if !to_download.is_empty() {
                    let names = list(&to_download);
                    text = format!("{text} {}", fill(t.ob_new_version, &[&names]));
                }
                self.say(Level::Info, text);
            }
            None => {}
        }
        self.online_moved_away(&now_away);
    }
}

/// How the copy is after something was done to it. What cannot be known now
/// is looked for again when it matters.
fn listed(copy: &mut Copy) -> Option<Listing> {
    Listing::of(copy)
        .inspect_err(|fault| tracing::warn!("online project: {fault}"))
        .ok()
}

/// What the kind of a conflict tells the person.
pub(crate) fn clash_text(kind: ClashKind, t: &'static vyron_core::Strings) -> &'static str {
    match kind {
        ClashKind::Lines => t.ol_clash_lines,
        ClashKind::Whole => t.ol_clash_whole,
        ClashKind::DeletedOnline => t.ol_clash_deleted_online,
        ClashKind::DeletedHere => t.ol_clash_deleted_here,
        ClashKind::TakenOut => t.ol_clash_taken_out,
        ClashKind::Ignored => t.ol_clash_ignored,
    }
}

/// The buttons that settle it: that of the person, then the one online.
pub(crate) fn choices(kind: ClashKind, t: &'static vyron_core::Strings) -> [&'static str; 2] {
    match kind {
        ClashKind::Lines | ClashKind::Whole | ClashKind::Ignored => {
            [t.ol_keep_mine, t.ol_keep_online]
        }
        ClashKind::DeletedOnline => [t.ol_keep_mine, t.ol_delete_too],
        ClashKind::DeletedHere => [t.ol_keep_deleted, t.ol_keep_online],
        ClashKind::TakenOut => [t.ol_keep_out, t.ol_keep_online],
    }
}

/// Whether a trouble is only that files are to be settled first: the list
/// says it better.
pub(crate) fn is_to_settle(trouble: &Trouble) -> bool {
    matches!(trouble, Trouble::Fault(Fault::Blocked(_, Why::Conflict)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_core::Locale;

    #[test]
    fn the_names_beside_the_marks_are_plain_letters() {
        for locale in [Locale::Fr, Locale::En, Locale::Es] {
            let sides = sides(locale.strings());
            let all = [sides.mine, sides.before, sides.online];
            for (i, side) in all.iter().enumerate() {
                assert!(!side.trim().is_empty() && side.is_ascii(), "{side}");
                assert!(!all[..i].contains(side), "{side} twice");
            }
        }
    }

    #[test]
    fn what_changes_nothing_does_not_save_the_documents() {
        let look = |take| Next::Look(Wish { take, from: None });
        assert!(!look(false).needs_saved() && !look(false).writes());
        assert!(look(true).needs_saved() && look(true).writes());
        assert!(Next::List.needs_saved() && !Next::List.writes());
        assert!(Next::PutBack.needs_saved() && Next::Finish.writes());
    }
}
