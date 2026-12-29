//! Merge Requests: what people propose for the project on its server, read,
//! talked about and put in from VYRON (`vyron_forge::reviews`).
//!
//! Nothing is sent but what the person asks for, once. A yes, a comment and a
//! merge are for the commit they read: when others came since, the server
//! refuses and the window says to read it again.

mod page;
#[cfg(test)]
mod tests;

use crate::pipeline::follow::{Refused, refused, unreached};
use std::path::PathBuf;
use std::sync::Arc;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_forge::Fault;
use vyron_forge::reviews::{Comment, Line, New, Request, Reviews, Verdict, Way, Whole};
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::servers::Server;
use vyron_panel::task::{Ended, Task};
use vyron_panel::tool::Tool;

/// What the person writes about.
#[derive(Debug, Clone, PartialEq)]
pub enum About {
    /// The whole proposal.
    All,
    /// A line of it.
    Line(Line),
    /// A talk: the first words of it.
    Talk(Box<Comment>),
}

/// What is being written.
#[derive(Debug, Clone, PartialEq)]
pub struct Writing {
    /// What it is about.
    pub about: About,
    /// What is typed.
    pub text: String,
    focused: bool,
}

/// A proposal being made.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Draft {
    /// Its title.
    pub title: String,
    /// What it says.
    pub body: String,
    /// The branch it comes from.
    pub from: String,
    /// The branch it goes to.
    pub into: String,
    /// It is not finished.
    pub draft: bool,
}

/// What was asked of the server.
#[derive(Debug, Clone, PartialEq)]
enum Doing {
    Say(Writing),
    Judge(Verdict, String),
    Merge(Way),
    Make(Draft),
}

/// What was read.
enum Read {
    List(Vec<Request>, Option<String>),
    One(Box<Whole>),
}

/// What a task gives: what it asked with, and what it found.
type Found<T> = (Option<Arc<dyn Reviews>>, Result<T, Refused>);

/// The Merge Requests window.
#[derive(Default)]
pub struct ReviewsState {
    /// Whether it is open.
    pub open: bool,
    /// The project.
    pub root: Option<PathBuf>,
    /// Its server.
    pub server: Option<Server>,
    /// The branch checked out.
    pub branch: Option<String>,
    /// The branch proposals go to, once it is known.
    pub base: Option<String>,
    /// The proposals that wait.
    pub list: Option<Vec<Request>>,
    /// The number of the one looked at.
    pub chosen: Option<u64>,
    /// What is in it.
    pub whole: Option<Whole>,
    /// The file looked at, among its files; none for what was said.
    pub file: Option<usize>,
    /// What is being written.
    pub writing: Option<Writing>,
    /// The proposal being made.
    pub draft: Option<Draft>,
    /// The person is asked before a merge.
    pub question: Option<Way>,
    /// Why the last reading failed.
    pub trouble: Option<Refused>,
    /// What came of what was asked.
    pub said: Option<Result<String, Refused>>,
    remote: Option<String>,
    subject: String,
    asks_with: Option<Arc<dyn Reviews>>,
    reading: Option<Task<Found<Read>>>,
    doing: Option<(Doing, Task<Found<Option<u64>>>)>,
}

/// Does `ask` with what there is to ask with, or with a new one. What the
/// server refuses is told by `words`, when it is not about the account.
fn with<T>(
    server: &Server,
    known: Option<Arc<dyn Reviews>>,
    (t, words): (&'static Strings, &'static str),
    ask: impl FnOnce(&dyn Reviews) -> Result<T, Fault>,
) -> Found<T> {
    let there = match known.map_or_else(|| server.reviews(), Ok) {
        Ok(there) => there,
        Err(why) => return (None, Err(unreached(why, server, t))),
    };
    match ask(&*there) {
        Ok(found) => (Some(there), Ok(found)),
        Err(Fault::NotNow) => {
            let text = fill(words, &[&server.address.host()]);
            let sign_in = false;
            (Some(there), Err(Refused { text, sign_in }))
        }
        Err(fault) => {
            let kept = (fault != Fault::BadToken).then_some(there);
            (kept, Err(refused(&fault, server, t)))
        }
    }
}

fn lost<T>(ended: Ended<Found<T>>, t: &'static Strings) -> Found<T> {
    match ended {
        Ended::Done(found) => found,
        Ended::Lost => {
            let text = fill(t.task_lost, &[&t.mr_title]);
            let sign_in = false;
            (None, Err(Refused { text, sign_in }))
        }
    }
}

