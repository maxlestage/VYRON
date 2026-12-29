//! Which function of the project costs the time of a command, and which one
//! holds its memory (`vyron_understand::costs`).

use super::{Action, ObservatoryState, cpu_color, memory_color};
use super::{Align, Color32, Layout, Palette, RichText, ScrollArea, Sense, Strings, Ui};
use super::{Duration, Instant, Level, Path, PathBuf, Who, Work, duration, fill, mix, vec2};
use super::{Ended, Host};
use crate::measured::Away;
use std::sync::atomic::Ordering;
use vyron_core::process::Place;
use vyron_panel::host::Slow;
use vyron_panel::task::Worker;
use vyron_understand::costs::{self, Costs, Function, Problem, Said, What};

/// The most functions shown.
const MOST: usize = 60;

/// How often what a program writes is given to the window.
const EVERY: Duration = Duration::from_millis(100);

/// What Linux asks for before a program can be recorded, until it restarts.
const ALLOW: &str = "echo 1 | sudo tee /proc/sys/kernel/perf_event_paranoid";

type Found = Result<Costs, Problem>;

/// What was recorded in a project, and what is being recorded.
#[derive(Default)]
pub(super) struct ByFunction {
    pub(super) live: Option<Recording>,
    /// The last one of each kind, the last one last.
    told: Vec<Told>,
    /// The function whose lines are shown: the first one when none was chosen.
    chosen: usize,
}

/// A command being recorded.
pub(super) struct Recording {
    pub(super) command: String,
    what: What,
    pub(super) run: Work<Found, Vec<Said>>,
    /// Where it is.
    at: Said,
    /// The last line written.
    line: String,
    pub(super) started: Instant,
}

/// What was found.
struct Told {
    command: String,
    what: What,
    found: Found,
}

impl ByFunction {
    /// Records `command` in `root`: the person was asked just before.
    pub(super) fn record(&mut self, host: &mut dyn Host, root: &Path, command: &str, what: What) {
        let place = host.runs().enter(Who::Observatory, root);
        // Beside the state of VYRON, and not in the project.
        let within = host.kept_file("recordings");
        let (root, line) = (root.to_path_buf(), command.to_owned());
        let run = Work::spawn("vyron-record", &host.repaint(), move |w| {
            let within = within.unwrap_or_else(std::env::temp_dir);
            recorded(&line, what, (&root, &within), &place, w)
        });
        self.live = Some(Recording {
            command: command.to_owned(),
            what,
            run,
            at: Said::Building,
            line: String::new(),
            started: Instant::now(),
        });
    }

    /// Takes what is being recorded; what to say of it when it is over.
    pub(super) fn poll(&mut self, t: &Strings) -> Option<Option<(Level, String)>> {
        let ended = self.live.as_mut()?.listen()?;
        let live = self.live.take()?;
        let found = match ended {
            Ended::Done(Err(Problem::Stopped)) => return Some(None),
            Ended::Done(found) => found,
            Ended::Lost => Err(Problem::Failed(fill(t.task_lost, &[&t.po_title]))),
        };
        let told = Told {
            command: live.command,
            what: live.what,
            found,
        };
        let said = match &told.found {
            Ok(costs) => (Level::Info, headline(costs, t)),
            Err(why) => {
                let (why, helps) = problem(why, t);
                let text = [&why, helps.unwrap_or_default()].join(" ");
                (Level::Warn, text.trim_end().to_owned())
            }
        };
        self.told.retain(|before| before.what != told.what);
        self.told.push(told);
        self.chosen = 0;
        Some(Some(said))
    }

    /// The functions found, for the other windows.
    pub(super) fn slow(&self) -> Vec<Slow> {
        let found = self.told.iter().filter_map(|told| match &told.found {
            Ok(costs) => Some((told, costs)),
            Err(_) => None,
        });
        found
            .flat_map(|(told, costs)| {
                costs.functions.iter().map(|one| Slow {
                    name: one.name.clone(),
                    file: one.file.clone(),
                    line: one.line,
                    part: one.own as f32 / costs.total.max(1) as f32 * 100.0,
                    share: part(one.own, costs),
                    memory: told.what == What::Memory,
                    command: told.command.clone(),
                })
            })
            .collect()
    }

