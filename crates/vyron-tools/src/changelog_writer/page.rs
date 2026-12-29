//! The page of a release on the server of the project: what is there, then,
//! once the person said yes, the page made with the notes.

mod files;
mod origin;
mod sums;

use self::files::{Joined, NoPage, Proof, Sending};
use self::origin::{Looked, Seen};
use super::release::main;
use crate::pipeline::follow::{Refused, refused, unreached};
use crate::workflows::shelf;
use egui::{Button, RichText, ScrollArea, TextEdit, Ui};
use std::path::Path;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_forge::releases::{Found, Release, Shown};
use vyron_forge::{Fault, Kind};
use vyron_git::signing::SigningKey;
use vyron_panel::host::Host;
use vyron_panel::icons;
use vyron_panel::look::Palette;
use vyron_panel::servers::Server;
use vyron_panel::task::{self, Task};
use vyron_understand::changelog;

/// What is known of the page.
enum State {
    /// The server has not the tag.
    NoTag,
    /// There is one already.
    There(Shown),
    /// There is none: the question is shown.
    ToMake,
    /// It was made here.
    Made(Shown),
}

type Said = Result<State, Refused>;

/// What is read of the project meanwhile.
struct Here {
    /// The key the person signs with.
    key: Option<SigningKey>,
    /// The commit of the tag.
    commit: Option<String>,
}

pub(super) struct Page {
    /// Where, and whose account.
    server: Server,
    tag: String,
    title: String,
    notes: String,
    early: bool,
    state: Option<Said>,
    looking: Option<Task<(Said, Here)>>,
    making: Option<Task<Said>>,
    /// What goes with it.
    files: Vec<Joined>,
    /// Whether the list of their prints goes too, and is signed.
    list: bool,
    signs: bool,
    here: Here,
    /// Whether what is known of their making goes too.
    says_origin: bool,
    /// Their making being looked for.
    tracing: Option<Task<Vec<Looked>>>,
    /// Whether the person said yes meanwhile.
    agreed: bool,
    /// The files on their way.
    sending: Option<Sending>,
    /// Why the last file was not joined.
    left_out: Option<String>,
}

/// What the person asked for.
pub(super) enum Asked {
    Look,
    Make,
    Connect,
    /// Join a file.
    Join,
}

/// The server as its address names it: `git.example.com:8443`.
fn place(server: &Server) -> String {
    let web = server.address.web();
    let place = web.split_once("://").map(|(_, place)| place);
    place.unwrap_or(&web).trim_end_matches('/').to_owned()
}

fn look(server: &Server, tag: &str, t: &'static Strings) -> Said {
    let publisher = server.publisher();
    let publisher = publisher.map_err(|why| unreached(why, server, t))?;
    match publisher.look(tag) {
        Ok(Found { tag: false, .. }) => Ok(State::NoTag),
        Ok(Found { release, .. }) => Ok(release.map_or(State::ToMake, State::There)),
        Err(fault) => Err(refused(&fault, server, t)),
    }
}

fn make(server: &Server, release: Release, files: &Sending, t: &'static Strings) -> Said {
    let publisher = server.publisher();
    let publisher = publisher.map_err(|why| unreached(why, server, t))?;
    let there = place(server);
    files
        .publish(&*publisher, release)
        .map(State::Made)
        .map_err(|no| {
            let fault = match &no {
                NoPage::Failed(failed, _) => &failed.fault,
                NoPage::Unsigned(_) => &Fault::Stopped,
            };
            let why = match fault {
                Fault::NotNow => Refused {
                    text: fill(t.nv_page_refused, &[&there]),
                    sign_in: false,
                },
                Fault::Stopped => Refused {
                    text: t.nv_page_stopped.to_owned(),
                    sign_in: false,
                },
                fault => refused(fault, server, t),
            };
            let text = files::told(&no, &there, &why.text, t);
            Refused { text, ..why }
        })
}

