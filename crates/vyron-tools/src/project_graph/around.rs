//! What Project Graph shows around the files and the functions: the security
//! problems found in them, and the agents that work on them.

use super::functions::Asked;
use super::making::{self, MARKED, Making, Sources};
use crate::security_scanner::{colour, severity_name, texts};
use egui::{RichText, Ui};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::host::{AtWork, Host, Slow};
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_panel::task::{self, Task};
use vyron_security::security::{Finding, Report, Severity};
use vyron_understand::graph::Graph;

/// How many rows a list has at most.
const ROWS: usize = 20;

/// The problems and the agents of the project shown.
#[derive(Default)]
pub struct Around {
    /// What Security Scanner finds in the project, once read.
    pub security: Option<Report>,
    job: Option<Task<Report>>,
    /// The gravest problem of each file and of each folder, tests aside.
    worst: HashMap<PathBuf, Severity>,
    /// The agents that work in the project, or whose changes wait. Set
    /// before each drawing.
    pub agents: Vec<AtWork>,
    /// The functions that were measured. Set before each drawing.
    pub slow: Vec<Slow>,
    /// How the project is made, once read.
    pub making: Option<Making>,
    making_job: Option<Task<Making>>,
}

/// What is chosen, as its problems and its agents are looked for.
#[derive(Debug, Clone)]
pub enum Spot {
    /// The whole project.
    Project,
    /// The files right in a folder.
    Folder(PathBuf),
    /// A file, or some of its lines, from 1.
    File(PathBuf, Option<(usize, usize)>),
}

impl Spot {
    fn has(&self, file: &Path, line: Option<usize>) -> bool {
        match self {
            Spot::Project => true,
            Spot::Folder(folder) => file.parent() == Some(folder.as_path()),
            Spot::File(chosen, lines) => {
                file == chosen
                    && match (lines, line) {
                        (Some((first, last)), Some(line)) => (*first..=*last).contains(&line),
                        _ => true,
                    }
            }
        }
    }
}

impl Around {
    /// Reads the problems of a project, the ones before being forgotten.
    pub fn read(&mut self, root: PathBuf, host: &mut dyn Host) {
        let exclude = host.exclude();
        self.forget();
        let work = move |w: &task::Worker<()>| {
            vyron_security::security::scan(&root, &exclude, w.stop_flag())
        };
        self.job = Some(Task::spawn("vyron-graph-security", &host.repaint(), work));
    }

    /// Lets go of what was read.
    pub fn forget(&mut self) {
        *self = Around::default();
    }

    /// Reads what tries and builds the files of this graph.
    pub fn read_making(&mut self, root: &Path, graph: Graph, host: &mut dyn Host) {
        let sources = Sources::of(root, host);
        let work = move |w: &task::Worker<()>| sources.read(&graph, w.stop_flag());
        self.making_job = Some(Task::spawn("vyron-graph-making", &host.repaint(), work));
    }

    /// Stops reading.
    pub fn stop(&mut self) {
        self.job = None;
        self.making_job = None;
    }

    /// Whether the problems are being read.
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// Whether it is being read how the project is made.
    pub fn reading_making(&self) -> bool {
        self.making_job.is_some()
    }

    /// Takes what was read.
    pub fn poll(&mut self, host: &mut dyn Host) {
        if let Some(making) = task::take(&mut self.making_job, host, |t| t.pg_title) {
            self.making = Some(making);
        }
        let Some(report) = task::take(&mut self.job, host, |t| t.pg_title) else {
            return;
        };
        self.worst.clear();
        // The gravest come first.
        for finding in report.findings.iter().filter(|f| !f.in_tests) {
            let severity = finding.rule.severity;
            let folder = finding.file.parent().map(Path::to_path_buf);
            for place in folder.into_iter().chain([finding.file.clone()]) {
                self.worst.entry(place).or_insert(severity);
            }
        }
        self.security = Some(report);
    }

    /// The gravest problem of a file or of a folder of the drawing.
    pub fn worst(&self, place: &Path) -> Option<Severity> {
        self.worst.get(place).copied()
    }

    /// The files, or their folders, where an agent is.
    pub fn busy(&self, by_folder: bool) -> HashSet<&Path> {
        let files = self.agents.iter().flat_map(|a| &a.files);
        files
            .filter_map(|file| if by_folder { file.parent() } else { Some(file) })
            .collect()
    }

