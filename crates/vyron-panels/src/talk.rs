//! The conversation with the assistant, kept from one launch to the next:
//! what was asked and answered, and what the agent did, never what the files
//! held. A mission cut short by the end of VYRON is offered again.

use crate::agent::{Asked, Run, Step, act_text, fold};
use crate::ai::{Context, Turn};
use egui::{Frame, Label, Margin, RichText, Ui};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;
use vyron_agent::{Act, Outcome, Specialty, Spent};
use vyron_ai::Role;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::safe_file::{self, Parsed};
use vyron_panel::icons;
use vyron_panel::look::{Palette, mix};
use vyron_security::veil::Known;

/// The version of the file, raised when an older VYRON would misread it.
pub const VERSION: u32 = 2;

/// The most messages kept: the oldest go first.
const MOST_SAID: usize = 200;

/// The most text kept, in bytes: the oldest messages go first.
const MOST_TEXT: usize = 1 << 20;

/// The most conversations kept beside: the oldest go first.
const MOST_BESIDE: usize = 20;

/// The most actions kept of a mission: the last ones.
const MOST_DID: usize = 200;

/// A conversation, as it is on the disk.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Talk {
    /// The version of the file.
    pub version: u32,
    /// The messages, in their order.
    pub said: Vec<Said>,
    /// The conversations beside it, of the other agents: the messages of
    /// each.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub beside: Vec<Vec<Said>>,
}

/// A message kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Said {
    /// Whether the person says it; else the assistant.
    pub person: bool,
    /// What is said, its secrets hidden.
    pub text: String,
    /// It was said with a private file read: the text is not kept.
    pub withheld: bool,
    /// The model that answered.
    pub model: String,
    /// The names of what went with it, not their text.
    pub with: Vec<String>,
    /// The name of the external agent that answered; else none.
    pub agent: String,
    /// What the agent did, when it is a mission.
    pub mission: Option<Mission>,
}

/// A mission of the agent, kept: what it did, not what it read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mission {
    /// Its actions, in their order.
    pub did: Vec<Did>,
    /// The files it changed, by their paths in the project.
    pub files: Vec<String>,
    /// How it ended.
    pub end: End,
    /// What it spent.
    pub spent: Kept,
    /// It worked in a copy of the project.
    pub in_copy: bool,
    /// Whether its tests prove what it did; none when it changed nothing, or
    /// for a VYRON that did not say it yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proved: Option<bool>,
    /// What its agent was there for, by its name; empty for the one that
    /// does whatever is asked.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub specialty: String,
    /// What those after it were there for, in their order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub then: Vec<String>,
}

/// An action, as the person read it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Did {
    /// What it was.
    pub text: String,
    /// Whether it came to its end, and well.
    pub well: bool,
}

/// How a mission ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    /// It did not: VYRON was closed, or stopped, while it worked.
    #[default]
    Interrupted,
    /// It was done.
    Done,
    /// It stopped before: the person, a limit or an error stopped it, or it
    /// was resumed or given up after it was interrupted.
    Stopped,
}

/// What a mission spent, on the disk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// The replies of the model.
    pub steps: usize,
    /// The tokens.
    pub tokens: u64,
    /// The seconds at work.
    pub seconds: u64,
    /// The files changed.
    pub files: usize,
    /// The commands and the tests run.
    pub commands: usize,
}

impl From<Spent> for Kept {
    fn from(spent: Spent) -> Kept {
        Kept {
            steps: spent.steps,
            tokens: spent.tokens,
            seconds: spent.time.as_secs(),
            files: spent.files,
            commands: spent.commands,
        }
    }
}

impl From<Kept> for Spent {
    fn from(kept: Kept) -> Spent {
        Spent {
            steps: kept.steps,
            tokens: kept.tokens,
            time: Duration::from_secs(kept.seconds),
            files: kept.files,
            commands: kept.commands,
        }
    }
}

/// A message of another launch, in the conversation.
#[derive(Debug, Clone, Default)]
pub struct Past {
    /// Its text was not kept.
    pub withheld: bool,
    /// The name of the external agent that answered; else none.
    pub agent: String,
    /// What the agent did, when it was a mission.
    pub mission: Option<Mission>,
    /// Its actions are shown.
    pub open: bool,
    /// It is the last message, and nothing is at work: an interrupted
    /// mission can be resumed.
    pub last: bool,
}