impl Page {
    /// Asks what there is for this tag. The notes are those of the project
    /// at `root`, as they are now.
    pub(super) fn look(
        host: &dyn Host,
        server: Server,
        root: &Path,
        tag: &str,
        title: String,
        early: bool,
    ) -> Page {
        let text = std::fs::read_to_string(root.join(super::release::NOTES));
        let notes = text.ok().and_then(|text| changelog::release(&text, tag));
        let t = host.strings();
        let (there, name) = (server.clone(), tag.to_owned());
        let repo = host.git_repo();
        let work = move |_: &_| {
            let here = Here {
                key: repo.as_ref().and_then(|repo| repo.signing_key()),
                commit: repo.and_then(|repo| repo.commit_of_tag(&name)),
            };
            (look(&there, &name, t), here)
        };
        Page {
            server,
            tag: tag.to_owned(),
            title,
            notes: notes.unwrap_or_default(),
            early,
            state: None,
            looking: Some(Task::spawn("vyron-release", &host.repaint(), work)),
            making: None,
            files: Vec::new(),
            list: true,
            signs: false,
            here: Here {
                key: None,
                commit: None,
            },
            says_origin: false,
            tracing: None,
            agreed: false,
            sending: None,
            left_out: None,
        }
    }

    /// The same, with the files of the one before.
    pub(super) fn with_files_of(mut self, before: Option<Page>) -> Page {
        if let Some(before) = before {
            self.files = before.files;
            // The tag may be on another commit now.
            self.files.iter_mut().for_each(Joined::forgets);
            (self.list, self.signs) = (before.list, before.signs);
            self.says_origin = before.says_origin;
        }
        self
    }

    /// Joins the file at `path`, that the person picked.
    pub(super) fn join(&mut self, path: &Path, t: &Strings) {
        self.left_out = None;
        self.agreed = false;
        match Joined::new(path, t) {
            Ok(file) => files::add(&mut self.files, file),
            Err(why) => self.left_out = Some(why),
        }
    }

    /// Whether this is the page of a project seen in this way.
    pub(super) fn is_on(&self, server: &Server) -> bool {
        self.server == *server
    }

    /// Whether the page is being made, that goes on wherever the person is.
    pub(super) fn is_busy(&self) -> bool {
        self.making.is_some()
    }

    pub(super) fn is_waited(&self) -> bool {
        self.is_busy() || self.looking.is_some() || self.tracing.is_some()
    }

    /// Looks for the making of the files that were just joined.
    fn trace(&mut self, host: &mut dyn Host, root: &Path) {
        if self.tracing.is_some() || !matches!(self.state, Some(Ok(State::ToMake))) {
            return;
        }
        let files = files::unseen(&self.files);
        if files.is_empty() {
            return;
        }
        let place = shelf::place(host, root);
        let tag = self.here.commit.clone();
        let work = move |worker: &task::Worker<_>| {
            origin::look(files, place, tag.as_deref(), worker.stop_flag())
        };
        self.tracing = Some(Task::spawn("vyron-release", &host.repaint(), work));
    }

    /// Whether the server has not the tag.
    pub(super) fn lacks_the_tag(&self) -> bool {
        matches!(self.state, Some(Ok(State::NoTag)))
    }

    /// Takes what is over.
    pub(super) fn poll(&mut self, host: &mut dyn Host, root: &Path) {
        if let Some((said, here)) = task::take(&mut self.looking, host, |t| t.cw_title) {
            self.here = here;
            self.state = Some(said);
        }
        if let Some(found) = task::take(&mut self.tracing, host, |t| t.cw_title) {
            files::learn(&mut self.files, found);
        }
        self.trace(host, root);
        if self.agreed && self.tracing.is_none() {
            self.agreed = false;
            // What they could not see before they said yes is asked again.
            let seen = self.files.iter().filter_map(Joined::seen);
            if seen.into_iter().all(Seen::is_sure) {
                self.make(host, root);
            }
        }
        if let Some(said) = task::take(&mut self.making, host, |t| t.cw_title) {
            let t = host.strings();
            let told = match &said {
                Ok(_) => {
                    let there = place(&self.server);
                    (Level::Info, fill(t.nv_page_made, &[&self.tag, &there]))
                }
                Err(why) => {
                    let asked = self.sending.as_ref().is_some_and(Sending::is_stopped);
                    let level = if asked { Level::Info } else { Level::Error };
                    (level, why.text.clone())
                }
            };
            host.run_over(root, Some(told));
            self.sending = None;
            self.state = Some(said);
        }
    }

