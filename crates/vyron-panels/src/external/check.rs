//! The agent typed in the form, tried on a click: the check at work, what
//! came of it, how to sign in, and the mode in which the agent asks. The
//! window starts it; [`vyron_agent::external::check`] says what it does.

use super::{Wants, mode_rows, outcome_name, radio, small, whole, words};
use crate::agent::fold;
use egui::{Frame, Label, Margin, RichText, Ui};
use std::time::{Duration, Instant};
use vyron_agent::external::{self as engine, Broken, Checked, Found, Leash, Outcome};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::icons;
use vyron_panel::look::{Palette, mix};
use vyron_panel::task::{Ended, Task};

/// What of the form a check depends on: once it changes, what came of the
/// check is of something else. Not the name nor the modes, which are chosen
/// after it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Given {
    pub program: String,
    pub args: Vec<String>,
    pub keep: Vec<String>,
}

/// A check at work. Dropped, it leaves nothing running.
pub struct Checking {
    of: Given,
    agent: engine::External,
    /// It sends the last lines of the agent while the person signs in.
    work: Task<Checked, String>,
    /// Those lines.
    said: String,
    leash: Leash,
    since: Instant,
    signing: bool,
    confirming: bool,
}

impl Drop for Checking {
    /// Its form is closed, or another check takes its place.
    fn drop(&mut self) {
        self.leash.kill();
    }
}

/// What a check is started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToCheck {
    /// The agent as typed, its program by its full path.
    pub agent: engine::External,
    /// The way to sign in that was clicked, if one was.
    pub sign_in: Option<String>,
    /// The person has just signed in: an agent may forget it once it stops,
    /// and a task always starts it anew. Only another start tells.
    pub confirming: bool,
    of: Given,
}

impl ToCheck {
    pub(super) fn new(agent: engine::External, of: Given, sign_in: Option<String>) -> ToCheck {
        ToCheck {
            agent,
            sign_in,
            confirming: false,
            of,
        }
    }

    /// The check, now at work.
    pub fn started(self, work: Task<Checked, String>, leash: Leash) -> Checking {
        Checking {
            of: self.of,
            agent: self.agent,
            work,
            said: String::new(),
            leash,
            since: Instant::now(),
            signing: self.sign_in.is_some(),
            confirming: self.confirming,
        }
    }
}

/// A check that has just ended.
pub struct Over {
    /// How, for the log: never what the agent said.
    pub how: &'static str,
    /// How long it took.
    pub seconds: u64,
    /// What to check at once, before anything is said to the person.
    pub again: Option<ToCheck>,
}

/// What came of a check.
struct Verdict {
    of: Given,
    /// The modes in which the agent was said to ask, when it was tried.
    asks: Vec<String>,
    /// None when its thread was lost.
    checked: Option<Checked>,
    confirming: bool,
}

/// What a click unfolds under a result.
#[derive(Default)]
struct Unfolded {
    /// The last lines of the program.
    last: bool,
    /// The ways to sign in again.
    ways: bool,
}

/// The checks of a form.
#[derive(Default)]
pub(super) struct Checks {
    at_work: Option<Checking>,
    verdict: Option<Verdict>,
    open: Unfolded,
    /// Something new is there: it is brought into view.
    new: bool,
}

/// How a check ended, for the log.
fn found_name(found: &Found) -> &'static str {
    match found {
        Found::Ready => "ready",
        Found::ModesGone => "modes gone",
        Found::Inside(_) => "inside",
        Found::NotRunnable => "not runnable",
        Found::Needs(_) => "needs another program",
        Found::TooWide => "too wide",
        Found::NoFolder(_) => "no folder",
        Found::SignInFailed(_) => "sign in failed",
        Found::SignInLate => "sign in late",
        Found::Trouble(outcome) => outcome_name(outcome),
    }
}

impl Checks {
    pub fn start(&mut self, check: Checking) {
        self.at_work = Some(check);
        self.verdict = None;
        self.open.last = false;
        self.new = true;
    }

    /// A task was refused because nobody signed in. The agent may open a
    /// session all the same: how to sign in is then shown with it.
    pub fn show_ways(&mut self) {
        self.open.ways = true;
    }

    /// Nobody sees it any more: what is at work is stopped at once.
    pub fn leave(&mut self) {
        self.at_work = None;
    }