    /// The files, or their folders, where a function costs much.
    pub fn hot(&self, by_folder: bool) -> HashSet<&Path> {
        let marked = self.slow.iter().filter(|slow| slow.part >= MARKED);
        marked
            .filter_map(|slow| match by_folder {
                true => slow.file.parent(),
                false => Some(&*slow.file),
            })
            .collect()
    }

    /// The functions that were measured there.
    pub fn slow<'a>(&'a self, spot: &'a Spot) -> impl Iterator<Item = &'a Slow> {
        self.slow
            .iter()
            .filter(move |slow| spot.has(&slow.file, Some(slow.line)))
    }

    /// The problems found there, the gravest first.
    pub fn findings<'a>(&'a self, spot: &'a Spot) -> impl Iterator<Item = &'a Finding> {
        let all = self.security.iter().flat_map(|report| &report.findings);
        all.filter(move |f| spot.has(&f.file, Some(f.line + 1)))
    }

    /// The agents that are there.
    pub fn agents<'a>(&'a self, spot: &'a Spot) -> impl Iterator<Item = &'a AtWork> {
        let here = move |a: &&AtWork| match spot {
            Spot::Project => true,
            _ => a.files.iter().any(|file| spot.has(file, None)),
        };
        self.agents.iter().filter(here)
    }
}

/// All that is around what is chosen: what a click there asks for.
pub fn all(
    ui: &mut Ui,
    around: &Around,
    spot: &Spot,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let agent = agents(ui, around, spot, t, colors);
    let slow = making::slow(ui, around, spot, t, colors);
    let problem = security(ui, around, spot, t, colors);
    let maker = making::makers(ui, around, spot, t, colors);
    agent.or(slow).or(problem).or(maker)
}

/// The agents that are there; nothing when there is none.
fn agents(
    ui: &mut Ui,
    around: &Around,
    spot: &Spot,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    let here: Vec<&AtWork> = around.agents(spot).collect();
    if here.is_empty() {
        return None;
    }
    let mut asked = None;
    ui.add_space(6.0);
    let title = fill(t.pg_agents, &[&here.len()]);
    ui.label(RichText::new(title).color(colors.accent).strong());
    for agent in here {
        let link = ui.link(RichText::new(&agent.about).size(12.0));
        if link.on_hover_text(t.pg_agent_open).clicked() {
            asked = Some(Asked::Agent(agent.id));
        }
        let small = |text: &str| RichText::new(text).size(11.0).color(colors.text_muted);
        ui.add(egui::Label::new(small(&agent.state)).wrap());
        // Where it is, when that is not what is looked at.
        if !matches!(spot, Spot::File(..)) {
            for file in &agent.files {
                let name = RichText::new(file.display().to_string()).size(11.0);
                if ui.link(name).clicked() {
                    asked = Some(Asked::File(file.clone()));
                }
            }
        }
    }
    asked
}