    /// Makes the page: the person said yes.
    pub(super) fn make(&mut self, host: &mut dyn Host, root: &Path) {
        if !matches!(self.state, Some(Ok(State::ToMake))) {
            return;
        }
        self.agreed = self.tracing.is_some();
        if self.is_waited() {
            return;
        }
        let list = self.list && files::may_have_a_list(&self.files);
        let key = self.here.key.clone().filter(|_| list && self.signs);
        // The project can name the program that signs.
        if key.is_some() && !host.may_run(root) {
            return;
        }
        let t = host.strings();
        let (server, tag) = (self.server.clone(), self.tag.clone());
        let name = match self.title.trim() {
            "" => tag.clone(),
            title => title.to_owned(),
        };
        let (notes, early) = (self.notes.clone(), self.early);
        let address = || format!("{}/{}", server.address.web(), server.path);
        let origin = self.says_origin.then(address);
        let proof = Proof { list, key, origin };
        let sending = Sending::new(self.files.clone(), proof, root);
        self.sending = Some(sending.clone());
        let work = move |_: &_| {
            let release = Release {
                tag: &tag,
                name: &name,
                notes: &notes,
                early,
            };
            make(&server, release, &sending, t)
        };
        self.state = None;
        self.making = Some(Task::spawn("vyron-release", &host.repaint(), work));
    }

