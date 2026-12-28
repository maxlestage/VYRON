//! Before an external agent starts: what the person agrees to, once for each
//! agent, and why nothing can start.

use super::{Asked, Request, small, whole};
use crate::agent::fold;
use egui::{Frame, Label, Margin, RichText, Ui};
use std::time::Instant;
use vyron_agent::external as engine;
use vyron_core::i18n::fill;
use vyron_core::{CommandId, Strings};
use vyron_filesystem::DocumentId;
use vyron_panel::icons;
use vyron_panel::look::{Palette, mix};
use vyron_settings::{ExternalAgent, ToolServer};

/// A request that has not started yet: it waits for a yes, or for files to be
/// saved.
pub struct Launch {
    /// The request.
    pub request: Request,
    /// The agent, as the settings say it when they were read.
    pub from: ExternalAgent,
    /// The same, its program found.
    pub agent: engine::External,
    /// The servers of tools it is given.
    pub servers: Vec<ToolServer>,
    /// The mark of what the person agrees to.
    pub mark: String,
    /// The mode chosen in the turn before, not in the settings yet.
    pub trying: Option<String>,
    /// The turn it takes the place of, by its place in the conversation:
    /// asked again, it left nothing.
    pub replaces: Option<usize>,
    /// What it waits for.
    pub stage: Stage,
}

/// What a request waits for.
pub enum Stage {
    /// The person says that this agent can be started.
    Agree {
        /// The details are shown.
        more: bool,
        /// They had agreed to something else.
        changed: bool,
    },
    /// The open files are saved.
    Saving {
        /// The documents being saved.
        files: Vec<DocumentId>,
        /// The saves were asked for.
        asked: bool,
        /// Since when.
        since: Instant,
    },
}

impl Launch {
    /// Its files are being saved.
    pub fn saving(&self) -> bool {
        matches!(self.stage, Stage::Saving { .. })
    }
}

/// Why nothing was started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocked {
    /// No folder is open.
    NoFolder,
    /// The folder is not trusted.
    Untrusted {
        /// It is an online project.
        online: bool,
    },
    /// The program of this agent is not there.
    Gone(String),
    /// This agent is not in the settings any more.
    Removed(String),
    /// This agent would start with this file of the project.
    Inside(String, String),
    /// These files could not be saved.
    Unsaved(String),
    /// These files changed in VYRON and on the disk.
    Both(String),
    /// Which files are only online is not known: why, in a sentence.
    Online(String),
}

impl Blocked {
    /// The agent that something is wrong with, by its name.
    pub fn agent(&self) -> Option<&str> {
        match self {
            Blocked::Gone(name) | Blocked::Removed(name) | Blocked::Inside(name, _) => Some(name),
            _ => None,
        }
    }
}