impl ReviewsState {
    /// Lets go of the project read: what was asked for it, what was found.
    fn forget(&mut self) {
        *self = ReviewsState {
            open: self.open,
            ..ReviewsState::default()
        };
    }

    /// Opens the window, and reads the proposals again.
    fn show_reviews(&mut self, host: &mut dyn Host) {
        let root = host.root();
        if self.root != root {
            self.forget();
        }
        self.open = true;
        self.root = root;
        let repo = self.root.as_deref().and_then(vyron_git::Repo::discover);
        self.remote = repo.as_ref().and_then(|r| r.remote_url("origin"));
        self.branch = repo.as_ref().and_then(vyron_git::Repo::current_branch);
        let message = repo.as_ref().and_then(vyron_git::Repo::last_message);
        let subject = message.and_then(|text| text.lines().next().map(str::to_owned));
        self.subject = subject.unwrap_or_default();
        self.look(host);
        // Asked again with the token there is now.
        self.asks_with = None;
        self.read(host);
    }

    /// Sees which server and which account it is now.
    fn look(&mut self, host: &dyn Host) {
        let now = self.remote.as_deref().and_then(|r| host.server_of(r));
        if self.server != now {
            let kept = ReviewsState {
                open: self.open,
                root: self.root.take(),
                branch: self.branch.take(),
                remote: self.remote.take(),
                subject: std::mem::take(&mut self.subject),
                ..ReviewsState::default()
            };
            *self = kept;
        }
        self.server = now;
    }

    /// The server, when VYRON reads proposals there.
    fn there(&self) -> Option<&Server> {
        self.server.as_ref().filter(|server| server.has_reviews())
    }

    /// Whether an account can answer.
    fn is_signed(&self) -> bool {
        self.server.as_ref().is_some_and(Server::is_signed)
    }

    /// Whether the proposal looked at is the person's own.
    fn is_mine(&self) -> bool {
        let login = self.server.as_ref().and_then(|s| s.login.as_deref());
        let author = self.whole.as_ref().map(|w| w.request.author.as_str());
        login.is_some() && login == author
    }

    /// Whether something is being asked.
    fn is_busy(&self) -> bool {
        self.reading.is_some() || self.doing.is_some()
    }

    /// Reads the one looked at, or the list.
    fn read(&mut self, host: &mut dyn Host) {
        let Some(server) = self.there().cloned() else {
            return;
        };
        self.trouble = None;
        let (known, t) = (self.asks_with.clone(), host.strings());
        let (chosen, based) = (self.chosen, self.base.is_some());
        let words = (t, t.mr_not_read);
        let task = Task::spawn("vyron-reviews", &host.repaint(), move |_| {
            with(&server, known, words, |there| match chosen {
                Some(number) => Ok(Read::One(Box::new(there.look(number)?))),
                None => {
                    let list = there.open()?;
                    // Only what a new one is offered with.
                    let base = if based { None } else { there.base().ok() };
                    Ok(Read::List(list, base))
                }
            })
        });
        self.reading = Some(task);
    }

    /// Looks at one, or goes back to the list.
    fn choose(&mut self, host: &mut dyn Host, number: Option<u64>) {
        self.chosen = number;
        self.whole = None;
        self.file = None;
        self.writing = None;
        self.question = None;
        self.draft = None;
        self.said = None;
        self.read(host);
    }

    /// Starts a proposal of the branch checked out.
    fn start(&mut self) {
        let Some(from) = self.branch.clone() else {
            return;
        };
        self.said = None;
        self.draft = Some(Draft {
            title: self.subject.clone(),
            from,
            into: self.base.clone().unwrap_or_default(),
            ..Draft::default()
        });
    }