    /// What is being recorded in a project left.
    pub(super) fn away<'a>(
        &'a self,
        project: &'a PathBuf,
        since: Instant,
    ) -> Option<Away<'a, Found, Vec<Said>>> {
        let live = self.live.as_ref()?;
        Some(Away {
            project,
            command: &live.command,
            run: &live.run,
            since,
        })
    }
}

impl Recording {
    fn listen(&mut self) -> Option<Ended<Found>> {
        let ended = self.run.poll();
        for said in self.run.items().into_iter().flatten() {
            match said {
                Said::Output(line) => self.line = line,
                at => self.at = at,
            }
        }
        ended
    }
}

/// Records on the thread of `w`, and gives what is said by handfuls.
fn recorded(
    command: &str,
    what: What,
    folders: (&Path, &Path),
    place: &Place,
    w: &Worker<Vec<Said>>,
) -> Found {
    let mut waits = Vec::new();
    let mut given = Instant::now();
    let mut say = |said: Said| {
        if place.told_to_stop() {
            w.stop_flag().store(true, Ordering::Relaxed);
        }
        let at_once = !matches!(said, Said::Output(_));
        waits.push(said);
        if at_once || given.elapsed() >= EVERY {
            w.send(std::mem::take(&mut waits));
            given = Instant::now();
        }
    };
    costs::record(command, what, folders, &|| true, w.stop_flag(), &mut say)
}

/// What part `cost` is of all, in hundredths.
fn part(cost: u64, costs: &Costs) -> String {
    let part = cost as f64 / costs.total.max(1) as f64 * 100.0;
    match part {
        _ if cost > 0 && part < 1.0 => "< 1".to_owned(),
        // All of it is only said of all of it.
        _ if cost < costs.total => format!("{:.0}", part.min(99.0)),
        _ => "100".to_owned(),
    }
}

fn figure(what: What, value: u64, t: &Strings) -> String {
    match what {
        What::Time => duration(t, Duration::from_micros(value)),
        What::Memory => t.size(value),
    }
}

/// The function that costs the most, in a sentence.
fn headline(costs: &Costs, t: &Strings) -> String {
    let Some(worst) = costs.functions.first() else {
        return String::new();
    };
    let share = part(worst.own, costs);
    let line = worst.worst_line();
    match costs.what {
        What::Time => fill(t.po_costs_time, &[&worst.name, &share, &line]),
        What::Memory => {
            let all = t.size(costs.total);
            fill(t.po_costs_memory, &[&worst.name, &share, &all, &line])
        }
    }
}

/// Why there is nothing to show, and the command that would help.
fn problem(problem: &Problem, t: &Strings) -> (String, Option<&'static str>) {
    let install = |what: &What| match what {
        What::Time => "cargo install --locked samply",
        What::Memory => "sudo apt install heaptrack",
    };
    let text = match problem {
        Problem::Missing(what) => {
            let text = fill(t.po_no_recorder, &[&what.recorder()]);
            return (text, Some(install(what)));
        }
        Problem::Refused(level) => {
            return (fill(t.po_refused, &[level]), Some(ALLOW));
        }
        Problem::Failed(why) => fill(t.po_record_failed, &[why]),
        Problem::NotHere => t.po_memory_not_here.to_owned(),
        Problem::RunsNothing => t.po_runs_nothing.to_owned(),
        Problem::NotOneProgram => t.po_not_one.to_owned(),
        Problem::NotBuilt => t.po_not_built.to_owned(),
        Problem::NothingSeen => t.po_nothing_seen.to_owned(),
        Problem::NotCaught => t.po_not_caught.to_owned(),
        Problem::Stopped => t.po_stopped.to_owned(),
    };
    (text, None)
}