/// The frame of a card that waits for the person.
fn card<R>(ui: &mut Ui, colors: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(mix(colors.surface, colors.warning, 0.12))
        .corner_radius(8.0)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Draws a request that has not started yet.
pub fn launch(ui: &mut Ui, launch: &mut Launch, t: &Strings, colors: &Palette) -> Option<Asked> {
    let Stage::Agree { more, changed } = &mut launch.stage else {
        ui.horizontal(|ui| {
            vyron_panel::spinner::spinner(ui);
            small(ui, t.xa_saving, colors.text_muted);
        });
        return None;
    };
    let name = &launch.agent.name;
    let mut asked = None;
    card(ui, colors, |ui| {
        let title = RichText::new(fill(t.xa_agree_title, &[name])).strong();
        ui.add(Label::new(title.color(colors.text)).wrap());
        if *changed {
            small(ui, t.xa_agree_changed, colors.warning);
        }
        let sentence = RichText::new(fill(t.xa_agree, &[name])).color(colors.text);
        ui.add(Label::new(sentence).wrap());
        small(ui, t.xa_privacy, colors.text);
        if launch.from.lends {
            small(ui, t.xa_agree_lends, colors.text);
        }
        if !launch.servers.is_empty() {
            let names: Vec<&str> = launch.servers.iter().map(|s| s.name.as_str()).collect();
            let text = fill(t.xa_agree_servers, &[&names.join(", ")]);
            small(ui, text, colors.text);
        }
        let program = launch.agent.program.display();
        small(ui, fill(t.xa_agree_program, &[&program]), colors.text_muted);
        fold(ui, more, t.xa_agree_more, colors.text_muted, false);
        if *more {
            small(ui, t.xa_agree_detail, colors.text);
            if !launch.agent.args.is_empty() {
                small(ui, t.xa_args, colors.text_muted);
                let secret = engine::secret_arguments(&launch.agent.args);
                let args = launch.agent.args.iter().enumerate();
                let args: Vec<&str> = args
                    .map(|(i, arg)| {
                        if secret.contains(&i) {
                            "••••"
                        } else {
                            arg
                        }
                    })
                    .collect();
                whole(ui, "vyron-xa-agree-args", &args.join("\n"), colors);
            }
            if !launch.agent.keep.is_empty() {
                small(ui, t.xa_keep, colors.text_muted);
                let names = launch.agent.keep.join("\n");
                whole(ui, "vyron-xa-agree-keep", &names, colors);
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(fill(t.xa_agree_go, &[name])).clicked() {
                asked = Some(Asked::Agree);
            }
            if ui.button(t.cancel).clicked() {
                asked = Some(Asked::Cancel);
            }
        });
    });
    asked
}

/// Draws why nothing was started, with what changes it.
pub fn blocked(ui: &mut Ui, why: &Blocked, t: &Strings, colors: &Palette) -> Option<Asked> {
    let trust = || {
        let label = t.command(CommandId::TrustFolder);
        Some((label, Asked::Trust, Some(t.trust_help)))
    };
    let fix = || Some((t.xa_fix, Asked::Settings, None));
    let (text, button) = match why {
        Blocked::NoFolder => (t.agent_no_folder.to_owned(), None),
        Blocked::Untrusted { online: false } => (t.xa_untrusted.to_owned(), trust()),
        Blocked::Untrusted { online: true } => (t.xa_untrusted_online.to_owned(), trust()),
        Blocked::Gone(name) => (fill(t.xa_gone, &[name]), fix()),
        Blocked::Removed(name) => (fill(t.xa_removed, &[name]), fix()),
        Blocked::Inside(name, file) => (fill(t.xa_inside, &[name, file]), fix()),
        Blocked::Unsaved(files) => (fill(t.xa_unsaved, &[files]), None),
        Blocked::Both(files) => (fill(t.xa_both, &[files]), None),
        Blocked::Online(why) => (why.clone(), None),
    };
    card(ui, colors, |ui| {
        let text = RichText::new(format!("{}  {text}", icons::WARNING));
        ui.add(Label::new(text.color(colors.text)).wrap());
        let mut asked = None;
        if let Some((label, wants, hint)) = button {
            let mut button = ui.button(label);
            if let Some(hint) = hint {
                button = button.on_hover_text(hint);
            }
            asked = button.clicked().then_some(wants);
        }
        small(ui, t.xa_kept, colors.text_muted);
        asked
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::Stage as Drawn;
    use std::path::PathBuf;
    use vyron_core::Locale;
    use vyron_panel::fake::Fake;

    /// A card on stage, and what was clicked in it.
    struct Card {
        launch: Launch,
        blocked: Option<Blocked>,
        t: &'static Strings,
        wide: f32,
        asked: Vec<Asked>,
    }

    fn card_of(locale: Locale, changed: bool) -> Card {
        let args = ["--talk", "--api-key", "of-nora", "--level=2"];
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        let from = ExternalAgent {
            name: "Agent of Nora".into(),
            program: "agent-of-nora".into(),
            args: args.clone(),
            keep: vec!["NORA_KEY".into()],
            ..ExternalAgent::default()
        };
        Card {
            launch: Launch {
                request: Request {
                    root: PathBuf::from("/shop"),
                    question: "Shout".into(),
                    context: None,
                    mentions: Vec::new(),
                },
                agent: engine::External {
                    name: from.name.clone(),
                    program: PathBuf::from("/tools/of/nora/that/are/far/agent-of-nora"),
                    args,
                    keep: from.keep.clone(),
                    asks: Vec::new(),
                },
                from,
                servers: Vec::new(),
                mark: "mark".into(),
                trying: None,
                replaces: None,
                stage: Stage::Agree {
                    more: false,
                    changed,
                },
            },
            blocked: None,
            t: locale.strings(),
            wide: 560.0,
            asked: Vec::new(),
        }
    }

    fn drawn(card: Card) -> Drawn<Card> {
        Drawn::with(Fake::default(), card, |ui, card, _, _, colors| {
            ui.set_max_width(card.wide);
            let asked = match &card.blocked {
                Some(why) => blocked(ui, why, card.t, colors),
                None => launch(ui, &mut card.launch, card.t, colors),
            };
            card.asked.extend(asked);
            false
        })
    }

    #[test]
    fn the_card_says_what_the_program_receives() {
        let mut stage = drawn(card_of(Locale::En, false));
        let t = Locale::En.strings();
        // Before any click: what it is, what leaves, and what would run.
        stage.assert_shows(&[
            &fill(t.xa_agree, &[&"Agent of Nora"]),
            t.xa_privacy,
            t.xa_agree_lends,
            "agent-of-nora",
        ]);
        stage.assert_hides(&[t.xa_agree_changed, "--talk", "NORA_KEY"]);
        stage.click(t.xa_agree_more);
        stage.assert_shows(&[t.xa_agree_detail, "--talk", "--level=2", "NORA_KEY", "••••"]);
        stage.assert_hides(&["of-nora\n--level"]);
        stage.click(&fill(t.xa_agree_go, &[&"Agent of Nora"]));
        stage.click(t.cancel);
        assert!(matches!(
            stage.view().asked[..],
            [Asked::Agree, Asked::Cancel]
        ));
        drawn(card_of(Locale::En, true)).assert_shows(&[t.xa_agree_changed]);
        // Nothing lent, nothing said of it.
        let mut alone = card_of(Locale::En, false);
        alone.launch.from.lends = false;
        drawn(alone).assert_hides(&[t.xa_agree_lends, "Tickets"]);
        let mut given = card_of(Locale::En, false);
        given.launch.servers = vec![ToolServer {
            name: "Tickets".into(),
            ..ToolServer::default()
        }];
        drawn(given).assert_shows(&[&fill(t.xa_agree_servers, &[&"Tickets"])]);
    }

    #[test]
    fn a_request_whose_files_are_being_saved_has_no_button() {
        let mut card = card_of(Locale::En, false);
        card.launch.stage = Stage::Saving {
            files: Vec::new(),
            asked: true,
            since: Instant::now(),
        };
        assert!(card.launch.saving());
        let t = Locale::En.strings();
        let stage = drawn(card);
        stage.assert_shows(&[t.xa_saving]);
        stage.assert_hides(&[t.cancel, &fill(t.xa_agree_go, &[&"Agent of Nora"])]);
    }

    #[test]
    fn what_stops_a_request_says_what_changes_it() {
        let t = Locale::En.strings();
        let trust = t.command(CommandId::TrustFolder);
        let name = || "Agent of Nora".to_owned();
        let cases = [
            (Blocked::NoFolder, t.agent_no_folder.to_owned(), None),
            (
                Blocked::Untrusted { online: false },
                t.xa_untrusted.to_owned(),
                Some(trust),
            ),
            (
                Blocked::Untrusted { online: true },
                t.xa_untrusted_online.to_owned(),
                Some(trust),
            ),
            (
                Blocked::Gone(name()),
                fill(t.xa_gone, &[&name()]),
                Some(t.xa_fix),
            ),
            (
                Blocked::Removed(name()),
                fill(t.xa_removed, &[&name()]),
                Some(t.xa_fix),
            ),
            (
                Blocked::Inside(name(), "run.sh".into()),
                fill(t.xa_inside, &[&name(), &"run.sh"]),
                Some(t.xa_fix),
            ),
            (
                Blocked::Unsaved("a.txt".into()),
                fill(t.xa_unsaved, &[&"a.txt"]),
                None,
            ),
            (
                Blocked::Both("a.txt".into()),
                fill(t.xa_both, &[&"a.txt"]),
                None,
            ),
            (
                Blocked::Online(t.oa_not_yet.to_owned()),
                t.oa_not_yet.to_owned(),
                None,
            ),
        ];
        for (why, text, button) in cases {
            let mut card = card_of(Locale::En, false);
            card.blocked = Some(why);
            let mut stage = drawn(card);
            stage.assert_shows(&[&text, t.xa_kept]);
            for label in [trust, t.xa_fix] {
                if button == Some(label) {
                    stage.click(label);
                } else {
                    stage.assert_hides(&[label]);
                }
            }
            let asked = &stage.view().asked;
            assert_eq!(asked.len(), usize::from(button.is_some()));
            let settings = asked.iter().any(|a| matches!(a, Asked::Settings));
            assert_eq!(settings, button == Some(t.xa_fix));
        }
    }

    #[test]
    fn the_cards_fit_a_narrow_panel() {
        for locale in Locale::ALL {
            let mut card = card_of(locale, true);
            card.wide = 300.0;
            card.launch.stage = Stage::Agree {
                more: true,
                changed: true,
            };
            let stage = drawn(card);
            stage.assert_fits(300.0);
            let t = locale.strings();
            stage.assert_shows(&[t.xa_agree_detail, t.xa_args, t.xa_keep, t.cancel]);
            let long = "a-folder/with-a-name-that-is-long/and-another-one/file.txt";
            for why in [
                Blocked::Untrusted { online: true },
                Blocked::Removed("Agent of Nora".into()),
                Blocked::Inside("Agent of Nora".into(), long.into()),
                Blocked::Unsaved(format!("{long}, {long}")),
            ] {
                let mut card = card_of(locale, false);
                card.wide = 300.0;
                card.blocked = Some(why);
                let stage = drawn(card);
                stage.assert_fits(300.0);
                stage.assert_shows(&[t.xa_kept]);
            }
        }
    }
}