impl Mission {
    /// What is kept of a mission: of one that read a private file, only the
    /// actions on files, that say no more than their paths.
    fn of(run: &Run, private: bool, t: &Strings) -> Mission {
        let mut did: Vec<Did> = run
            .steps
            .iter()
            .filter_map(|step| match step {
                Step::Act(act, result, _) => {
                    let on_file = matches!(
                        act,
                        Act::List(_)
                            | Act::Read(..)
                            | Act::Edit(_)
                            | Act::Write(..)
                            | Act::Delete(_)
                    );
                    (on_file || !private).then(|| Did {
                        text: act_text(act, t).1,
                        well: result.as_ref().is_some_and(|(well, _)| *well),
                    })
                }
                _ => None,
            })
            .collect();
        did.drain(..did.len().saturating_sub(MOST_DID));
        let files = run.touched.iter().map(|file| {
            let path = file.strip_prefix(&run.root).unwrap_or(file);
            path.to_string_lossy().replace('\\', "/")
        });
        Mission {
            did,
            files: files.collect(),
            end: match run.outcome {
                None => End::Interrupted,
                Some(Outcome::Done(_)) => End::Done,
                Some(_) => End::Stopped,
            },
            spent: run.spent.into(),
            in_copy: run.copy.is_some(),
            proved: run.verdict.as_ref().and_then(|v| v.holds()),
            specialty: match run.specialty {
                Specialty::General => String::new(),
                specialty => specialty.id().to_owned(),
            },
            then: run.then.iter().map(|each| each.id().to_owned()).collect(),
        }
    }

    /// What the model is told of a mission it takes up again: what was done,
    /// not what was read.
    pub fn brief(&self) -> String {
        if self.in_copy {
            // What it did went away with the copy: telling it would have it
            // believed done.
            return "You had started this task in a copy of the project, and the editor was \
                    closed: the copy is gone, and nothing you did is in the project. Do the \
                    task again from its start.\n"
                .to_owned();
        }
        let mut out = String::from(
            "This task was interrupted before its end: the editor was closed. \
             What you had done, in order:\n",
        );
        for did in &self.did {
            let how = if did.well { "done" } else { "not done" };
            out.push_str(&format!("- {} ({how})\n", did.text));
        }
        if !self.files.is_empty() {
            let files = self.files.join(", ");
            out.push_str(&format!("The files you had changed: {files}.\n"));
        }
        out.push_str(
            "The files are now as they are on the disk: read them again before \
             you change them. A change you had only proposed is lost: propose it \
             again. Do not do again what is done, and finish the task.\n",
        );
        out
    }
}

impl Said {
    /// What is kept of a message; none when there is nothing to keep.
    fn of(turn: &Turn, t: &Strings) -> Option<Said> {
        let person = turn.role == Role::User;
        let past = turn.past.clone().unwrap_or_default();
        let private = !turn.private.is_empty();
        let mission = match &turn.run {
            Some(run) => Some(Mission::of(run, private, t)),
            None => past.mission,
        };
        let agent = turn.external.as_ref().map(|run| run.name.clone());
        let withheld = past.withheld || (private && !turn.text.is_empty());
        let agent = agent.unwrap_or(past.agent);
        if turn.text.is_empty() && mission.is_none() && !withheld && agent.is_empty() {
            return None;
        }
        let with = turn.context.iter().chain(&turn.mentions);
        Some(Said {
            person,
            text: if withheld {
                String::new()
            } else {
                turn.text.clone()
            },
            withheld,
            model: turn.model.clone(),
            with: with.map(|c| c.label.clone()).collect(),
            agent,
            mission,
        })
    }

    /// The message again, in the conversation of the project in `root`.
    fn turn(self, root: &Path) -> Turn {
        let role = if self.person {
            Role::User
        } else {
            Role::Assistant
        };
        let mut turn = Turn::new(role, self.text, None);
        turn.model = self.model;
        turn.project = Some(root.to_path_buf());
        if self.person {
            turn.mentions = self.with.into_iter().map(name_only).collect();
        } else {
            turn.past = Some(Past {
                withheld: self.withheld,
                agent: self.agent,
                mission: self.mission,
                ..Past::default()
            });
        }
        turn
    }