    /// Takes what came of the check at work.
    pub fn poll(&mut self) -> Option<Over> {
        let ended = self.at_work.as_mut()?.work.poll()?;
        let check = self.at_work.take()?;
        let mut checked = match ended {
            Ended::Done(checked) => Some(checked),
            Ended::Lost => None,
        };
        if let Some(checked) = checked.as_mut().filter(|_| check.work.stopping()) {
            // The click came as it ended: nothing starts again after it.
            checked.found = Found::Trouble(Outcome::Stopped);
        }
        let found = checked.as_ref().map(|checked| &checked.found);
        let how = found.map_or("lost", found_name);
        let seconds = check.since.elapsed().as_secs();
        let went_well = matches!(found, Some(Found::Ready | Found::ModesGone));
        let again = (check.signing && went_well).then(|| ToCheck {
            agent: check.agent.clone(),
            sign_in: None,
            confirming: true,
            of: check.of.clone(),
        });
        if again.is_none() {
            self.new = true;
            if check.confirming && went_well {
                // Signed in just now.
                self.open.ways = false;
            }
            self.verdict = Some(Verdict {
                of: check.of.clone(),
                asks: check.agent.asks.clone(),
                checked,
                confirming: check.confirming,
            });
        }
        Some(Over {
            how,
            seconds,
            again,
        })
    }
}

/// How a result looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Good,
    Wrong,
    /// It is what the person asked for.
    Calm,
}

/// A result, as it is told.
struct Told<'a> {
    tone: Tone,
    /// What happened, and what to do about it.
    texts: Vec<String>,
    /// The words of the agent, after the first text: in a place of their
    /// own, for nobody to take them for those of VYRON.
    said: Option<String>,
    /// The last lines of the program.
    last: Option<&'a str>,
    /// The ways to sign in can be clicked.
    ways: bool,
    /// They can once unfolded: the agent opens a session, or fails, and may
    /// still refuse the account or the key it kept.
    again: bool,
    /// Another file can be chosen.
    choose: bool,
    /// A terminal can help: the agent may have a screen of its own.
    terminal: bool,
    /// The modes, or that there are none.
    modes: bool,
}

impl Told<'_> {
    fn new(tone: Tone, text: impl Into<String>) -> Told<'static> {
        Told {
            tone,
            texts: vec![text.into()],
            said: None,
            last: None,
            ways: false,
            again: false,
            choose: false,
            terminal: false,
            modes: false,
        }
    }

    fn wrong(text: impl Into<String>) -> Told<'static> {
        Told::new(Tone::Wrong, text)
    }
}

/// What the form gives to draw its checks.
pub(super) struct Shown<'a> {
    /// The name typed, else that of the program.
    pub name: String,
    /// What is typed now.
    pub given: Given,
    /// A terminal can be opened.
    pub terminal: bool,
    pub t: &'a Strings,
    pub colors: &'a Palette,
}

