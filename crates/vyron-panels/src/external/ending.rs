//! The end of a turn of an external agent: how it ended, what the person can
//! do about it, and what the review of its changes does not show.

use super::{Asked, Ending, Finished, small, whole};
use crate::agent::fold;
use crate::brought;
use crate::changes::{How, May, Want};
use egui::{Label, RichText, Ui};
use vyron_agent::aside::Problem;
use vyron_agent::external::{Broken, Outcome, Stop};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::icons;
use vyron_panel::look::Palette;

/// What the person can do about an end.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Ask the same again.
    Again,
    /// Change how the agent is started.
    Fix,
    /// Open the agent in a terminal, to sign in.
    Terminal,
}

/// An end, as it is told.
#[derive(Default)]
struct Told<'a> {
    /// What happened, and what to do about it.
    texts: Vec<String>,
    /// It is what the person asked for, and no trouble.
    calm: bool,
    ways: &'static [Way],
    /// The last lines of the program.
    last: Option<&'a str>,
}

impl Told<'_> {
    fn trouble(text: String, ways: &'static [Way]) -> Told<'static> {
        Told {
            texts: vec![text],
            ways,
            ..Told::default()
        }
    }

    fn calm(text: &str) -> Told<'static> {
        Told {
            texts: vec![text.to_owned()],
            calm: true,
            ..Told::default()
        }
    }
}

/// What the end of a turn needs to be drawn.
pub(super) struct End<'a> {
    pub name: &'a str,
    /// The time the person had to answer.
    pub minutes: u64,
    /// Nobody answered before the request was sent.
    pub late: bool,
    pub index: usize,
    pub how: &'a How,
    /// It can be asked again now.
    pub again: bool,
    /// A terminal can be opened out of the project.
    pub terminal: bool,
    pub t: &'a Strings,
    pub colors: &'a Palette,
}