    /// Asks the server for what the person said, once.
    fn send(&mut self, host: &mut dyn Host, doing: Doing) {
        let before = self.server.clone();
        self.look(host);
        // Another account than the one shown: nothing is said in its name.
        if self.doing.is_some() || self.server != before {
            return;
        }
        let Some(server) = self.there().cloned() else {
            return;
        };
        let request = self.whole.as_ref().map(|whole| whole.request.clone());
        self.question = None;
        self.said = None;
        let (known, t) = (self.asks_with.clone(), host.strings());
        let words = match &doing {
            Doing::Say(_) => t.mr_not_said,
            Doing::Judge(..) => t.mr_not_judged,
            Doing::Merge(_) => t.mr_not_merged,
            Doing::Make(_) => t.mr_not_made,
        };
        let what = doing.clone();
        let task = Task::spawn("vyron-reviews-say", &host.repaint(), move |_| {
            with(&server, known, (t, words), |there| {
                let read = || request.as_ref().ok_or(Fault::NotNow);
                match &what {
                    Doing::Say(said) => {
                        let text = said.text.trim();
                        match &said.about {
                            About::All => there.comment(read()?, None, text)?,
                            About::Line(line) => there.comment(read()?, Some(line), text)?,
                            About::Talk(first) => there.answer(read()?, first, text)?,
                        }
                    }
                    Doing::Judge(verdict, text) => there.judge(read()?, *verdict, text.trim())?,
                    Doing::Merge(way) => there.merge(read()?, *way)?,
                    Doing::Make(draft) => {
                        let made = there.make(New {
                            title: draft.title.trim(),
                            body: draft.body.trim(),
                            from: &draft.from,
                            into: draft.into.trim(),
                            draft: draft.draft,
                        })?;
                        return Ok(Some(made.number));
                    }
                }
                Ok(None)
            })
        });
        self.doing = Some((doing, task));
    }

    /// Takes what came.
    fn take(&mut self, host: &mut dyn Host) {
        let t = host.strings();
        if let Some(ended) = self.reading.as_mut().and_then(Task::poll) {
            self.reading = None;
            let (asks_with, found) = lost(ended, t);
            self.asks_with = asks_with;
            match found {
                Ok(Read::List(list, base)) => {
                    self.list = Some(list);
                    self.base = base.or(self.base.take());
                }
                // Another one was chosen since.
                Ok(Read::One(whole)) if self.chosen != Some(whole.request.number) => {}
                Ok(Read::One(whole)) => {
                    let path = |w: &Whole, i: usize| w.files.get(i).map(|f| f.path.clone());
                    let before = self.whole.as_ref().zip(self.file);
                    let before = before.and_then(|(whole, i)| path(whole, i));
                    self.file = whole
                        .files
                        .iter()
                        .position(|file| Some(&file.path) == before.as_ref());
                    self.whole = Some(*whole);
                }
                Err(why) => self.trouble = Some(why),
            }
        }
        if let Some((_, task)) = &mut self.doing
            && let Some(ended) = task.poll()
        {
            let (asks_with, done) = lost(ended, t);
            self.asks_with = asks_with;
            if let Some((doing, _)) = self.doing.take() {
                self.is_done(host, doing, done);
            }
        }
    }

    /// Something was said, or refused: what was typed stays when it was.
    fn is_done(&mut self, host: &mut dyn Host, doing: Doing, done: Result<Option<u64>, Refused>) {
        let t = host.strings();
        let made = match done {
            Ok(made) => made,
            Err(why) => {
                self.said = Some(Err(why));
                return;
            }
        };
        let server = self.server.as_ref();
        let site = server.map_or("", |server| server.address.host());
        let number = made.or(self.chosen).unwrap_or(0);
        let into = self.whole.as_ref().map(|whole| whole.request.into.clone());
        let text = match &doing {
            Doing::Say(_) => fill(t.mr_said, &[&site]),
            Doing::Judge(..) => fill(t.mr_judged, &[&site]),
            Doing::Merge(_) => fill(t.mr_merged_in, &[&number, &into.unwrap_or_default()]),
            Doing::Make(_) => fill(t.mr_made, &[&number, &site]),
        };
        match doing {
            Doing::Say(said) if self.writing.as_ref() == Some(&said) => self.writing = None,
            Doing::Judge(..) => self.writing = None,
            Doing::Make(_) => {
                self.draft = None;
                self.chosen = made;
                self.whole = None;
                self.file = None;
            }
            Doing::Say(_) | Doing::Merge(_) => {}
        }
        self.list = None;
        self.said = Some(Ok(text));
        self.read(host);
    }
}

impl Tool for ReviewsState {
    fn is_open(&self) -> bool {
        self.open
    }

    fn show(&mut self, host: &mut dyn Host) {
        self.show_reviews(host);
    }

    fn leave(&mut self, _host: &mut dyn Host, _left: &std::path::Path) {
        self.forget();
    }

    fn poll(&mut self, host: &mut dyn Host) {
        self.take(host);
    }

    fn window(
        &mut self,
        host: &mut dyn Host,
        ctx: &egui::Context,
        t: &'static Strings,
        colors: &Palette,
    ) -> bool {
        page::window(self, host, ctx, t, colors)
    }
}
