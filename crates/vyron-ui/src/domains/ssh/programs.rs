//! The programs of the other computer that VYRON runs, once the person said
//! yes for this very folder: here those that search in its files, beside them
//! Git and the terminals.
//!
//! Those that search only find which files to look in. Those come here as any file that
//! is opened, and the search of the project looks in them: what is found is
//! the same as with the whole folder here.

use super::git::GitLine;
use super::line::{Cannot, Connecting};
use super::terminals::Opened;
use super::*;
use std::collections::HashSet;
use vyron_core::search::Query;
use vyron_filesystem::PathFilter;
use vyron_ssh::commands::Shell;

/// The files brought for a search before the person asks for more.
const COMING: usize = 200;
/// The files that are here, looked at there for one search.
const LOOKED: usize = 500;

/// What a search there gives back: its `sh`, and the files.
type Ran = (Shell, Result<Vec<String>, vyron_ssh::Fault>);

/// What the programs there do.
#[derive(Default)]
pub(crate) struct Programs {
    shell: Option<Shell>,
    connecting: Option<Connecting<Shell>>,
    /// The connection being made was for a search given up: the one asked for
    /// since then makes its own.
    left: bool,
    task: Option<Task<Ran>>,
    search: Option<Search>,
    /// The folders and the files that a search asks to look at again.
    folders: Vec<String>,
    files: Vec<String>,
    /// Git there.
    pub(super) git: GitLine,
    /// The terminals whose shell has not begun.
    pub(super) terminals: Vec<Opened>,
}

/// A search there.
struct Search {
    query: Query,
    filter: PathFilter,
    step: Step,
}

enum Step {
    /// The person is asked whether a program may run.
    Asks,
    /// It starts once the connection of the commands is there.
    Waits,
    Runs,
    Failed(String),
    Found(Found),
}

/// The files that may hold the text.
#[derive(Default)]
struct Found {
    /// All of them.
    all: Vec<String>,
    /// Those not asked for yet.
    rest: VecDeque<String>,
    /// Those that the list does not know: they are asked for once it does.
    new: Vec<String>,
    /// How many are not here, by this list.
    left: usize,
    counted: Option<Arc<Away>>,
}

/// Where the search there is, for the window.
pub(crate) enum SearchThere {
    /// It can be asked for.
    Offered,
    /// The person is asked whether a program may run there.
    Asks,
    Going,
    Failed(String),
    /// These many files are on their way.
    Coming(usize),
    /// It is over, and these many files are still only there.
    Done(usize),
}

impl Programs {
    /// The connection of the search, or of Git, that asks something.
    pub(crate) fn asking(&mut self) -> Option<&mut Connecting<Shell>> {
        let mut both = self.connecting.iter_mut().chain(&mut self.git.connecting);
        both.find(|c| c.asked.is_some())
    }

    /// Asks to look at this file again, and at its folder.
    pub(super) fn look_at(&mut self, folder: String, file: String) {
        self.folders.push(folder);
        self.files.push(file);
    }

    /// Whether a search has something to look at again there.
    pub(super) fn asks_to_look(&self) -> bool {
        !self.folders.is_empty() || !self.files.is_empty()
    }

    /// The folders and the files to look at again there.
    pub(super) fn take_looks(&mut self) -> (Vec<String>, Vec<String>) {
        (
            std::mem::take(&mut self.folders),
            std::mem::take(&mut self.files),
        )
    }

    /// The search is given up.
    fn leave(&mut self) {
        self.search = None;
        (self.folders, self.files) = Default::default();
        if let Some(task) = &self.task {
            task.stop();
        }
        if let Some(connecting) = &mut self.connecting {
            connecting.stop();
            self.left = true;
        }
    }
}

impl Workbench {
    /// Whether the person lets VYRON run programs on the other computer, in
    /// the folder open. Asked by everything that runs one there.
    pub(crate) fn may_run_there(&self) -> bool {
        self.ssh.project().is_some_and(|p| {
            let place = p.address().to_string();
            crate::rule::may_run(self.state.commands_there.contains(&place))
        })
    }

    /// The person says yes, for this folder.
    pub(crate) fn ssh_allow(&mut self) {
        let Some(p) = self.ssh.project() else {
            return;
        };
        let place = p.address().to_string();
        self.online_change_git_anyway(|state| {
            state.commands_there.insert(place.clone());
        });
        let search = self.ssh.project().and_then(|p| p.programs.search.as_ref());
        if search.is_some_and(|search| matches!(search.step, Step::Asks)) {
            self.ssh_search();
        }
    }