impl Shown<'_> {
    /// Draws the button, what it does, and what came of it. `asks` are the
    /// modes of the form, one per line. Gives what a click asks of the
    /// window, and the text of the modes once the person chose one.
    pub fn show(
        &self,
        ui: &mut Ui,
        checks: &mut Checks,
        asks: &str,
    ) -> (Option<Wants>, Option<String>) {
        let (t, colors) = (self.t, self.colors);
        let mut wants = None;
        let mut chosen = None;
        let top = ui.cursor().min;
        if let Some(check) = &mut checks.at_work {
            if let Some(said) = check.work.items().pop() {
                // What to do comes into view, once.
                checks.new |= check.said.is_empty();
                check.said = said;
            }
            self.at_work(ui, check);
        } else if ui
            .button(format!("{}  {}", icons::CHECK, t.xc_check))
            .clicked()
        {
            wants = Some(Wants::Check(None));
        }
        // Always there: the click on the button is a yes to this.
        small(ui, t.xc_about, colors.text_muted);
        let said = ui.cursor().top();
        if checks.at_work.is_none()
            && let Some(verdict) = &checks.verdict
        {
            if verdict.of == self.given {
                let (more, mode) = self.verdict(ui, verdict, &mut checks.open, asks);
                wants = wants.or(more);
                chosen = mode;
            } else {
                small(ui, t.xc_changed, colors.text);
            }
        }
        if std::mem::take(&mut checks.new) {
            let mut all = egui::Rect::from_min_max(top, ui.min_rect().max);
            let mut align = None;
            if all.height() + 16.0 > ui.clip_rect().height() {
                // Not all of it fits: from its first words.
                all.min.y = said;
                align = Some(egui::Align::TOP);
            }
            ui.scroll_to_rect(all.expand(8.0), align);
        }
        (wants, chosen)
    }

    fn at_work(&self, ui: &mut Ui, check: &mut Checking) {
        let t = self.t;
        let seconds = check.since.elapsed().as_secs();
        ui.horizontal(|ui| {
            vyron_panel::spinner::spinner(ui);
            let text = if check.signing {
                t.xc_signing
            } else {
                t.xc_running
            };
            small(ui, fill(text, &[&seconds]), self.colors.text);
        });
        if !check.said.trim().is_empty() {
            small(ui, t.xa_last, self.colors.text_muted);
            words(ui, "vyron-xc-said", &check.said, true, self.colors);
        }
        let stop = ui.button(format!("{}  {}", icons::STOP, t.xc_stop));
        if stop.clicked() {
            // It says itself that it was stopped.
            check.work.stop();
        }
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }

    fn verdict(
        &self,
        ui: &mut Ui,
        verdict: &Verdict,
        open: &mut Unfolded,
        asks: &str,
    ) -> (Option<Wants>, Option<String>) {
        let (t, colors) = (self.t, self.colors);
        let asks: Vec<&str> = asks.lines().map(str::trim).collect();
        let checked = verdict.checked.as_ref();
        let told = self.told(verdict, &asks);
        let (icon, color) = match told.tone {
            Tone::Good => (icons::CHECK, colors.success),
            Tone::Wrong => (icons::ERROR, colors.error),
            Tone::Calm => (icons::INFO, colors.text_muted),
        };
        let (mut wants, mut chosen) = (None, None);
        Frame::new()
            .fill(mix(colors.surface, color, 0.1))
            .corner_radius(8.0)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                for (i, text) in told.texts.iter().enumerate() {
                    if i > 0 {
                        small(ui, text.as_str(), colors.text);
                        continue;
                    }
                    let text = RichText::new(format!("{icon}  {text}")).size(13.0);
                    ui.add(Label::new(text.color(colors.text)).wrap());
                    let name = checked.and_then(|checked| checked.name.as_ref());
                    if let Some(name) = name {
                        small(ui, fill(t.xc_presents, &[name]), colors.text_muted);
                    }
                    if let Some(said) = &told.said {
                        whole(ui, "vyron-xc-words", said, colors);
                    }
                }
                if let Some(last) = told.last.filter(|last| !last.trim().is_empty()) {
                    fold(ui, &mut open.last, t.xa_last, colors.text_muted, false);
                    if open.last {
                        whole(ui, "vyron-xc-last", last, colors);
                    }
                }
                if let Some(checked) = checked.filter(|checked| !checked.missing.is_empty()) {
                    let text = fill(t.xc_missing, &[&checked.missing.join(", ")]);
                    let text = format!("{}  {text}", icons::WARNING);
                    small(ui, text, colors.text);
                }
                let again = told.again && checked.is_some_and(|c| !c.ways.is_empty());
                if again {
                    let title = t.xc_sign_in_again;
                    fold(ui, &mut open.ways, title, colors.text_muted, false);
                    if open.ways {
                        small(ui, t.xc_sign_in_note, colors.text);
                    }
                }
                let ways = told.ways || again && open.ways;
                if let Some(checked) = checked.filter(|_| ways) {
                    for way in &checked.ways {
                        ui.add_space(2.0);
                        let label = fill(t.xc_sign_in_with, &[&way.name]);
                        let button = egui::Button::new(label).wrap();
                        if ui.add(button).clicked() {
                            wants = Some(Wants::Check(Some(way.id.clone())));
                        }
                        if let Some(about) = &way.about {
                            small(ui, about.as_str(), colors.text_muted);
                        }
                    }
                }
                // An empty row would leave a hole at the bottom of the card.
                let to_terminal = told.terminal && self.terminal;
                if told.choose || to_terminal {
                    ui.horizontal_wrapped(|ui| {
                        if told.choose && ui.button(t.ms_choose).clicked() {
                            wants = Some(Wants::Choose);
                        }
                        let terminal = format!("{}  {}", icons::TERMINAL, t.xa_terminal);
                        if to_terminal && ui.button(terminal).clicked() {
                            wants = Some(Wants::Terminal);
                        }
                    });
                }
                if let Some(checked) = checked.filter(|_| told.modes) {
                    chosen = self.modes(ui, checked, &asks);
                }
            });
        (wants, chosen)
    }

    /// The modes the agent offers: the person says which one asks, VYRON
    /// chooses and recommends none.
    fn modes(&self, ui: &mut Ui, checked: &Checked, asks: &[&str]) -> Option<String> {
        let (t, colors) = (self.t, self.colors);
        ui.add_space(4.0);
        if checked.modes.is_empty() {
            small(ui, t.xc_modes_none, colors.text);
            return None;
        }
        let title = RichText::new(t.xc_modes).size(13.0).color(colors.text);
        ui.add(Label::new(title).wrap());
        small(ui, t.xc_modes_about, colors.text_muted);
        ui.add_space(2.0);
        let current = checked.current.as_deref();
        // The first of the field that is offered: what a turn takes.
        let on = offered(checked, asks);
        let picked = mode_rows(ui, &checked.modes, current, on, t, colors);
        // A click on the one that is on changes nothing.
        if let Some(i) = picked.filter(|i| Some(*i) != on) {
            let id = |i: usize| checked.modes.get(i).map(|mode| mode.id.as_str());
            return Some(put_first(id(i)?, on.and_then(id), asks));
        }
        let empty = asks.iter().all(|id| id.is_empty());
        let later = radio(ui, empty, t.xc_modes_later, colors);
        (later && !empty).then(String::new)
    }

    /// What a result says. Each one has its words, and none speaks of a
    /// request: there was none.
    fn told<'c>(&self, verdict: &'c Verdict, asks: &[&str]) -> Told<'c> {
        let (t, name) = (self.t, &self.name);
        let lost = || Told::wrong(fill(t.task_lost, &[&t.xc_check]));
        let Some(checked) = &verdict.checked else {
            return lost();
        };
        let to_sign_in = |text: String| Told {
            texts: vec![text, t.xc_sign_in_note.to_owned()],
            ways: true,
            terminal: true,
            last: Some(checked.last.as_str()),
            ..Told::wrong("")
        };
        let ok = || Told {
            texts: vec![t.xc_ok.to_owned(), t.xc_ok_limit.to_owned()],
            again: true,
            modes: true,
            ..Told::new(Tone::Good, "")
        };
        let outcome = match &checked.found {
            Found::Ready => return ok(),
            Found::ModesGone => {
                let mut told = ok();
                // Until another one is chosen, just below.
                let typed = asks.iter().any(|id| !id.is_empty());
                if !checked.modes.is_empty() && typed && offered(checked, asks).is_none() {
                    told.texts.push(t.xc_mode_gone.to_owned());
                }
                return told;
            }
            Found::Inside(file) => return Told::wrong(fill(t.xc_inside, &[file])),
            Found::NotRunnable => {
                return Told {
                    choose: true,
                    ..Told::wrong(t.xc_not_runnable)
                };
            }
            Found::Needs(program) => return Told::wrong(fill(t.xc_needs, &[program])),
            Found::TooWide => return Told::wrong(t.xc_too_wide),
            Found::NoFolder(why) => {
                return Told::wrong(fill(t.xc_no_folder, &[&t.plain(why)]));
            }
            Found::SignInFailed(why) if why.trim().is_empty() => {
                return to_sign_in(t.xc_sign_in_refused.to_owned());
            }
            Found::SignInFailed(why) => {
                return Told {
                    said: Some(t.plain(why)),
                    ..to_sign_in(t.xc_sign_in_failed.to_owned())
                };
            }
            Found::SignInLate => {
                let minutes = engine::TO_SIGN_IN.as_secs() / 60;
                return to_sign_in(fill(t.xc_sign_in_late, &[&minutes]));
            }
            Found::Trouble(outcome) => outcome,
        };
        match outcome {
            Outcome::SignInNeeded(_) if verdict.confirming => Told {
                terminal: true,
                ..Told::wrong(t.xc_sign_in_forgotten)
            },
            Outcome::SignInNeeded(_) if checked.ways.is_empty() => Told {
                terminal: true,
                ..Told::wrong(t.xc_sign_in_none)
            },
            Outcome::SignInNeeded(_) => Told {
                tone: Tone::Calm,
                ..to_sign_in(t.xc_sign_in.to_owned())
            },
            Outcome::NotStarted(why) => Told::wrong(fill(t.xa_not_started, &[name, &t.plain(why)])),
            Outcome::WrongVersion(version) => Told::wrong(fill(t.xa_version, &[name, version])),
            Outcome::ModeNotSet(mode) => {
                let tried: Vec<&str> = verdict.asks.iter().map(String::as_str).collect();
                let told = if offered(checked, asks) == offered(checked, &tried) {
                    Told::wrong(fill(t.xc_mode_not_set, &[mode]))
                } else {
                    // Another one was chosen, just below: only a check tells
                    // of it.
                    Told::new(Tone::Calm, t.xc_changed)
                };
                Told {
                    again: true,
                    modes: true,
                    ..told
                }
            }
            Outcome::Silent(within) => Told::wrong(fill(t.xc_silent, &[&within.as_secs().max(1)])),
            Outcome::Failed(why) => Told {
                said: Some(t.plain(why)),
                again: true,
                ..Told::wrong(fill(t.xc_failed, &[name]))
            },
            Outcome::Crashed { why, last } => {
                let text = match why {
                    Broken::Stopped => t.xc_crashed.to_owned(),
                    Broken::NotTheProtocol => t.xa_not_agent.to_owned(),
                    Broken::TooLarge => fill(t.xa_too_large, &[name]),
                };
                Told {
                    last: Some(last.as_str()),
                    ..Told::wrong(text)
                }
            }
            Outcome::Stopped => Told::new(Tone::Calm, t.xc_stopped),
            // Only a turn ends so: it has a project, a request, or a mode to
            // leave.
            Outcome::Answered(_)
            | Outcome::NoCopy(_)
            | Outcome::NotTrusted
            | Outcome::ModeLeft(_)
            | Outcome::NotWanted => lost(),
        }
    }
}