    /// How much text it holds.
    fn len(&self) -> usize {
        let did = self.mission.iter().flat_map(|m| &m.did);
        self.text.len() + did.map(|d| d.text.len()).sum::<usize>()
    }
}

/// What went with a question of another launch: its name, its text gone.
fn name_only(label: String) -> Context {
    Context {
        label,
        language: String::new(),
        text: String::new(),
        caret: None,
        file: None,
    }
}

/// Hides the secrets of what is said, and lets the oldest messages go when
/// there are too many.
fn hide(all: &mut Vec<Said>, known: &mut Known) {
    let mut room = MOST_TEXT;
    let fits = all.iter().rev().take(MOST_SAID).take_while(|said| {
        let len = said.len();
        let fits = len <= room;
        room = room.saturating_sub(len);
        fits
    });
    // The last one always stays, what it says being too long or not.
    let stay = fits.count().max(1);
    all.drain(..all.len().saturating_sub(stay));
    let mut hide = |text: &mut String| {
        let hidden = known.hide(text, 0..text.len());
        *text = vyron_security::secrets::mask_text(&hidden);
    };
    for said in all.iter_mut() {
        hide(&mut said.text);
        said.with.iter_mut().for_each(&mut hide);
        let did = said.mission.iter_mut().flat_map(|m| &mut m.did);
        did.for_each(|did| hide(&mut did.text));
    }
}

impl Talk {
    /// What is kept of these messages, those said in the project in `root`.
    /// Their secrets are not hidden yet: see [`Talk::hide`].
    pub fn of<'a>(turns: impl IntoIterator<Item = &'a Turn>, root: &Path, t: &Strings) -> Talk {
        let ours = turns
            .into_iter()
            .filter(|turn| turn.project.as_deref() == Some(root));
        Talk {
            version: VERSION,
            said: ours.filter_map(|turn| Said::of(turn, t)).collect(),
            beside: Vec::new(),
        }
    }

    /// Whether there is nothing to keep.
    pub fn is_empty(&self) -> bool {
        self.said.is_empty() && self.beside.is_empty()
    }

    /// Hides the secrets of all it says, those `known` and those that look
    /// like one, and lets the oldest messages go when there are too many.
    pub fn hide(&mut self, known: &mut Known) {
        let old = self.beside.len().saturating_sub(MOST_BESIDE);
        self.beside.drain(..old);
        for said in [&mut self.said].into_iter().chain(&mut self.beside) {
            hide(said, known);
        }
    }

    /// Reads the bytes of the file.
    pub fn read(bytes: &[u8]) -> Parsed<Talk> {
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
            return Parsed::Bad;
        };
        if safe_file::is_newer(&value, VERSION) {
            return Parsed::Newer;
        }
        match serde_json::from_value(value) {
            Ok(talk) => Parsed::Good(talk),
            Err(_) => Parsed::Bad,
        }
    }

    /// The messages again, in the conversation of the project in `root`.
    pub fn turns(self, root: &Path) -> Vec<Turn> {
        self.said.into_iter().map(|said| said.turn(root)).collect()
    }
}

/// Whether the tests of a mission done prove its work, in a few words.
pub fn proof(proved: bool, t: &Strings) -> &'static str {
    if proved {
        t.aj_ended_proved
    } else {
        t.aj_ended_unproved
    }
}