    /// The person takes it back: what runs there stops.
    pub(crate) fn ssh_forbid(&mut self) {
        self.ssh_terminals_end();
        if !self.is_ssh() {
            return;
        }
        self.ssh_git_forget();
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        p.programs.leave();
        p.programs = Programs::default();
        let place = p.address().to_string();
        self.online_change_git_anyway(|state| {
            state.commands_there.remove(&place);
        });
    }

    /// Searches there what is searched here, or asks whether it may.
    pub(crate) fn ssh_search(&mut self) {
        let allowed = self.may_run_there();
        let Some((query, filter)) = self.project.search.asked() else {
            return;
        };
        let (query, filter) = (query.clone(), filter.clone());
        let Some(p) = self.ssh.project.as_mut().filter(|p| p.is_connected()) else {
            return;
        };
        p.programs.leave();
        p.programs.search = Some(Search {
            query,
            filter,
            step: if allowed { Step::Waits } else { Step::Asks },
        });
    }

    /// Gives up the search there.
    pub(crate) fn ssh_search_stop(&mut self) {
        if let Some(p) = &mut self.ssh.project {
            p.programs.leave();
        }
    }

    /// Where the search there is; none when there is nothing to say of it.
    pub(crate) fn ssh_search_there(&self) -> Option<SearchThere> {
        let p = self.ssh.project()?;
        self.project.search.asked()?;
        let Some(search) = &p.programs.search else {
            let some = p.away().is_some_and(|away| !away.is_empty());
            return (some && p.is_connected()).then_some(SearchThere::Offered);
        };
        Some(match &search.step {
            Step::Asks => SearchThere::Asks,
            Step::Waits | Step::Runs => SearchThere::Going,
            Step::Failed(why) => SearchThere::Failed(why.clone()),
            Step::Found(_) if p.asked > 0 => {
                SearchThere::Coming(p.asked.saturating_sub(p.came).max(1))
            }
            // What came there since the list was read is on its way too.
            Step::Found(found) if !found.new.is_empty() && p.is_connected() => {
                SearchThere::Coming(found.new.len())
            }
            Step::Found(found) => SearchThere::Done(found.left),
        })
    }

    /// Brings the next files that may hold the text.
    pub(crate) fn ssh_search_more(&mut self) {
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        let Some(Search {
            step: Step::Found(found),
            ..
        }) = &mut p.programs.search
        else {
            return;
        };
        // Those that did not come are asked for again, after all the others.
        if found.rest.is_empty() {
            found.rest = found.all.iter().cloned().collect();
        }
        let mut next = Vec::new();
        while next.len() < COMING
            && let Some(file) = found.rest.pop_front()
        {
            if is_only_there(&p.mirror, p.away.as_deref(), &file) {
                next.push(file);
            }
        }
        p.ask_for(next, false);
    }

    /// Follows what the programs there do.
    pub(super) fn ssh_programs_poll(&mut self) {
        self.ssh_programs_connect();
        self.ssh_programs_end();
        let asked = self.project.search.asked();
        let asked = asked.map(|(query, filter)| (query.clone(), filter.clone()));
        let exclude = self.explorer.exclude.clone();
        let allowed = self.may_run_there();
        let ssh = self.ssh_program();
        let (repaint, wake) = (self.repaint.clone(), self.waker());
        let t = self.strings();
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        let computer = p.computer().to_owned();
        let programs = &mut p.programs;
        let Some(search) = &mut programs.search else {
            return;
        };
        if asked != Some((search.query.clone(), search.filter.clone())) {
            // Something else is searched now.
            programs.leave();
            return;
        }
        if let Step::Found(found) = &mut search.step {
            found.count(&p.mirror, p.away.as_ref());
            return;
        }
        let waits = matches!(search.step, Step::Waits);
        if !waits || !allowed || programs.task.is_some() || programs.connecting.is_some() {
            return;
        }
        let shell = programs.shell.take();
        let Some(mut shell) = shell.and_then(|mut shell| (!shell.is_over()).then_some(shell))
        else {
            let address = p.mirror.address().clone();
            let began = ssh
                .ok_or(Cannot::NoProgram)
                .and_then(|ssh| Connecting::for_commands(ssh, address, &repaint, wake));
            match began {
                Ok(connecting) => programs.connecting = Some(connecting),
                Err(cannot) => search.step = Step::Failed(cannot.text(&computer, t)),
            }
            return;
        };
        search.step = Step::Runs;
        let piece = search.query.piece();
        let folder = p.mirror.address().folder().to_owned();
        programs.task = Some(Task::spawn(
            "vyron-ssh-search",
            &repaint,
            move |w: &vyron_panel::task::Worker<()>| {
                let found = shell.holding(&folder, piece.as_ref(), &exclude, w.stop_flag());
                (shell, found)
            },
        ));
    }