    /// Draws what is known; gives what the person asked for.
    pub(super) fn draw(
        &mut self,
        ui: &mut Ui,
        t: &'static Strings,
        colors: &Palette,
    ) -> Option<Asked> {
        if let Some(sending) = &self.sending {
            sending.draw(ui, t, colors);
            return None;
        }
        let there = place(&self.server);
        let known = match self.state.as_ref()? {
            Err(why) if why.sign_in => return connect(ui, &why.text, t, colors),
            Err(why) => {
                ui.label(RichText::new(&why.text).color(colors.warning));
                return None;
            }
            Ok(State::NoTag) => {
                let text = fill(t.nv_page_no_tag, &[&self.tag, &there]);
                ui.label(RichText::new(text).color(colors.warning));
                return None;
            }
            Ok(State::ToMake) => None,
            Ok(State::There(shown)) => Some((t.nv_page_there, shown)),
            Ok(State::Made(shown)) => Some((t.nv_page_made, shown)),
        };
        if let Some((text, shown)) = known {
            let text = fill(text, &[&self.tag, &there]);
            ui.label(RichText::new(text).color(colors.text));
            if let Some(page) = &shown.page {
                let label = format!("{}  {}", icons::GLOBE, t.nv_page_see);
                if ui.button(label).on_hover_text(page).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(page));
                }
            }
            return None;
        }
        self.draw_question(ui, &there, t, colors)
    }

    fn draw_question(
        &mut self,
        ui: &mut Ui,
        there: &str,
        t: &'static Strings,
        colors: &Palette,
    ) -> Option<Asked> {
        let muted = |text: &str| RichText::new(text).size(12.0).color(colors.text_muted);
        let Some(login) = self.server.login.clone() else {
            let text = fill(t.nv_page_account, &[&there]);
            return connect(ui, &text, t, colors);
        };
        ui.horizontal(|ui| {
            let label = ui.label(muted(t.nv_page_title));
            let field = TextEdit::singleline(&mut self.title).desired_width(360.0);
            ui.add(field).labelled_by(label.id);
        });
        // GitLab makes no difference.
        if self.server.kind != Some(Kind::GitLab) {
            ui.checkbox(&mut self.early, t.nv_page_early);
        }
        ui.add_space(4.0);
        if self.notes.is_empty() {
            ui.label(muted(&fill(t.nv_page_no_notes, &[&self.tag])));
        } else {
            ui.label(muted(t.nv_page_notes));
            ScrollArea::vertical()
                .id_salt("vyron-release-notes")
                .auto_shrink([false, true])
                .max_height((ui.available_height() - self.below()).clamp(60.0, 320.0))
                .show(ui, |ui| {
                    ui.label(RichText::new(&self.notes).monospace().size(12.0));
                });
        }
        ui.add_space(4.0);
        files::draw(&mut self.files, &self.tag, ui, t, colors);
        let mut asked = None;
        let join = format!("{}  {}", icons::ADD, t.nv_page_join);
        ui.horizontal(|ui| {
            if ui.button(join).clicked() {
                asked = Some(Asked::Join);
            }
            // Beside it: what comes and goes moves nothing under the pointer.
            if self.tracing.is_some() {
                ui.label(muted(t.nv_page_tracing));
            }
        });
        if let Some(why) = &self.left_out {
            ui.label(RichText::new(why).color(colors.warning));
        }
        if files::may_say_the_origin(&self.files) {
            files::draw_origin(&mut self.says_origin, &self.files, ui, t, colors);
        }
        if files::may_have_a_list(&self.files) {
            let wanted = (&mut self.list, &mut self.signs);
            files::draw_proof(wanted, self.here.key.as_ref(), ui, t);
        }
        ui.add_space(8.0);
        let question = fill(
            t.nv_page_ask,
            &[&self.tag, &self.server.path, &there, &login],
        );
        ui.label(RichText::new(question).color(colors.warning));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.add(main(icons::GLOBE, t.nv_page_yes, colors)).clicked() {
                asked = Some(Asked::Make);
            }
            if ui.button(t.cancel).clicked() {
                self.state = None;
            }
        });
        asked
    }

    /// The height of what is under the notes.
    fn below(&self) -> f32 {
        let said = self
            .files
            .iter()
            .filter(|file| file.seen().is_some())
            .count();
        let more = 2 * usize::from(said > 0);
        let files = (self.files.len() + said + more) as f32;
        let proof = match files::may_have_a_list(&self.files) {
            true => 1.0 + f32::from(self.list && self.here.key.is_some()),
            false => 0.0,
        };
        130.0 + 24.0 * (files + proof)
    }

    /// Whether there is nothing more to look at.
    fn is_shown(&self) -> bool {
        let known =
            |state: &Said| matches!(state, Ok(State::There(_) | State::Made(_) | State::ToMake));
        self.state.as_ref().is_some_and(known)
    }
}

/// What an account would change, and the way to one.
fn connect(ui: &mut Ui, text: &str, t: &Strings, colors: &Palette) -> Option<Asked> {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(text).color(colors.warning));
        ui.button(t.vp_connect).clicked().then_some(Asked::Connect)
    })
    .inner
}

/// The page of this release on `server`: what is known, and the button to
/// look.
pub(super) fn draw(
    page: &mut Option<Page>,
    server: &Server,
    ui: &mut Ui,
    t: &'static Strings,
    colors: &Palette,
) -> Option<Asked> {
    ui.add_space(8.0);
    if server.kind.is_none() {
        let text = fill(t.nv_page_unknown, &[&place(server)]);
        return connect(ui, &text, t, colors);
    }
    let mut asked = page.as_mut().and_then(|page| page.draw(ui, t, colors));
    let full = |page: &Page| page.is_shown() || page.sending.is_some();
    if page.as_ref().is_some_and(full) {
        return asked;
    }
    let free = !page.as_ref().is_some_and(Page::is_waited);
    let text = fill(t.nv_page_look, &[&place(server)]);
    let label = format!("{}  {text}", icons::GLOBE);
    if ui.add_enabled(free, Button::new(label)).clicked() {
        asked = Some(Asked::Look);
    }
    asked
}

#[cfg(test)]
mod tests;