fn color_of(what: What, colors: &Palette) -> Color32 {
    match what {
        What::Time => cpu_color(colors),
        What::Memory => memory_color(colors),
    }
}

/// Shows what was found, or what is being recorded.
pub(super) fn show(
    ui: &mut Ui,
    state: &mut ObservatoryState,
    t: &Strings,
    colors: &Palette,
) -> Option<Action> {
    let mut action = None;
    let ready = !state.running() && !state.command.trim().is_empty();
    ui.horizontal(|ui| {
        for (what, label) in [
            (What::Time, t.po_record_time),
            (What::Memory, t.po_record_memory),
        ] {
            let button = egui::Button::new(RichText::new(label).size(12.5)).corner_radius(8);
            let button = ui.add_enabled(ready && what.is_seen_here(), button);
            if button
                .on_hover_text(fill(t.po_record_help, &[&what.recorder()]))
                .on_disabled_hover_text(match what.is_seen_here() {
                    true => t.po_hint,
                    false => t.po_memory_not_here,
                })
                .clicked()
            {
                action = Some(Action::Record(what));
            }
        }
    });
    if state.there.is_some() {
        ui.add_space(4.0);
        let said = RichText::new(t.po_recorded_here).size(12.0);
        ui.label(said.color(colors.text_muted));
    }
    ui.add_space(8.0);
    if let Some(live) = &state.functions.live {
        ui.horizontal(|ui| {
            ui.spinner();
            let at = match live.at {
                Said::Building => t.po_building.to_owned(),
                Said::Reading => t.po_reading.to_owned(),
                _ => fill(t.po_recording, &[&live.what.recorder()]),
            };
            ui.label(RichText::new(at).size(13.0));
        });
        let line = RichText::new(&live.line).monospace().size(11.5);
        ui.add(egui::Label::new(line.color(colors.text_muted)).truncate());
        return action;
    }
    let functions = &mut state.functions;
    if let [_, last] = &functions.told[..] {
        // Always in the same place, whichever was recorded last.
        let mut what = last.what;
        ui.horizontal(|ui| {
            for (one, label) in [
                (What::Time, t.po_time_goes),
                (What::Memory, t.po_memory_goes),
            ] {
                ui.selectable_value(&mut what, one, RichText::new(label).size(12.0));
            }
        });
        if what != last.what {
            functions.told.reverse();
            functions.chosen = 0;
        }
        ui.add_space(4.0);
    }
    let Some(told) = functions.told.last() else {
        ui.label(RichText::new(t.po_functions_intro).color(colors.text_muted));
        return action;
    };
    let costs = match &told.found {
        Ok(costs) => costs,
        Err(why) => {
            let (text, helps) = problem(why, t);
            ui.label(RichText::new(text).size(13.0).color(colors.warning));
            if let Some(command) = helps {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(command).monospace().size(12.5));
                    if ui.small_button(t.ex_copy).clicked() {
                        ui.ctx().copy_text(command.to_owned());
                    }
                });
            }
            return action;
        }
    };
    ui.label(RichText::new(headline(costs, t)).size(14.0).strong());
    let all = figure(costs.what, costs.total, t);
    let outside = part(costs.outside, costs);
    let about = fill(t.po_costs_of, &[&told.command, &all, &outside]);
    ui.add(egui::Label::new(RichText::new(about).size(11.5).color(colors.text_muted)).truncate());
    ui.add_space(8.0);
    let (width, height) = (ui.available_width(), ui.available_height().max(120.0));
    let mut chosen = functions.chosen.min(costs.functions.len() - 1);
    // As high as that and no more: the line between them would take it all.
    let both = Layout::left_to_right(Align::Min);
    ui.allocate_ui_with_layout(vec2(width, height), both, |ui| {
        let half = vec2(width * 0.56, height);
        ui.allocate_ui_with_layout(half, Layout::top_down(Align::Min), |ui| {
            ui.set_min_width(half.x);
            list(ui, costs, &mut chosen, t, colors);
        });
        ui.separator();
        let rest = vec2(ui.available_width(), height);
        ui.allocate_ui_with_layout(rest, Layout::top_down(Align::Min), |ui| {
            let opened = lines(ui, costs, &costs.functions[chosen], t, colors);
            action = opened.or(action.take());
        });
    });
    functions.chosen = chosen;
    action
}