    /// The connection of the commands is there, or is not.
    fn ssh_programs_connect(&mut self) {
        let t = self.strings();
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        let Some(connecting) = &mut p.programs.connecting else {
            return;
        };
        let ended = connecting.follow(&mut self.ssh.kept);
        if connecting.asked.is_some() {
            p.window_asks |= !p.window;
            p.window = true;
        }
        let Some(ended) = ended else {
            return;
        };
        p.programs.connecting = None;
        let left = std::mem::take(&mut p.programs.left);
        p.asked_enough();
        match ended {
            Ok(shell) => p.programs.shell = Some(shell),
            Err(_) if left => {}
            Err(Cannot::Why(Why::Stopped)) => p.programs.search = None,
            Err(cannot) => {
                let text = cannot.text(p.computer(), t);
                if let Some(search) = &mut p.programs.search {
                    search.step = Step::Failed(text);
                }
            }
        }
    }

    /// The search there is over: what it found comes.
    fn ssh_programs_end(&mut self) {
        let t = self.strings();
        let exclude = self.explorer.exclude.clone();
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        let Some(ended) = p.programs.task.as_mut().and_then(Task::poll) else {
            return;
        };
        p.programs.task = None;
        let found = match ended {
            Ended::Done((mut shell, found)) => {
                if !shell.is_over() {
                    p.programs.shell = Some(shell);
                }
                found
            }
            Ended::Lost => Err(vyron_ssh::Fault::Lost),
        };
        let computer = p.computer().to_owned();
        let Some(search) = &mut p.programs.search else {
            return;
        };
        // Another one was asked for meanwhile: it runs next.
        if !matches!(search.step, Step::Runs) {
            return;
        }
        let mut names = match found {
            Ok(names) => names,
            Err(fault) => {
                let why = words::fault(&fault, t);
                search.step = Step::Failed(fill(t.ss_not_searched, &[&computer, &why]));
                return;
            }
        };
        names.retain(|name| {
            search.filter.allows(Path::new(name))
                && !name.split('/').any(|part| exclude.matches(part))
        });
        names.sort_unstable();
        let known: HashSet<&str> = match &p.list {
            Some(list) => list.files.iter().map(String::as_str).collect(),
            None => HashSet::new(),
        };
        let mut found = Found::default();
        let mut folders = BTreeSet::new();
        for name in names {
            if !known.contains(name.as_str()) {
                let parent = name.rsplit_once('/').map_or("", |(parent, _)| parent);
                folders.insert(parent.to_owned());
                found.new.push(name);
            } else if is_only_there(&p.mirror, p.away.as_deref(), &name) {
                found.rest.push_back(name.clone());
                found.all.push(name);
            } else if p.programs.files.len() < LOOKED {
                p.programs.files.push(name);
            }
        }
        p.programs.folders = folders.into_iter().collect();
        let some = !found.rest.is_empty();
        search.step = Step::Found(found);
        if some {
            self.ssh_search_more();
        }
    }

    /// What is new there was looked at: what a search found in it comes.
    pub(super) fn ssh_found_new(&mut self) {
        let Some(p) = &mut self.ssh.project else {
            return;
        };
        if p.programs.asks_to_look() {
            return;
        }
        let Some(Search {
            step: Step::Found(found),
            ..
        }) = &mut p.programs.search
        else {
            return;
        };
        // What the list still does not have cannot be opened here.
        let mut new = std::mem::take(&mut found.new);
        new.retain(|file| is_only_there(&p.mirror, p.away.as_deref(), file));
        if new.is_empty() {
            return;
        }
        found.all.extend(new.iter().cloned());
        found.rest.extend(new);
        found.counted = None;
        self.ssh_search_more();
    }
}

/// Whether this file is in the list, and not here.
fn is_only_there(mirror: &Mirror, away: Option<&Away>, file: &str) -> bool {
    away.is_some_and(|away| away.contains(&mirror.path(file)))
}

impl Found {
    /// Counts those that are not here, when the list is another one.
    fn count(&mut self, mirror: &Mirror, away: Option<&Arc<Away>>) {
        let same = match (&self.counted, away) {
            (Some(before), Some(now)) => Arc::ptr_eq(before, now),
            _ => false,
        };
        if !same {
            let there = |file: &&String| is_only_there(mirror, away.map(|a| &**a), file);
            self.left = self.all.iter().filter(there).count();
            self.counted = away.cloned();
        }
    }
}
