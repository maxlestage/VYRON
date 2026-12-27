//! A private file (`.env`, a key…) leaves for a model only once the person
//! said yes: asked once a file, for each provider, until VYRON is closed.
//! The work that would send it waits for the answer; a no sends nothing.
//!
//! A model of this computer asks nothing: nothing leaves.

use crate::workbench::Workbench;
use egui::{Id, RichText};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Weak};
use std::time::Duration;
use vyron_ai::{CUSTOM, Provider};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::task::Repaint;

/// What the model reads in place of a private file the person kept.
pub(crate) const WITHHELD: &str = "(a private file: the person did not let its text be sent)";

/// Whether the text of a private file was left out of what goes with a
/// question, whichever agent or model that question was for: nothing of the
/// file is in it, and nobody has to be asked about it.
pub(crate) fn left_out(c: &crate::ai::Context) -> bool {
    [WITHHELD, crate::agent::PRIVATE, crate::external::PRIVATE].contains(&c.text.as_str())
}

/// A file, and where it would go.
type Trip = (PathBuf, String);

/// What the person said of the private files.
pub(crate) struct Private {
    agreed: HashSet<Trip>,
    refused: HashSet<Trip>,
    asks: Vec<Ask>,
    /// The questions of works under way, which learnt late where their text
    /// goes.
    late: (Sender<Ask>, Receiver<Ask>),
}

impl Default for Private {
    fn default() -> Private {
        Private {
            agreed: HashSet::new(),
            refused: HashSet::new(),
            asks: Vec::new(),
            late: channel(),
        }
    }
}

/// A question to the person.
struct Ask {
    trip: Trip,
    /// The provider, as the person knows it.
    to: String,
    /// The works that wait, as long as they are not dropped.
    waiting: Vec<(Sender<bool>, Weak<()>)>,
}

/// The leave to send some files: what the work waits for.
pub(crate) struct Leave {
    /// Each file asked about: its name, the answer.
    answers: Vec<(String, Receiver<bool>)>,
    /// The files not asked about, as no model is chosen yet: the one the
    /// provider offers may be on this computer or not.
    unsure: Vec<Trip>,
    /// Where they are asked about then.
    late: Sender<Ask>,
    repaint: Repaint,
    /// Dropped with the work: the question goes too.
    alive: Arc<()>,
}

impl Leave {
    /// What must be so before anything is sent: the person agreed, and the
    /// provider has a model, the first it offers when none is chosen. What
    /// to say when it is not so. Asks the provider: on the thread of the
    /// work.
    pub(crate) fn ready(
        &self,
        provider: &mut Provider,
        stop: &AtomicBool,
        t: &'static Strings,
    ) -> Result<(), String> {
        let refused = |kept: String| fill(t.ai_private_refused, &[&kept]);
        self.wait(stop).map_err(refused)?;
        if !vyron_ai::choose_model(provider) {
            let name = crate::ai::provider_name(provider.entry, t);
            return Err(fill(t.ai_no_model, &[&name]));
        }
        self.wait_late(provider, stop, t).map_err(refused)
    }

    /// Asks about the files kept aside, now that the model is known.
    fn wait_late(
        &self,
        provider: &Provider,
        stop: &AtomicBool,
        t: &'static Strings,
    ) -> Result<(), String> {
        if self.unsure.is_empty() || vyron_ai::stays_here(provider) {
            return Ok(());
        }
        let mut answers = Vec::new();
        for trip in &self.unsure {
            let (tell, answer) = channel();
            answers.push((name(&trip.0), answer));
            // Without a window to ask in, the answer never comes: a no.
            let _ = self.late.send(Ask {
                trip: trip.clone(),
                to: destination(provider, t),
                waiting: vec![(tell, Arc::downgrade(&self.alive))],
            });
        }
        if let Some(ctx) = self.repaint.get() {
            ctx.request_repaint();
        }
        wait_for(&answers, stop)
    }

    /// Waits for the person; the name of a file they keep, if they do. A
    /// work told to stop does not wait any more, and has no leave.
    pub(crate) fn wait(&self, stop: &AtomicBool) -> Result<(), String> {
        wait_for(&self.answers, stop)
    }
}

