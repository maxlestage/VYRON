//! Another solution of a mission, by the agent or the model chosen now, and
//! the two of them tried: what [`vyron_panels::solutions`] shows and asks.

use crate::workbench::Workbench;
use vyron_agent::Permit;
use vyron_agent::solutions::{self as engine, Trial};
use vyron_ai::Role;
use vyron_panel::task::{Ended, Task};
use vyron_panels::changes::{self, Want};
use vyron_panels::noted;
use vyron_panels::solutions::{self, Asked, Comparison, May};

impl Workbench {
    /// Whether the mission of this turn was given for the project open now.
    fn solution_is_here(&self, turn: usize) -> bool {
        let turn = self.ai.assistant.turns.get(turn);
        let project = turn.and_then(|turn| turn.project.clone());
        project.is_some() && project == self.open_root()
    }

    /// What can be done now of the solutions on screen.
    pub(crate) fn solutions_may(&self, turn: usize) -> May {
        let assistant = &self.ai.assistant;
        let here = self.solution_is_here(turn);
        May {
            act: here && !assistant.is_answering() && assistant.keeping.is_none(),
            run: here && self.open_root().is_some_and(|root| !self.is_held(&root)),
        }
    }

    /// Does what a click asked.
    pub(crate) fn solutions_asked(&mut self, asked: Asked) {
        match asked {
            Asked::Another(turn) => self.solutions_another(turn),
            Asked::Try => self.solutions_try(),
            Asked::Stop => {
                if let Some(state) = &mut self.ai.assistant.comparison {
                    state.work = None;
                    state.doing = None;
                }
            }
            Asked::Keep { kept, other } => self.solutions_keep(kept, other),
        }
    }

    /// Gives the mission of this turn again, to whom is chosen now. It works
    /// in a copy, and is told nothing of the first solution.
    fn solutions_another(&mut self, place: usize) {
        if !self.solutions_may(place).act {
            return;
        }
        let root = self.open_root();
        let turns = &mut self.ai.assistant.turns;
        let next = turns.iter().filter_map(|t| t.solution).max().unwrap_or(0) + 1;
        let external = (turns[place].external.as_deref()).map(|run| run.request.clone());
        let (question, context, mentions) = match external {
            Some(request) => (request.question, request.context, request.mentions),
            None => {
                let asked = place.checked_sub(1).map(|i| &turns[i]);
                let Some(asked) = asked.filter(|turn| turn.role == Role::User) else {
                    return;
                };
                let (text, context) = (asked.text.clone(), asked.context.clone());
                (text, context, asked.mentions.clone())
            }
        };
        let id = *turns[place].solution.get_or_insert(next);
        if let Some(run) = &self.ai.assistant.turns[place].run {
            self.ai.assistant.specialty = run.specialty;
            self.ai.assistant.then = run.then.clone();
        }
        self.ai.assistant.other = Some(id);
        self.ai.assistant.to_end = true;
        self.ask_with(root, question, context, mentions, true);
        // It could not start: the next mission is like any other.
        if !self.ai.assistant.is_answering() {
            self.ai.assistant.other = None;
        }
    }

    /// Tries both, each in a copy of the project: the click is the leave for
    /// the command shown above it.
    fn solutions_try(&mut self) {
        let turns = &self.ai.assistant.turns;
        let Some(pair) = solutions::pair(turns) else {
            return;
        };
        let may = self.solutions_may(pair[1]);
        let Some(root) = self.open_root().filter(|_| may.act) else {
            return;
        };
        // What is typed is part of the project the solutions go in.
        self.save_files();
        let turns = &self.ai.assistant.turns;
        let ticked = solutions::ticked(turns, pair);
        let parts = pair.map(|i| solutions::parts(&turns[i]));
        let held = self.is_held(&root);
        let permit = Permit::new(!held);
        let (place, wall) = (self.agent_copies(), self.app.wall.clone());
        let exclude = self.config.settings.files.exclude.clone();
        let Some(state) = &mut self.ai.assistant.comparison else {
            return;
        };
        let trial = Trial {
            root,
            exclude,
            place,
            wall,
            command: state.command.clone(),
            permit: permit.clone(),
            solutions: parts,
        };
        let work = Task::spawn("vyron-solutions", &self.repaint, move |w| {
            engine::compare(&trial, w.stop_flag(), |doing| w.send(doing))
        });
        state.lost = false;
        state.tried = None;
        state.doing = None;
        state.work = Some((work, ticked, permit));
    }