impl End<'_> {
    /// What comes before the changes.
    pub fn top(&self, ui: &mut Ui, end: &mut Finished) -> Option<Asked> {
        let (t, colors) = (self.t, self.colors);
        brought::lost(ui, &end.back, t, colors);
        if end.more_tools > 0 {
            let text = fill(t.xa_more_steps, &[&end.more_tools]);
            small(ui, text, colors.text_muted);
        }
        let asked = self.outcome(ui, end);
        let answered = matches!(end.outcome, Ending::Told(Outcome::Answered(_)));
        let done = matches!(end.outcome, Ending::Told(Outcome::Answered(Stop::Done)));
        if !done && !end.files.is_empty() {
            self.warn(ui, t.xa_unfinished.to_owned());
        }
        if let Some(verdict) = &end.verdict {
            crate::verdict::show(ui, verdict, done, &end.files, t, colors);
        }
        if answered && end.is_empty() {
            small(ui, t.xa_no_change, colors.text_muted);
        }
        brought::told(ui, &end.back, self.index, t, colors);
        asked
    }

    /// What comes after the changes: the files that stayed in the copy.
    pub fn bottom(&self, ui: &mut Ui, end: &mut Finished) {
        let (open, muted) = (&mut end.stayed_open, self.colors.text_muted);
        brought::stayed(ui, &end.back.left, open, self.index, self.t, muted);
    }

    fn warn(&self, ui: &mut Ui, text: String) {
        small(
            ui,
            format!("{}  {text}", icons::WARNING),
            self.colors.warning,
        );
    }

    /// How it ended, and the buttons for it.
    fn outcome(&self, ui: &mut Ui, end: &mut Finished) -> Option<Asked> {
        let (t, colors) = (self.t, self.colors);
        let told = self.told(&end.outcome);
        for (i, text) in told.texts.iter().enumerate() {
            if told.calm {
                small(ui, text.as_str(), colors.text_muted);
            } else if i == 0 {
                let text = format!("{}  {text}", icons::ERROR);
                let text = RichText::new(text).size(13.0).color(colors.text);
                ui.add(Label::new(text).wrap());
            } else {
                small(ui, text.as_str(), colors.text);
            }
        }
        if let Some(last) = told.last.filter(|last| !last.trim().is_empty()) {
            fold(ui, &mut end.last_open, t.xa_last, colors.text_muted, false);
            if end.last_open {
                whole(ui, ("vyron-xa-last", self.index), last, colors);
            }
        }
        let elsewhere = self.how.may == May::Elsewhere;
        // The review has the same button when there is something to write.
        let offered = (end.files.iter()).any(|f| f.undecided() || f.is_open());
        let open = elsewhere && !offered && told.ways.contains(&Way::Again);
        let shown = |way: &&Way| match way {
            Way::Again => self.again && !elsewhere,
            Way::Fix => true,
            Way::Terminal => self.terminal,
        };
        let ways: Vec<&Way> = told.ways.iter().filter(shown).collect();
        let mut asked = None;
        if open || !ways.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if open && ui.button(t.xa_open_project).clicked() {
                    asked = Some(Asked::Files(Want::OpenProject));
                }
                for way in ways {
                    let (label, wants) = match way {
                        Way::Again => (format!("{}  {}", icons::REFRESH, t.ai_retry), Asked::Retry),
                        Way::Fix => (t.xa_fix.to_owned(), Asked::Settings),
                        Way::Terminal => (
                            format!("{}  {}", icons::TERMINAL, t.xa_terminal),
                            Asked::Terminal,
                        ),
                    };
                    if ui.button(label).clicked() {
                        asked = Some(wants);
                    }
                }
            });
        }
        asked
    }

    fn told<'e>(&self, ending: &'e Ending) -> Told<'e> {
        const AGAIN: &[Way] = &[Way::Again];
        const FIX: &[Way] = &[Way::Fix];
        const BOTH: &[Way] = &[Way::Again, Way::Fix];
        let (t, name) = (self.t, self.name);
        let outcome = match ending {
            Ending::Told(outcome) => outcome,
            Ending::Lost => return Told::trouble(fill(t.task_lost, &[&name]), AGAIN),
        };
        match outcome {
            Outcome::Answered(Stop::Done) => Told::default(),
            Outcome::Answered(Stop::TooLong) => Told::trouble(t.xa_stop[0].to_owned(), &[]),
            Outcome::Answered(Stop::TooManySteps) => Told::trouble(t.xa_stop[1].to_owned(), &[]),
            Outcome::Answered(Stop::Refused) => Told::trouble(t.xa_stop[2].to_owned(), &[]),
            Outcome::Answered(Stop::Other(why)) => Told::trouble(fill(t.xa_stop[3], &[why]), &[]),
            Outcome::Answered(Stop::Cancelled)
            | Outcome::Stopped
            | Outcome::NoCopy(Problem::Cancelled) => Told::calm(t.agent_stopped),
            Outcome::NotTrusted => Told {
                ways: AGAIN,
                ..Told::calm(t.xa_not_here)
            },
            Outcome::NoCopy(problem) => Told::trouble(brought::no_copy(problem, t), AGAIN),
            Outcome::NotStarted(why) => {
                Told::trouble(fill(t.xa_not_started, &[&name, &t.plain(why)]), BOTH)
            }
            Outcome::SignInNeeded(offers) => {
                let mut texts = if offers.is_empty() {
                    // Nothing could be clicked in its settings.
                    vec![fill(t.xa_sign_in_none, &[&name])]
                } else {
                    let ways = fill(t.xa_sign_in_ways, &[&offers.join(", ")]);
                    vec![fill(t.xa_sign_in, &[&name]), ways]
                };
                texts.push(t.xa_sign_in_key.to_owned());
                Told {
                    texts,
                    ways: &[Way::Fix, Way::Terminal, Way::Again],
                    ..Told::default()
                }
            }
            Outcome::WrongVersion(version) => {
                Told::trouble(fill(t.xa_version, &[&name, version]), FIX)
            }
            Outcome::ModeNotSet(mode) => {
                Told::trouble(fill(t.xa_mode_not_set, &[&name, mode]), BOTH)
            }
            Outcome::ModeLeft(mode) => Told::trouble(fill(t.xa_mode_left, &[&name, mode]), FIX),
            Outcome::NotWanted if self.late => {
                Told::trouble(fill(t.xa_never_late, &[&name, &self.minutes]), AGAIN)
            }
            Outcome::NotWanted => Told::calm(&fill(t.xa_not_sent, &[&name])),
            Outcome::Silent(within) => {
                let seconds = within.as_secs().max(1);
                Told::trouble(fill(t.xa_silent, &[&name, &seconds]), BOTH)
            }
            Outcome::Failed(why) => {
                Told::trouble(fill(t.xa_failed, &[&name, &t.plain(why)]), AGAIN)
            }
            Outcome::Crashed { why, last } => {
                let (text, ways) = match why {
                    Broken::Stopped => (fill(t.xa_crashed, &[&name]), AGAIN),
                    Broken::TooLarge => (fill(t.xa_too_large, &[&name]), AGAIN),
                    Broken::NotTheProtocol => (t.xa_not_agent.to_owned(), FIX),
                };
                Told {
                    last: Some(last.as_str()),
                    ..Told::trouble(text, ways)
                }
            }
        }
    }
}