/// A message of another launch: what the agent did, and an interrupted
/// mission, to resume or give up.
pub fn past(ui: &mut Ui, past: &mut Past, t: &Strings, colors: &Palette) -> Option<Asked> {
    let small = |text: String| RichText::new(text).size(12.0).color(colors.text_muted);
    if past.withheld {
        ui.add(Label::new(small(t.talk_withheld.to_owned())).wrap());
    }
    let mission = past.mission.as_ref()?;
    if !mission.did.is_empty() {
        let title = fill(t.talk_did, &[&mission.did.len()]);
        fold(ui, &mut past.open, &title, colors.text_muted, false);
        for did in mission.did.iter().filter(|_| past.open) {
            let mark = if did.well { icons::CHECK } else { icons::CLOSE };
            ui.add(Label::new(small(format!("{mark}  {}", did.text))).wrap());
        }
    }
    if !mission.files.is_empty() {
        let files = fill(t.talk_files, &[&mission.files.join(", ")]);
        ui.add(Label::new(small(files)).wrap());
    }
    match mission.end {
        End::Done => {
            if let Some(proved) = mission.proved {
                ui.add(Label::new(small(proof(proved, t).to_owned())).wrap());
            }
            return None;
        }
        End::Stopped => {
            ui.label(small(t.agent_stopped.to_owned()));
            return None;
        }
        End::Interrupted => {}
    }
    let mut asked = None;
    Frame::new()
        .fill(mix(colors.surface, colors.warning, 0.12))
        .corner_radius(8.0)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let text = match mission.in_copy {
                true => t.talk_interrupted_copy,
                false => t.talk_interrupted,
            };
            let text = RichText::new(text).color(colors.text);
            ui.add(Label::new(text).wrap());
            if !past.last {
                return;
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(RichText::new(t.talk_resume).strong()).clicked() {
                    asked = Some(Asked::Resume);
                }
                if ui.button(t.talk_give_up).clicked() {
                    asked = Some(Asked::GiveUp);
                }
            });
        });
    asked
}

#[cfg(test)]
mod tests {
    use super::past as past_of;
    use super::*;
    use crate::stage::Stage;
    use std::path::PathBuf;
    use vyron_panel::fake::Fake;

    fn root() -> PathBuf {
        std::env::temp_dir().join("shop")
    }

    fn turn(role: Role, text: &str) -> Turn {
        let mut turn = Turn::new(role, text.to_owned(), None);
        turn.project = Some(root());
        turn
    }

    fn mission(end: End) -> Mission {
        Mission {
            did: vec![
                Did {
                    text: "Reads shop.py".into(),
                    well: true,
                },
                Did {
                    text: "Runs pytest".into(),
                    well: false,
                },
            ],
            files: vec!["shop.py".into()],
            end,
            spent: Kept {
                steps: 2,
                seconds: 65,
                ..Kept::default()
            },
            in_copy: false,
            proved: Some(false),
            specialty: String::new(),
            then: Vec::new(),
        }
    }