/// A bar on the scale of all: what `cost` is of it, and in a paler color what
/// `with` is.
fn bar(ui: &mut Ui, width: f32, (cost, with): (u64, u64), costs: &Costs, colors: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 8.0), Sense::hover());
    let color = color_of(costs.what, colors);
    ui.painter().rect_filled(rect, 3.0, colors.surface);
    let paler = mix(colors.surface, color, 0.35);
    for (value, color) in [(with, paler), (cost, color)] {
        if value > 0 {
            let mut full = rect;
            let part = value as f32 / costs.total.max(1) as f32;
            full.set_width((rect.width() * part.min(1.0)).max(2.0));
            ui.painter().rect_filled(full, 3.0, color);
        }
    }
}

/// The functions, the one that costs the most first.
fn list(ui: &mut Ui, costs: &Costs, chosen: &mut usize, t: &Strings, colors: &Palette) {
    let wide = ui.available_width();
    let title = |ui: &mut Ui, text: &str| {
        ui.label(RichText::new(text).size(11.0).color(colors.text_muted));
    };
    ScrollArea::vertical()
        .id_salt("po-functions")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Grid::new("po-functions-grid")
                .num_columns(4)
                .spacing([12.0, 5.0])
                .show(ui, |ui| {
                    title(ui, t.po_function);
                    title(ui, "");
                    title(ui, t.po_own);
                    title(ui, t.po_with);
                    ui.end_row();
                    for (at, function) in costs.functions.iter().take(MOST).enumerate() {
                        ui.scope(|ui| {
                            ui.set_max_width(wide * 0.42);
                            let name = RichText::new(&function.name).monospace().size(12.0);
                            let place = format!("{}:{}", function.file.display(), function.line);
                            let name = ui.selectable_label(*chosen == at, name);
                            if name.on_hover_text(place).clicked() {
                                *chosen = at;
                            }
                        });
                        let (own, with) = (function.own, function.with);
                        bar(ui, wide * 0.3, (own, with), costs, colors);
                        for cost in [own, with] {
                            let text = format!("{} %", part(cost, costs));
                            ui.label(RichText::new(text).size(12.0))
                                .on_hover_text(figure(costs.what, cost, t));
                        }
                        ui.end_row();
                    }
                });
        });
}