fn wait_for(answers: &[(String, Receiver<bool>)], stop: &AtomicBool) -> Result<(), String> {
    for (name, answer) in answers {
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err(name.clone());
            }
            match answer.recv_timeout(Duration::from_millis(50)) {
                Ok(true) => break,
                Ok(false) | Err(RecvTimeoutError::Disconnected) => return Err(name.clone()),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
    Ok(())
}

/// Where the text would go, for the person.
fn destination(provider: &Provider, t: &'static Strings) -> String {
    let name = crate::ai::provider_name(provider.entry, t);
    if provider.entry.id == CUSTOM {
        format!("{name} ({})", provider.endpoint)
    } else if vyron_ai::in_ollama_cloud(provider) {
        format!("{name} ({})", provider.model)
    } else {
        name
    }
}

/// Whether what is sent surely stays on this computer: Ollama may pass a
/// model on to its cloud, and says which only by its name.
fn surely_here(provider: &Provider) -> bool {
    vyron_ai::stays_here(provider)
        && (provider.entry.kind != vyron_ai::Kind::Ollama || !provider.model.trim().is_empty())
}

/// Whether a file is private, by its name or by that of the file its link
/// leads to.
pub(crate) fn is_private(path: &Path) -> bool {
    let named = |p: &Path| vyron_agent::is_private(&p.to_string_lossy());
    named(path) || std::fs::canonicalize(path).is_ok_and(|p| named(&p))
}

/// The name of a file, for the person.
pub(crate) fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn trip(path: &Path, provider: &Provider) -> Trip {
    let to = format!("{}@{}", provider.entry.id, provider.endpoint);
    (path.to_path_buf(), to)
}

impl Private {
    /// Whether the person said no to this file, and was not asked again.
    pub(crate) fn kept(&self, path: &Path, provider: &Provider) -> bool {
        !surely_here(provider) && self.refused.contains(&trip(path, provider))
    }

    /// Whether this provider may read this file without a question.
    pub(crate) fn may_read(&self, path: &Path, provider: &Provider) -> bool {
        !crate::rule::asks_to_send(true, surely_here(provider))
            || self.agreed.contains(&trip(path, provider))
    }

    /// Takes the questions of the works under way.
    fn take_late(&mut self) {
        while let Ok(ask) = self.late.1.try_recv() {
            if self.agreed.contains(&ask.trip) {
                for (tell, _) in ask.waiting {
                    // A work dropped meanwhile needs no answer.
                    let _ = tell.send(true);
                }
            } else if let Some(there) = self.asks.iter_mut().find(|a| a.trip == ask.trip) {
                there.waiting.extend(ask.waiting);
            } else {
                self.asks.push(ask);
            }
        }
    }

    /// The person asks for this file themselves: a no from before does not
    /// answer for it.
    pub(crate) fn ask_again(&mut self, path: &Path) {
        self.refused.retain(|(p, _)| p != path);
    }
}

impl Workbench {
    /// The leave to send these files to `provider`: the person is asked
    /// about the private ones they did not agree to yet.
    pub(crate) fn leave<'a>(
        &mut self,
        files: impl IntoIterator<Item = &'a Path>,
        provider: &Provider,
    ) -> Leave {
        let alive = Arc::new(());
        let mut answers = Vec::new();
        let mut unsure = Vec::new();
        let to = destination(provider, self.strings());
        let here = surely_here(provider);
        for file in files {
            let trip = trip(file, provider);
            let private = &mut self.ai.private;
            if private.agreed.contains(&trip) || !crate::rule::asks_to_send(is_private(file), here)
            {
                continue;
            }
            if vyron_ai::stays_here(provider) {
                unsure.push(trip);
                continue;
            }
            let (tell, answer) = channel();
            let waiting = (tell, Arc::downgrade(&alive));
            answers.push((name(file), answer));
            if let Some(ask) = private.asks.iter_mut().find(|a| a.trip == trip) {
                ask.waiting.push(waiting);
                continue;
            }
            self.ai.private.asks.push(Ask {
                trip,
                to: to.clone(),
                waiting: vec![waiting],
            });
        }
        if !answers.is_empty()
            && let Some(ctx) = self.repaint.get()
        {
            ctx.request_repaint();
        }
        Leave {
            answers,
            unsure,
            late: self.ai.private.late.0.clone(),
            repaint: self.repaint.clone(),
            alive,
        }
    }

    /// Takes the answer of the person about the first question.
    fn private_answer(&mut self, yes: bool) {
        if self.ai.private.asks.is_empty() {
            return;
        }
        let ask = self.ai.private.asks.remove(0);
        if yes {
            self.ai.private.refused.remove(&ask.trip);
            self.ai.private.agreed.insert(ask.trip);
        } else {
            // The questions after this one go without it.
            for turn in self.ai.assistant.all_turns_mut() {
                for c in turn.context.iter_mut().chain(&mut turn.mentions) {
                    if c.file.as_ref() == Some(&ask.trip.0) {
                        c.text = WITHHELD.to_owned();
                    }
                }
            }
            self.ai.private.refused.insert(ask.trip);
        }
        for (tell, _) in ask.waiting {
            // A work dropped meanwhile needs no answer.
            let _ = tell.send(yes);
        }
    }
}