/// The first of these modes that the agent offers, by its place: the one a
/// turn takes.
fn offered(checked: &Checked, asks: &[&str]) -> Option<usize> {
    asks.iter()
        .find_map(|id| checked.modes.iter().position(|mode| mode.id == *id))
}

/// The modes of the form, one per line, once `picked` was clicked in the
/// place of `on`. The others that the person typed stay: the agent may go to
/// them. When none was on, all are old: the agent offers none of them.
fn put_first(picked: &str, on: Option<&str>, asks: &[&str]) -> String {
    let typed = asks.contains(&picked);
    let stays = |id: &&&str| {
        let replaced = !typed && Some(**id) == on;
        on.is_some() && !id.is_empty() && **id != picked && !replaced
    };
    let others = asks.iter().filter(stays).copied();
    std::iter::once(picked)
        .chain(others)
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
impl Checks {
    /// What came of a check of this, as if it had just ended.
    pub fn told_so(of: Given, checked: Option<Checked>, confirming: bool) -> Checks {
        let verdict = Verdict {
            of,
            asks: Vec::new(),
            checked,
            confirming,
        };
        Checks {
            verdict: Some(verdict),
            ..Checks::default()
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::stage::Stage;
    use std::sync::mpsc;
    use vyron_agent::aside::Problem;
    use vyron_agent::external::{Mode, SignIn, Stop};
    use vyron_core::Locale;
    use vyron_panel::fake::Fake;
    use vyron_panel::task::Repaint;

    /// The part of the form on stage, with what it asked.
    struct Part {
        checks: Checks,
        asks: String,
        wanted: Vec<Wants>,
        t: &'static Strings,
        wide: f32,
    }

    fn part(checks: Checks) -> Part {
        Part {
            checks,
            asks: String::new(),
            wanted: Vec::new(),
            t: Locale::En.strings(),
            wide: 560.0,
        }
    }

    fn drawn(part: Part) -> Stage<Part> {
        Stage::with(Fake::default(), part, |ui, part, _, _, colors| {
            ui.set_max_width(part.wide);
            let shown = Shown {
                name: "Agent of Nora".into(),
                given: Given::default(),
                terminal: true,
                t: part.t,
                colors,
            };
            let (wants, mode) = shown.show(ui, &mut part.checks, &part.asks);
            part.wanted.extend(wants);
            part.asks = mode.unwrap_or(std::mem::take(&mut part.asks));
            false
        })
    }

    fn mode(id: &str, name: &str, about: &str) -> Mode {
        Mode {
            id: id.into(),
            name: name.into(),
            about: Some(about.into()).filter(|about: &String| !about.is_empty()),
        }
    }

    /// A check that ended so: the agent offers two modes and two ways to sign
    /// in.
    pub fn checked(found: Found) -> Checked {
        let way = |id: &str, name: &str, about: Option<&str>| SignIn {
            id: id.into(),
            name: name.into(),
            about: about.map(str::to_owned),
        };
        Checked {
            found,
            name: Some("The agent of a friend".into()),
            modes: vec![
                mode("free", "Free", "Does everything by itself"),
                mode("ask", "Ask first", "Waits for a yes before each action"),
            ],
            current: Some("free".into()),
            ways: vec![
                way("web", "With a browser", None),
                way("key", "With a key", Some("Reads it from NORA_KEY")),
            ],
            missing: Vec::new(),
            last: String::new(),
        }
    }

    fn of(found: Found) -> Part {
        part(Checks::told_so(
            Given::default(),
            Some(checked(found)),
            false,
        ))
    }

    const CHOOSE: &str = "Choose…";
    const TERMINAL: &str = "Open a terminal";
    const WEB: &str = "Sign in: With a browser";
    const MODES: &str = "In which mode does it ask you before acting?";
    const ALL: [&str; 4] = [CHOOSE, TERMINAL, WEB, MODES];

    #[test]
    fn every_result_says_what_to_do() {
        let trouble = Found::Trouble;
        let s = String::from;
        let crashed = |why| {
            trouble(Outcome::Crashed {
                why,
                last: s("panic: Nora was not found"),
            })
        };
        let sign_in = &[TERMINAL, WEB][..];
        let lost = "“Check” stopped unexpectedly";
        // One of each: `told` has no other.
        let cases: Vec<(Found, &str, &[&str])> = vec![
            (Found::Ready, "VYRON can work with it.", &[MODES]),
            (Found::ModesGone, "VYRON can work with it.", &[MODES]),
            (
                Found::Inside(s("node_modules/.bin/node")),
                "a file of the open project, node_modules/.bin/node. Close this project",
                &[],
            ),
            (
                Found::NotRunnable,
                "Your computer cannot run this file.",
                &[CHOOSE],
            ),
            (
                Found::Needs(s("node")),
                "needs “node”, which VYRON does not find",
                &[],
            ),
            (Found::TooWide, "Open only the folder of your project", &[]),
            (
                Found::NoFolder(s("no room")),
                "could not prepare the empty folder: no room",
                &[],
            ),
            (
                Found::SignInFailed(s("the key is not known")),
                "The agent answers:|the key is not known",
                sign_in,
            ),
            (
                Found::SignInFailed(s("")),
                "you are still not signed in",
                sign_in,
            ),
            (Found::SignInLate, "not finished after 10 minutes", sign_in),
            (
                trouble(Outcome::SignInNeeded(Vec::new())),
                "needs you to sign in. Choose how:",
                sign_in,
            ),
            (
                trouble(Outcome::NotStarted(s("no such file"))),
                "Agent of Nora could not start: no such file",
                &[],
            ),
            (
                trouble(Outcome::WrongVersion(2)),
                "a version of the protocol that VYRON does not know (2)",
                &[],
            ),
            (
                trouble(Outcome::ModeNotSet(s("Ask first"))),
                "could not switch to the mode “Ask first”",
                &[MODES],
            ),
            (
                trouble(Outcome::Silent(Duration::from_secs(30))),
                "did not answer within 30 seconds",
                &[],
            ),
            (
                trouble(Outcome::Failed(s("no model"))),
                "Agent of Nora answered with an error:|no model",
                &[],
            ),
            (
                crashed(Broken::Stopped),
                "many agents need one to work with an editor",
                &[],
            ),
            (
                crashed(Broken::NotTheProtocol),
                "does not answer like an agent",
                &[],
            ),
            (
                crashed(Broken::TooLarge),
                "sent a message that is too large",
                &[],
            ),
            (trouble(Outcome::Stopped), "Check stopped.", &[]),
            // Never seen here, and told all the same.
            (trouble(Outcome::Answered(Stop::Done)), lost, &[]),
            (trouble(Outcome::NoCopy(Problem::Gone)), lost, &[]),
            (trouble(Outcome::NotTrusted), lost, &[]),
            (trouble(Outcome::ModeLeft(s("free"))), lost, &[]),
            (trouble(Outcome::NotWanted), lost, &[]),
        ];
        for (found, text, ways) in cases {
            let told = format!("{found:?}");
            let crashed = told.contains("Crashed");
            let mut stage = drawn(of(found));
            // The words of the agent are apart from those of VYRON.
            stage.assert_shows(&text.split('|').collect::<Vec<_>>());
            stage.assert_shows(&["Check", "The agent of a friend"]);
            for way in ALL {
                assert_eq!(stage.shows(way), ways.contains(&way), "{way}: {told}");
            }
            stage.assert_hides(&["Your request", "do not see", "are not seen"]);
            assert_eq!(stage.shows("Its last messages"), crashed, "{told}");
            if crashed {
                stage.assert_hides(&["Nora was not found"]);
                stage.click("Its last messages");
                stage.assert_shows(&["panic: Nora was not found"]);
            }
            // What VYRON does not have is told with each of them.
            let verdict = stage.view().checks.verdict.as_mut().unwrap();
            let checked = verdict.checked.as_mut().unwrap();
            checked.missing = vec!["NORA_KEY".into(), "NORA_ID".into()];
            stage.draw();
            stage.assert_shows(&["does not see these variables: NORA_KEY, NORA_ID."]);
        }
        // Its thread was lost.
        let stage = drawn(part(Checks::told_so(Given::default(), None, false)));
        stage.assert_shows(&[lost]);
    }

    #[test]
    fn the_person_signs_in_by_a_way_they_click() {
        let needed = || Found::Trouble(Outcome::SignInNeeded(Vec::new()));
        let mut stage = drawn(of(needed()));
        stage.assert_shows(&[
            "The agent signs you in, not VYRON.",
            "Reads it from NORA_KEY",
        ]);
        stage.click("Sign in: With a key");
        stage.click(TERMINAL);
        let wanted = [Wants::Check(Some("key".into())), Wants::Terminal];
        assert_eq!(stage.view().wanted, wanted);

        // No way: its own instructions are all there is.
        let mut none = of(needed());
        let verdict = none.checks.verdict.as_mut().unwrap();
        verdict.checked.as_mut().unwrap().ways.clear();
        let stage = drawn(none);
        stage.assert_shows(&["without saying how", TERMINAL]);

        // It forgot who signed in just before: nothing would work.
        let given = Given::default();
        let checks = Checks::told_so(given, Some(checked(needed())), true);
        let stage = drawn(part(checks));
        stage.assert_shows(&["but the agent forgets it when it stops", TERMINAL]);
        stage.assert_hides(&[WEB, "VYRON can work with it"]);
    }

    #[test]
    fn the_mode_is_chosen_among_those_of_the_agent() {
        let gone = "no longer offers the saved mode";
        let mut stage = drawn(of(Found::Ready));
        stage.assert_shows(&[
            "Free (current mode)",
            "Does everything by itself",
            "Waits for a yes before each action",
            "cannot check that it really asks",
            "Choose at the first start",
        ]);
        stage.assert_hides(&[gone]);
        stage.click("Ask first");
        assert_eq!(stage.view().asks, "ask");
        // The list stays: it can be changed again.
        stage.click("Free (current mode)");
        assert_eq!(stage.view().asks, "free");
        stage.click("Choose at the first start");
        assert_eq!(stage.view().asks, "");

        let mut old = of(Found::ModesGone);
        old.asks = "old\nolder".into();
        let mut stage = drawn(old);
        stage.assert_shows(&[gone]);
        stage.click("Ask first");
        assert_eq!(stage.view().asks, "ask");
        stage.assert_hides(&[gone]);

        let mut none = of(Found::ModesGone);
        none.asks = "old".into();
        let verdict = none.checks.verdict.as_mut().unwrap();
        verdict.checked.as_mut().unwrap().modes.clear();
        let stage = drawn(none);
        stage.assert_shows(&["It offers no mode."]);
        stage.assert_hides(&[gone, MODES]);
    }

    #[test]
    fn a_click_on_a_mode_keeps_those_typed() {
        let clicks = |typed: &str, clicks: &[&str]| {
            let mut some = of(Found::Ready);
            some.asks = typed.into();
            let mut stage = drawn(some);
            for text in clicks {
                stage.click(text);
            }
            stage.view().asks.clone()
        };
        const FREE: &str = "Free (current mode)";
        const ASK: &str = "Ask first";
        const LATER: &str = "Choose at the first start";
        // The one that is on: nothing changes.
        assert_eq!(clicks("ask\nplan", &[ASK]), "ask\nplan");
        // The one clicked takes its place, and the others stay.
        assert_eq!(clicks("ask\nplan", &[FREE]), "free\nplan");
        assert_eq!(clicks("ask\nplan", &[FREE, ASK]), "ask\nplan");
        assert_eq!(clicks("ask\nfree", &[FREE]), "free\nask");
        assert_eq!(clicks("ask\nplan", &[LATER]), "");
        assert_eq!(clicks("", &[LATER]), "");
    }

    #[test]
    fn another_mode_than_the_one_refused_is_to_check() {
        let mut refused = of(Found::Trouble(Outcome::ModeNotSet("Ask first".into())));
        refused.checks.verdict.as_mut().unwrap().asks = vec!["old".into(), "ask".into()];
        refused.asks = "old\nask".into();
        let mut stage = drawn(refused);
        let wrong = "could not switch to the mode “Ask first”";
        let old = "You have changed these settings since: check again.";
        stage.assert_shows(&[wrong, MODES]);
        stage.assert_hides(&[old]);
        for other in ["Free (current mode)", "Choose at the first start"] {
            stage.click(other);
            stage.assert_shows(&[old, MODES]);
            stage.assert_hides(&[wrong]);
            // The same as before: it is still refused.
            stage.click("Ask first");
            stage.assert_shows(&[wrong]);
        }
    }

    #[test]
    fn the_person_can_sign_in_again_to_an_agent_that_answers() {
        const AGAIN: &str = "Sign in again, or in another way";
        let not_set = Found::Trouble(Outcome::ModeNotSet("Ask first".into()));
        let failed = Found::Trouble(Outcome::Failed("the key is too old".into()));
        for found in [Found::Ready, Found::ModesGone, not_set, failed] {
            let mut stage = drawn(of(found.clone()));
            stage.assert_hides(&[WEB]);
            stage.click(AGAIN);
            stage.assert_shows(&["The agent signs you in, not VYRON."]);
            stage.click(WEB);
            assert_eq!(stage.view().wanted, [Wants::Check(Some("web".into()))]);
            // A task was refused for this: it is there at once.
            let mut refused = of(found.clone());
            refused.checks.show_ways();
            drawn(refused).assert_shows(&[AGAIN, WEB]);
            // Without a way, there is nothing to unfold.
            let mut none = of(found);
            let verdict = none.checks.verdict.as_mut().unwrap();
            verdict.checked.as_mut().unwrap().ways.clear();
            drawn(none).assert_hides(&[AGAIN]);
        }
    }

    #[test]
    fn what_the_agent_shows_to_sign_in_is_seen() {
        let (send, found) = mpsc::channel::<Checked>();
        let (say, said) = mpsc::channel::<String>();
        let work = Task::spawn("vyron-test-check", &Repaint::default(), move |w| {
            for text in said {
                w.send(text);
            }
            found.recv().unwrap()
        });
        let agent = engine::External::default();
        let to_check = ToCheck::new(agent, Given::default(), Some("web".into()));
        let mut some = part(Checks::default());
        some.checks.start(to_check.started(work, Leash::default()));
        let mut stage = drawn(some);
        stage.assert_hides(&["Its last messages"]);
        let code = "Open https://example.com/device and type NORA-1234";
        say.send(code.into()).unwrap();
        stage.wait(|p| {
            let check = p.view.checks.at_work.as_ref();
            check.is_some_and(|check| !check.said.is_empty())
        });
        stage.assert_shows(&["Its last messages", code, "Stop the check"]);
        drop(say);
        // It is kept when it did not work.
        send.send(Checked {
            last: code.into(),
            ..checked(Found::SignInLate)
        })
        .unwrap();
        stage.wait(|p| p.view.checks.poll().is_some());
        stage.assert_hides(&[code]);
        stage.click("Its last messages");
        stage.assert_shows(&[code, WEB]);
    }

    /// A check at work until the sender is dropped, or given what it finds.
    fn at_work(signing: bool) -> (mpsc::Sender<Checked>, Checking) {
        let (send, found) = mpsc::channel::<Checked>();
        let work = Task::spawn("vyron-test-check", &Repaint::default(), move |_| {
            found.recv().unwrap_or_else(|_| panic!("the test is over"))
        });
        let way = signing.then(|| "web".to_owned());
        let agent = engine::External::default();
        let to_check = ToCheck::new(agent, Given::default(), way);
        (send, to_check.started(work, Leash::default()))
    }

    #[test]
    fn a_sign_in_is_checked_again_before_anything_is_said() {
        // Stopped by a click as it ended, nothing starts again.
        for (found, stops, again) in [
            (Found::Ready, false, true),
            (Found::ModesGone, false, true),
            (Found::SignInLate, false, false),
            (Found::Ready, true, false),
        ] {
            let (send, check) = at_work(true);
            let mut some = part(Checks::default());
            some.checks.start(check);
            let mut stage = drawn(some);
            stage.assert_shows(&["Waiting for you to sign in (", "Stop the check"]);
            stage.assert_hides(&["  Check"]);
            if stops {
                stage.click("Stop the check");
            }
            send.send(checked(found)).unwrap();
            let mut over = None;
            stage.wait(|p| {
                over = p.view.checks.poll();
                over.is_some()
            });
            let next = over.unwrap().again;
            assert_eq!(next.is_some(), again);
            assert_eq!(stage.view().checks.verdict.is_none(), again);
            assert!(next.is_none_or(|next| next.confirming && next.sign_in.is_none()));
            stage.draw();
            assert_eq!(stage.shows("Check stopped."), stops);
        }
    }

    #[test]
    fn a_check_fits_a_narrow_window() {
        for locale in Locale::ALL {
            let t = locale.strings();
            let narrow = |mut part: Part| {
                part.t = t;
                part.wide = 300.0;
                let stage = drawn(part);
                stage.assert_fits(300.0);
                stage
            };
            let long = "a-name/that-is-long/and-has-no-place/to-be-cut/anywhere".repeat(2);
            let stage = narrow(of(Found::SignInFailed(long.clone())));
            stage.assert_shows(&[t.xc_about, t.xc_sign_in_note, t.xa_terminal]);
            let mut ready = of(Found::Ready);
            let verdict = ready.checks.verdict.as_mut().unwrap();
            let checked = verdict.checked.as_mut().unwrap();
            checked.name = Some(long.clone());
            checked.missing = vec![long.clone()];
            checked.modes.push(mode("long", &long, &long));
            let stage = narrow(ready);
            stage.assert_shows(&[t.xc_modes, t.xc_modes_about, t.xc_modes_later]);
            narrow(of(Found::NotRunnable)).assert_shows(&[t.ms_choose]);
            let mut signing = part(Checks::default());
            let (send, check) = at_work(true);
            signing.checks.start(check);
            narrow(signing).assert_shows(&[t.xc_stop]);
            drop(send);
            let mut running = part(Checks::default());
            let (send, check) = at_work(false);
            running.checks.start(check);
            let seconds = fill(t.xc_running, &[&0]);
            let text = seconds.split('0').next().unwrap();
            narrow(running).assert_shows(&[text, t.xc_stop, t.xc_about]);
            drop(send);
        }
    }
}