/// The lines of a function that cost the most: a click opens one.
fn lines(
    ui: &mut Ui,
    costs: &Costs,
    function: &Function,
    t: &Strings,
    colors: &Palette,
) -> Option<Action> {
    let mut action = None;
    let title = fill(t.po_lines_of, &[&function.name]);
    ui.label(RichText::new(title).size(12.0).strong());
    let place = function.file.to_string_lossy();
    ui.label(RichText::new(place).size(11.0).color(colors.text_muted));
    ui.add_space(6.0);
    ScrollArea::vertical()
        .id_salt("po-lines")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for line in &function.lines {
                let text = format!("{}  {}", line.line, line.text);
                let text = RichText::new(text).monospace().size(12.0);
                let button = egui::Button::new(text).frame(false).truncate();
                if ui.add(button).on_hover_text(t.po_go_to_line).clicked() {
                    action = Some(Action::Open(function.file.clone(), line.line));
                }
                ui.horizontal(|ui| {
                    let width = ui.available_width() * 0.6;
                    bar(ui, width, (line.cost, line.cost), costs, colors);
                    let text = format!("{} %", part(line.cost, costs));
                    ui.label(RichText::new(text).size(11.0))
                        .on_hover_text(figure(costs.what, line.cost, t));
                });
            }
        });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Folder, Stage};
    use vyron_panel::fake::Fake;
    use vyron_understand::costs::Line;

    fn costs(what: What) -> Costs {
        let function = |name: &str, line, own, with, worst: usize| Function {
            name: name.to_owned(),
            file: "src/panier.rs".into(),
            line,
            own,
            with,
            lines: vec![Line {
                line: worst,
                cost: with,
                text: format!("texte de {worst}"),
            }],
        };
        Costs {
            what,
            total: 4_000_000,
            outside: 20_000,
            functions: vec![
                function("remises", 2, 3_600_000, 3_600_000, 6),
                function("main", 30, 380_000, 3_980_000, 31),
            ],
        }
    }

    /// A recording that ends at once with `found`, or that goes on until it is
    /// stopped.
    fn recording(what: What, found: Option<Found>) -> Recording {
        Recording {
            command: "cargo run".to_owned(),
            what,
            run: Work::spawn("vyron-test-record", &Default::default(), move |w| {
                w.send(vec![Said::Running, Said::Output("bonjour".to_owned())]);
                found.unwrap_or_else(|| {
                    while !w.stop_flag().load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(Problem::Stopped)
                })
            }),
            at: Said::Building,
            line: String::new(),
            started: Instant::now(),
        }
    }

    fn open(folder: &Folder) -> Stage<ObservatoryState> {
        let mut stage = Stage::<ObservatoryState>::open(Fake::on(&folder.0));
        stage.click("By function");
        stage
    }

    #[test]
    fn the_function_that_costs_is_named_and_leads_to_its_line() {
        let folder = Folder::with(&[]);
        let mut stage = open(&folder);
        stage.assert_shows(&["VYRON runs the command once while recording it"]);
        stage.view().functions.live = Some(recording(What::Time, Some(Ok(costs(What::Time)))));
        stage.wait(|p| !p.view.running());
        let said = "remises takes 90 % of the computing time, mostly at line 6.";
        stage.assert_shows(&[said, "cargo run · 4.0 s in all · < 1 % outside your code"]);
        assert_eq!(stage.host().said, [(Level::Info, said.to_owned())]);
        // A part of it is never said to be all of it.
        assert_eq!(part(3_999_999, &costs(What::Time)), "99");
        assert_eq!(part(4_000_000, &costs(What::Time)), "100");
        stage.assert_shows(&["The lines of remises", "6  texte de 6", "90 %"]);
        // The lines are those of the function chosen, and a click opens one.
        stage.click("main");
        stage.assert_shows(&["The lines of main"]);
        stage.click("31  texte de 31");
        let place = (folder.0.join("src/panier.rs"), 30, 0);
        assert_eq!(stage.host().places, [place]);
        assert!(!stage.view().open);
    }

    #[test]
    fn the_time_and_the_memory_are_both_kept() {
        let folder = Folder::with(&[]);
        let mut stage = open(&folder);
        for what in [What::Time, What::Memory] {
            stage.view().functions.live = Some(recording(what, Some(Ok(costs(what)))));
            stage.wait(|p| !p.view.running());
        }
        // Both are told to the other windows, for this project only.
        let slow = stage.view().slow(&folder.0);
        let told: Vec<_> = slow
            .iter()
            .map(|one| (&*one.name, one.line, one.part.round(), one.memory))
            .collect();
        let of = |memory| [("remises", 2, 90.0, memory), ("main", 30, 10.0, memory)];
        assert_eq!(told, [of(false), of(true)].concat());
        assert_eq!(slow[0].share, "90");
        assert!(stage.view().slow(Path::new("elsewhere")).is_empty());
        let memory = "remises holds 90 % of the 3.8 MB the program takes at most";
        stage.assert_shows(&[memory]);
        stage.click("Where the time goes");
        stage.assert_shows(&["remises takes 90 % of the computing time"]);
        stage.click("Where the memory goes");
        stage.assert_shows(&[memory]);
        // One that fails takes the place of the one it was run again for.
        let refused = Problem::Refused("4".to_owned());
        stage.view().functions.live = Some(recording(What::Time, Some(Err(refused))));
        stage.wait(|p| !p.view.running());
        stage.assert_shows(&["(level 4)", ALLOW, "Copy"]);
        let said = stage.host().said.pop().map(|(_, text)| text);
        assert!(said.is_some_and(|text| text.ends_with(ALLOW)));
        stage.click("Where the memory goes");
        stage.assert_shows(&[memory]);
    }

    /// What is refused is said before anything runs, installed or not.
    #[test]
    fn a_command_that_cannot_be_recorded_is_explained() {
        let folder = Folder::with(&[]);
        let mut stage = open(&folder);
        for (command, why) in [
            ("echo ran> it-ran && echo", "Give a single program"),
            ("cargo build", "This command does not run your program."),
        ] {
            stage.view().command = command.to_owned();
            stage.draw();
            stage.click("Record the time");
            // It may be over already.
            stage.wait(|p| !p.view.running());
            stage.draw();
            stage.assert_shows(&[why]);
        }
        assert!(!folder.0.join("it-ran").exists());
        // Nor is one recorded in a project that is not trusted.
        stage.host().held = vec![folder.0.clone()];
        stage.host().said.clear();
        stage.click("Record the time");
        assert!(!stage.view().running());
        let first = stage.host().strings().trust_first.to_owned();
        assert_eq!(stage.host().said, [(Level::Warn, first)]);
    }

    #[test]
    fn one_that_is_stopped_leaves_what_was_there() {
        let folder = Folder::with(&[]);
        let mut stage = open(&folder);
        stage.view().functions.live = Some(recording(What::Time, Some(Ok(costs(What::Time)))));
        stage.wait(|p| !p.view.running());
        stage.host().said.clear();
        stage.view().functions.live = Some(recording(What::Time, None));
        stage.wait(|p| {
            p.view
                .functions
                .live
                .as_ref()
                .is_some_and(|l| !l.line.is_empty())
        });
        stage.draw();
        stage.assert_shows(&["The program is running, recorded by samply", "bonjour"]);
        stage.click("Stop");
        stage.wait(|p| !p.view.running());
        assert_eq!(stage.host().said, []);
        stage.draw();
        stage.assert_shows(&["remises takes 90 %"]);
    }

    #[test]
    fn a_recording_goes_on_in_a_project_left_or_stops_with_it() {
        let (first, second) = (Folder::with(&[]), Folder::with(&[]));
        for goes_on in [true, false] {
            let mut stage = open(&first);
            stage.host().goes_on = goes_on;
            stage.view().functions.live = Some(recording(What::Time, None));
            stage.goes_to(Some(&second.0));
            assert!(!stage.view().running());
            use vyron_panel::tool::Tool;
            let away = stage.view().away(&first.0);
            assert_eq!(away.is_some(), goes_on);
            if goes_on {
                stage.draw();
                stage.assert_shows(&["Goes on: cargo run"]);
                stage.goes_to(Some(&first.0));
                assert!(stage.view().running());
                stage.goes_to(Some(&second.0));
                stage.click("Stop");
                stage.wait(|p| p.view.away(&first.0).is_none());
            }
            stage.goes_to(Some(&first.0));
            assert!(!stage.view().running());
            let why = stage.view().error.clone();
            let stopped = why.is_some_and(|why| why.starts_with("Stopped with its project"));
            assert_eq!(stopped, !goes_on);
        }
    }

    /// The graph is opened first: this window did not see the project change.
    #[test]
    fn what_was_measured_in_a_project_left_is_still_told() {
        let (first, second) = (Folder::with(&[]), Folder::with(&[]));
        let mut stage = open(&first);
        stage.view().functions.live = Some(recording(What::Time, Some(Ok(costs(What::Time)))));
        stage.wait(|p| !p.view.running());
        stage.goes_to(Some(&second.0));
        stage.draw();
        assert!(stage.view().slow(&second.0).is_empty());
        assert_eq!(stage.view().slow(&first.0).len(), 2);
    }
}