    /// Written then read again, a conversation says the same, but for the
    /// text of what went with it.
    #[test]
    fn a_conversation_comes_back_as_it_was_said() {
        let t = vyron_core::Locale::En.strings();
        let mut asked = turn(Role::User, "Why?");
        asked.context = Some(Context {
            label: "shop.py".into(),
            language: "python".into(),
            text: "the text of the file".into(),
            caret: None,
            file: None,
        });
        let mut elsewhere = turn(Role::User, "In another project");
        elsewhere.project = None;
        let mut done = turn(Role::Assistant, "Because.");
        done.past = Some(Past {
            mission: Some(mission(End::Done)),
            ..Past::default()
        });
        let turns = [asked, elsewhere, done, turn(Role::Assistant, "")];
        let mut talk = Talk::of(&turns, &root(), t);
        talk.hide(&mut Known::default());
        let bytes = serde_json::to_vec(&talk).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("the text of the file"));
        let Parsed::Good(read) = Talk::read(&bytes) else {
            panic!("not read");
        };
        assert_eq!(read, talk);
        let back = read.clone().turns(&root());
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].mentions[0].label, "shop.py");
        // Kept again, nothing is lost.
        assert_eq!(Talk::of(&back, &root(), t), read);
        assert_eq!(Spent::from(mission(End::Done).spent).time.as_secs(), 65);
    }

    /// A mission of another launch says whether its tests proved it; one kept
    /// by a VYRON that did not know it says nothing of it.
    #[test]
    fn a_mission_done_keeps_its_proof() {
        let kept = serde_json::to_string(&mission(End::Done)).unwrap();
        let old = kept.replace(",\"proved\":false", "");
        assert_ne!(old, kept);
        let old: Mission = serde_json::from_str(&old).unwrap();
        assert_eq!(old.proved, None);
        assert!(!kept.contains("specialty"), "as an older VYRON writes it");
        assert!(!kept.contains("then"));
        let shown = |mission: Mission| {
            let past = Past {
                mission: Some(mission),
                ..Past::default()
            };
            Stage::with(Fake::default(), past, |ui, view, _, t, colors| {
                past_of(ui, view, t, colors).is_some()
            })
        };
        let told = "not proved by the tests";
        shown(mission(End::Done)).assert_shows(&[told]);
        shown(old).assert_hides(&["proved"]);
        shown(mission(End::Stopped)).assert_hides(&["proved"]);
    }

    #[test]
    fn neither_a_secret_nor_what_a_private_file_gave_is_kept() {
        let t = vyron_core::Locale::En.strings();
        let key = format!("ghp_{}", "aB3dE6gH9jK2mN5pQ8rS1tU4vW7xY0zA1bC2");
        let mut private = turn(Role::Assistant, "The password is tulipe.");
        private.private = vec![root().join(".env")];
        let turns = [turn(Role::User, &format!("My key is {key}")), private];
        let mut talk = Talk::of(&turns, &root(), t);
        talk.hide(&mut Known::default());
        let text = serde_json::to_string(&talk).unwrap();
        assert!(!text.contains(&key) && !text.contains("tulipe"), "{text}");
        assert!(talk.said[1].withheld);
    }

    #[test]
    fn the_oldest_messages_go_first() {
        let t = vyron_core::Locale::En.strings();
        let many: Vec<Turn> = (0..MOST_SAID + 5)
            .map(|i| turn(Role::User, &format!("question {i}")))
            .collect();
        let mut talk = Talk::of(&many, &root(), t);
        talk.hide(&mut Known::default());
        assert_eq!(talk.said.len(), MOST_SAID);
        assert_eq!(talk.said[0].text, "question 5");
        let long = "word ".repeat(MOST_TEXT / 5 + 1);
        let mut talk = Talk::of(
            &[turn(Role::User, "before"), turn(Role::User, &long)],
            &root(),
            t,
        );
        talk.hide(&mut Known::default());
        assert_eq!(talk.said.len(), 1);
    }

    #[test]
    fn what_a_newer_vyron_wrote_or_a_cut_left_is_not_read() {
        assert_eq!(Talk::read(br#"{"version":3,"said":[]}"#), Parsed::Newer);
        assert_eq!(Talk::read(br#"{"version":2,"said":[{"te"#), Parsed::Bad);
        // The first format did not know the missions in a copy.
        let first = br#"{"version":1,"said":[{"mission":{"end":"done"}}]}"#;
        let Parsed::Good(talk) = Talk::read(first) else {
            panic!("not read");
        };
        let mission = talk.said[0].mission.as_ref().unwrap();
        assert!(mission.end == End::Done && !mission.in_copy);
    }

    #[test]
    fn an_interrupted_mission_is_offered_again() {
        let view = (
            Past {
                mission: Some(mission(End::Interrupted)),
                last: true,
                ..Past::default()
            },
            Vec::new(),
        );
        let mut stage = Stage::with(Fake::default(), view, |ui, (shown, asked), _, t, colors| {
            asked.extend(past(ui, shown, t, colors));
            false
        });
        stage.assert_shows(&["interrupted", "Files changed: shop.py"]);
        stage.assert_hides(&["Runs pytest"]);
        stage.click("What it did: 2");
        stage.assert_shows(&["Reads shop.py", "Runs pytest"]);
        stage.click("Resume");
        stage.click("Give up");
        let asked = &stage.view().1;
        assert!(matches!(asked[..], [Asked::Resume, Asked::GiveUp]));
        // Something else was said since: it is only told.
        stage.view().0.last = false;
        stage.draw();
        stage.assert_hides(&["Give up"]);
        let brief = mission(End::Interrupted).brief();
        for part in ["Reads shop.py (done)", "Runs pytest (not done)", "shop.py."] {
            assert!(brief.contains(part), "{brief}");
        }
        // In a copy, nothing of it is left: neither the person nor the model
        // is told that something is done.
        let mission = Mission {
            in_copy: true,
            ..mission(End::Interrupted)
        };
        let brief = mission.brief();
        assert!(brief.contains("the copy is gone") && !brief.contains("shop.py"));
        stage.view().0.mission = Some(mission);
        stage.draw();
        stage.assert_shows(&["your project did not change"]);
    }
}