    /// Writes this solution. The other is refused once it is in the project:
    /// not before, or a disk that says no would lose both.
    fn solutions_keep(&mut self, kept: usize, other: usize) {
        if !self.solutions_may(kept).act {
            return;
        }
        if let Some(state) = &mut self.ai.assistant.comparison {
            state.work = None;
        }
        self.ai.assistant.keeping = Some((kept, other));
        let ctx = self.repaint.get().cloned().unwrap_or_default();
        let turn = self.ai.assistant.turns.get_mut(kept);
        match turn.and_then(|turn| turn.run.as_deref_mut()) {
            Some(run) => run.write_accepted(&ctx),
            None => self.external_files(kept, Want::Write),
        }
    }

    /// Takes what came of the trial, and of the solution being written.
    pub(crate) fn solutions_poll(&mut self) {
        self.solutions_kept();
        let pair = solutions::pair(&self.ai.assistant.turns);
        let Some(pair) = pair.filter(|pair| self.solution_is_here(pair[1])) else {
            self.ai.assistant.comparison = None;
            return;
        };
        let run = self.solutions_may(pair[1]).run;
        let walled = self.app.wall.is_some();
        let assistant = &mut self.ai.assistant;
        let Some(id) = assistant.turns[pair[1]].solution else {
            return;
        };
        assistant.comparison.take_if(|state| state.id != id);
        if assistant.comparison.is_none() {
            let root = assistant.turns[pair[1]].project.as_deref();
            let command = root.and_then(|root| vyron_agent::proof::command(root, None));
            assistant.comparison = Some(Comparison::new(id, command, walled));
        }
        let Some(state) = &mut assistant.comparison else {
            return;
        };
        let Some((work, _, permit)) = &mut state.work else {
            return;
        };
        if permit.may_run() && !run {
            // The folder is not trusted any more: nothing of it runs.
            permit.withdraw();
            state.work = None;
            return;
        }
        let ended = work.poll();
        state.doing = work.items().pop().or(state.doing);
        let Some(ended) = ended else {
            return;
        };
        let ticked = state.work.take().map(|(_, ticked, _)| ticked);
        state.doing = None;
        match ended {
            Ended::Done(both) => state.tried = both.zip(ticked),
            Ended::Lost => state.lost = true,
        }
    }

    /// Refuses the other solution, once the one kept is in the project.
    fn solutions_kept(&mut self) {
        let Some((kept, other)) = self.ai.assistant.keeping else {
            return;
        };
        let turns = &mut self.ai.assistant.turns;
        let Some(turn) = turns.get(kept) else {
            self.ai.assistant.keeping = None;
            return;
        };
        if solutions::is_writing(turn) {
            return;
        }
        let written = solutions::is_written(turn);
        self.ai.assistant.keeping = None;
        let turns = &mut self.ai.assistant.turns;
        // Not all of it was: the other may still be the one to keep.
        let Some(turn) = turns.get_mut(other).filter(|_| written) else {
            return;
        };
        if let Some(run) = turn.run.as_deref_mut() {
            run.refuse_all();
        } else if let Some(run) = turn.external.as_deref_mut()
            && let Some(end) = &mut run.end
        {
            noted::decided(&run.scribe, &mut end.files, changes::refuse_all);
        }
    }
}