/// The question about a private file, over the window.
pub(crate) fn window(wb: &mut Workbench, ctx: &egui::Context, t: &'static Strings) {
    wb.ai.private.take_late();
    // Nobody waits for the answer any more: the question goes.
    wb.ai
        .private
        .asks
        .retain(|a| a.waiting.iter().any(|(_, w)| w.strong_count() > 0));
    let Some(ask) = wb.ai.private.asks.first() else {
        return;
    };
    let mut answer = None;
    let modal = crate::modal::ask(ctx, Id::unique("vyron-ai-private"), |ui| {
        ui.set_max_width(420.0);
        crate::modal::is_title(&ui.heading(t.ai_private_title));
        ui.add_space(6.0);
        ui.label(fill(t.ai_private_text, &[&name(&ask.trip.0), &ask.to]));
        ui.add_space(4.0);
        ui.label(t.ai_private_known);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui
                .button(RichText::new(t.ai_private_keep).strong())
                .clicked()
            {
                answer = Some(false);
            }
            if ui.button(t.ai_private_send).clicked() {
                answer = Some(true);
            }
        });
    });
    if modal.should_close() && answer.is_none() {
        answer = Some(false);
    }
    if let Some(yes) = answer {
        wb.private_answer(yes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_asked_about_once_for_each_place() {
        let mut wb = Workbench::new(crate::Options::default());
        let mut far = Provider::new(vyron_ai::find("custom"));
        far.endpoint = "https://models.example.com/v1".into();
        let stop = AtomicBool::new(false);
        let env = Path::new("/shop/.env");
        // Nothing private: nothing asked.
        let leave = wb.leave([Path::new("/shop/main.rs")], &far);
        assert!(leave.wait(&stop).is_ok() && wb.ai.private.asks.is_empty());
        // Two works, one question, one answer for both.
        let (a, b) = (wb.leave([env], &far), wb.leave([env], &far));
        assert_eq!(wb.ai.private.asks.len(), 1);
        wb.private_answer(false);
        assert_eq!(a.wait(&stop), Err(".env".into()));
        assert_eq!(b.wait(&stop), Err(".env".into()));
        assert!(wb.ai.private.kept(env, &far));
        // Asked again, agreed: not asked any more there, but elsewhere.
        let leave = wb.leave([env], &far);
        wb.private_answer(true);
        assert!(leave.wait(&stop).is_ok() && !wb.ai.private.kept(env, &far));
        assert!(wb.leave([env], &far).wait(&stop).is_ok());
        let mut other = far.clone();
        other.endpoint = "https://other.example.com/v1".into();
        let leave = wb.leave([env], &other);
        assert_eq!(wb.ai.private.asks.len(), 1);
        // A work told to stop has no leave.
        stop.store(true, Ordering::Relaxed);
        assert!(leave.wait(&stop).is_err());
        // A model of this computer: nothing leaves, nothing is asked.
        let here = Provider::new(vyron_ai::find("ollama"));
        assert!(vyron_ai::stays_here(&here));
        assert!(wb.leave([env], &here).answers.is_empty());
    }

    #[test]
    fn a_model_known_late_to_be_elsewhere_is_asked_about() {
        let mut wb = Workbench::new(crate::Options::default());
        let t = wb.strings();
        let stop = AtomicBool::new(false);
        let env = Path::new("/shop/.env");
        let mut p = Provider::new(vyron_ai::find("ollama"));
        // No model yet: nothing to ask, but it is remembered.
        let leave = wb.leave([env], &p);
        assert!(wb.ai.private.asks.is_empty() && leave.unsure.len() == 1);
        assert!(!wb.ai.private.may_read(env, &p));
        p.model = "tiny".into();
        assert_eq!(leave.ready(&mut p, &stop, t), Ok(()));
        // The model turns out to be of a cloud: asked before anything goes.
        for yes in [false, true] {
            p.model.clear();
            let leave = wb.leave([env], &p);
            p.model = "tiny:cloud".into();
            let mut far = p.clone();
            let work =
                std::thread::spawn(move || leave.ready(&mut far, &AtomicBool::new(false), t));
            while wb.ai.private.asks.is_empty() {
                std::thread::sleep(Duration::from_millis(5));
                wb.ai.private.take_late();
            }
            assert!(wb.ai.private.asks[0].to.contains("tiny:cloud"));
            wb.private_answer(yes);
            assert_eq!(work.join().unwrap().is_ok(), yes);
            assert_eq!(wb.ai.private.kept(env, &p), !yes);
        }
    }
}