/// The security problems found there.
fn security(
    ui: &mut Ui,
    around: &Around,
    spot: &Spot,
    t: &Strings,
    colors: &Palette,
) -> Option<Asked> {
    ui.add_space(6.0);
    let muted = |text: &str| RichText::new(text).size(12.0).color(colors.text_muted);
    if around.security.is_none() {
        if around.reading() {
            ui.horizontal(|ui| {
                vyron_panel::spinner::spinner(ui);
                ui.label(muted(t.pg_security_reading));
            });
        }
        return None;
    }
    let found: Vec<&Finding> = around.findings(spot).collect();
    if found.is_empty() {
        ui.add(egui::Label::new(muted(t.pg_security_none)).wrap());
        return None;
    }
    let real = found.iter().filter(|f| !f.in_tests);
    let color = real.map(|f| f.rule.severity).min();
    let color = color.map_or(colors.text_muted, |severity| colour(severity, colors));
    let title = fill(t.pg_security, &[&found.len()]);
    ui.label(RichText::new(title).color(color).strong());
    let mut asked = None;
    for finding in found.iter().take(ROWS) {
        let (name, advice) = texts(t, finding.rule.id);
        let severity = finding.rule.severity;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = 0.0;
            ui.label(
                RichText::new(icons::SHIELD)
                    .size(12.0)
                    .color(colour(severity, colors)),
            );
            let link = ui.link(RichText::new(name).size(12.0));
            if link.on_hover_text(advice).clicked() {
                asked = Some(Asked::Open(finding.file.clone(), finding.line + 1));
            }
        });
        let mut said = match spot {
            Spot::File(..) => fill(t.pg_line, &[&(finding.line + 1)]),
            _ => format!("{}:{}", finding.file.display(), finding.line + 1),
        };
        said = format!("{} · {said}", severity_name(severity, t));
        if finding.in_tests {
            said = format!("{said} · {}", t.sc_in_tests);
        }
        ui.label(RichText::new(said).size(11.0).color(colors.text_muted));
    }
    if found.len() > ROWS {
        ui.label(muted(&fill(t.pg_more, &[&(found.len() - ROWS)])));
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::super::GraphState;
    use crate::stage::{Folder, Stage};
    use std::path::{Path, PathBuf};
    use vyron_panel::fake::Fake;
    use vyron_panel::host::AtWork;
    use vyron_security::security::Severity;

    const PACK: &str = "import subprocess\n\n\ndef pack(name):\n    subprocess.run(\"tar cf \" + name, shell=True)\n\n\ndef weigh(bag):\n    return len(bag)\n";

    fn shop() -> Folder {
        Folder::with(&[
            ("shop/pack.py", PACK),
            (
                "shop/cart.py",
                "from shop.pack import weigh\n\n\ndef total(bag):\n    return weigh(bag)\n",
            ),
            ("app/main.py", "from shop.cart import total\n\ntotal([])\n"),
        ])
    }

    fn agent(id: u64, about: &str, file: &str) -> AtWork {
        AtWork {
            id,
            about: about.to_owned(),
            state: "At work".to_owned(),
            files: vec![PathBuf::from(file)],
        }
    }

    fn open(folder: &Folder, answer: &str) -> Stage<GraphState> {
        let mut host = Fake::on(&folder.0);
        host.answer = answer.to_owned();
        host.agents = vec![
            agent(4, "Pack without a shell", "shop/pack.py"),
            agent(7, "Tidy the start", "app/main.py"),
        ];
        let mut stage = Stage::<GraphState>::open(host);
        stage.wait(|p| p.view.functions.code.is_some() && !p.view.is_busy());
        stage
    }

    fn find(stage: &mut Stage<GraphState>, name: &str) {
        stage.view().search = name.to_owned();
        stage.view().find();
        stage.draw();
    }

    #[test]
    fn a_problem_and_an_agent_are_shown_where_they_are() {
        let folder = shop();
        let mut stage = open(&folder, "");
        // For the whole project, each with its place.
        let pack = Path::new("shop").join("pack.py");
        let problem = "Command run through a shell";
        let place = format!("High · {}:5", pack.display());
        stage.assert_shows(&["Security (1)", problem, &place, "Agents here (2)"]);
        stage.assert_shows(&["Pack without a shell", "Tidy the start", "At work"]);
        // A small project: each dot has its name, the marks say of which file
        // they are.
        stage.assert_shows(&["cart.py", "pack.py"]);
        // In the drawing: the file, and the folder it is in.
        let around = &stage.view().around;
        for (place, worst) in [
            ("shop/pack.py", Some(Severity::High)),
            ("shop", Some(Severity::High)),
            ("shop/cart.py", None),
            ("app", None),
        ] {
            assert_eq!(around.worst(Path::new(place)), worst, "{place}");
        }
        assert!(around.busy(false).contains(Path::new("shop/pack.py")));
        assert!(!around.busy(false).contains(Path::new("shop/cart.py")));
        assert!(around.busy(true).contains(Path::new("app")));

        // The place of the agent leads to its file: that one only is there.
        let read = |stage: &mut Stage<GraphState>| stage.wait(|p| !p.view.is_busy());
        find(&mut stage, "pack.py");
        read(&mut stage);
        stage.assert_shows(&["Security (1)", "High · line 5", "Agents here (1)"]);
        stage.assert_hides(&["Tidy the start"]);
        // The function that has the problem, and the one that has not.
        stage.click("pack");
        read(&mut stage);
        stage.assert_shows(&["Security (1)", problem, "Agents here (1)"]);
        stage.click("Back to the file");
        read(&mut stage);
        stage.click("weigh");
        read(&mut stage);
        stage.assert_shows(&["find nothing here"]);
        stage.assert_hides(&["Security (", problem]);
        // A file where nothing is.
        stage.view().functions.chosen = None;
        find(&mut stage, "cart.py");
        read(&mut stage);
        stage.assert_shows(&["find nothing here"]);
        stage.assert_hides(&["Agents here"]);
    }

    #[test]
    fn a_click_leads_to_the_line_and_to_the_conversation() {
        let folder = shop();
        let mut stage = open(&folder, "");
        stage.click("Command run through a shell");
        let pack = folder.0.join("shop").join("pack.py");
        assert_eq!(stage.host().places, [(pack, 4, 0)]);
        assert!(!stage.view().open);

        let mut stage = open(&folder, "");
        stage.click("Pack without a shell");
        assert_eq!(stage.host().agents_shown, [4]);
        assert!(!stage.view().open);

        // By folder, the place of an agent leads to the folder.
        let mut stage = open(&folder, "");
        stage.click(&Path::new("app/main.py").display().to_string());
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&["3 lines", "Agents here (1)", "Tidy the start"]);
        assert!(stage.view().open);
    }

    #[test]
    fn an_answer_leads_to_what_it_cites() {
        let folder = shop();
        let answer = "`names[1]` aside, pack [1] runs a shell [2], and an agent is at it [3]. See also [99].";
        let mut stage = open(&folder, answer);
        find(&mut stage, "pack.py");
        stage.wait(|p| !p.view.is_busy());
        stage.click("pack");
        stage.wait(|p| !p.view.is_busy());
        stage.view().question.text = "What is wrong here?".to_owned();
        stage.draw();
        stage.view().question.ask();
        stage.draw();
        stage.draw();
        // What the model was given: what is looked at, what is around, the
        // code, and the question.
        let asked = stage.host().asked.clone();
        assert_eq!(asked.len(), 1);
        for said in [
            "[1] pack ",
            "No test goes through it.",
            "[2] Command run through a shell (High)",
            "[3] Pack without a shell: At work",
            "subprocess.run(",
            "The question: What is wrong here?",
        ] {
            assert!(asked[0].contains(said), "{said}: {}", asked[0]);
        }
        assert!(!asked[0].contains("def weigh"), "{}", asked[0]);
        assert!(!asked[0].contains("Tidy the start"), "{}", asked[0]);
        // What it cites is listed; what it was never given is told.
        stage.assert_shows(&[
            "About pack",
            "What is wrong here?",
            "Cited in the answer (3)",
        ]);
        stage.assert_shows(&["It also cites [99], which VYRON never gave it"]);
        let row = |stage: &Stage<GraphState>, start: &str| {
            let mut texts = stage.texts().into_iter();
            texts.find(|text| text.starts_with(start)).expect("a row")
        };
        let agent = row(&stage, "[3] ");
        // The answer stays while something else is looked at, and its links
        // lead where they said.
        find(&mut stage, "cart.py");
        stage.wait(|p| !p.view.is_busy());
        let named = row(&stage, "[1] ");
        stage.click(&named);
        stage.wait(|p| !p.view.is_busy());
        let chosen = stage.view().functions.chosen.as_ref().map(|c| c.item);
        let code = stage.view().functions.code.as_ref().unwrap();
        assert_eq!(code.items[chosen.expect("a function")].name, "pack");
        stage.click(&agent);
        assert_eq!(stage.host().agents_shown, [4]);
    }

    #[test]
    fn an_answer_that_cites_nothing_says_so() {
        let folder = shop();
        let mut stage = open(&folder, "All is well: `prices[0]` is read.");
        stage.view().question.text = "How is it?".to_owned();
        stage.view().question.ask();
        stage.draw();
        stage.draw();
        let asked = stage.host().asked[0].clone();
        assert!(
            asked.contains("the whole project: 3 files, 2 links"),
            "{asked}"
        );
        stage.assert_shows(&[
            "About the project",
            "This answer cites nothing of the graph",
        ]);
        stage.assert_hides(&["Cited in the answer"]);
    }
}
