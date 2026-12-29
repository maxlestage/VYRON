//! The files the project made, for the team: those of this computer go to the
//! server when the person sends them, and those of the others come on the
//! shelf of this computer when they ask for them. Nothing goes nor comes by
//! itself.

use super::trouble_text;
use crate::workflows::shelf::{Place, place, shelf, why};
use egui::{Button, RichText, Ui};
use std::io::{self, Read, Write};
use vyron_artifacts::{ArtifactId, Made, Origin, Shelf, Trouble as Unkept, Version};
use vyron_collaboration::client::{Client, Trouble};
use vyron_collaboration::wire::{Artifact, Keep, Piece};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_panel::host::Host;
use vyron_panel::look::Palette;
use vyron_panel::task::{Ended, Task, Worker};
use vyron_platform_core::WorkspaceId;

/// What is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Act {
    /// Reads them again.
    Look,
    /// Sends those of this computer.
    Send(ArtifactId),
    /// Takes those of the team.
    Take(ArtifactId),
    /// Asks whether they are to be taken away, or not any more.
    Sure(Option<ArtifactId>),
    /// Takes them away.
    Drop(ArtifactId),
    Stop,
}

/// Why it was not done.
enum Wrong {
    Server(Trouble),
    Here(Unkept),
    /// What came is not what it says, or there is no shelf.
    Odd,
}

impl From<Unkept> for Wrong {
    fn from(why: Unkept) -> Wrong {
        Wrong::Here(why)
    }
}

impl From<Trouble> for Wrong {
    fn from(why: Trouble) -> Wrong {
        Wrong::Server(why)
    }
}

/// What was read.
struct There {
    team: Vec<Artifact>,
    mine: Vec<Version>,
}

type Work = Task<(Option<Wrong>, Option<There>), String>;

/// The files, there and here.
#[derive(Default)]
pub(super) struct Files {
    /// Those of the team; none before they were read.
    pub(super) team: Option<Vec<Artifact>>,
    /// Those of this computer.
    mine: Vec<Version>,
    act: Option<(Act, Work)>,
    /// What is at work now.
    doing: String,
    said: Option<(Level, String)>,
    sure: Option<ArtifactId>,
    /// The server said that something changed.
    old: bool,
}

/// What reads a file as it goes, and stops when the person says so.
struct Going<'a, R> {
    from: R,
    worker: &'a Worker<String>,
}

impl<R: Read> Read for Going<'_, R> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        match self.worker.stopped() {
            true => Err(io::ErrorKind::ConnectionAborted.into()),
            false => self.from.read(to),
        }
    }
}

/// What is said of where the files come from: their last time, without the
/// secrets that a command may have in it, nor the names of private files.
fn told(version: &Version) -> Made {
    let mut made = version.last().clone();
    if let Some(Origin {
        commands, unsaved, ..
    }) = &mut made.origin
    {
        for ran in commands {
            ran.command = vyron_security::secrets::mask_text(&ran.command);
        }
        unsaved.retain(|name| !vyron_filesystem::is_private(name));
    }
    made
}

/// Those of the server, as this computer has them. Refused when they are not
/// what their name says.
fn version_of(one: &Artifact) -> Option<Version> {
    let piece = |file: &Piece| vyron_artifacts::Piece {
        path: file.path.clone(),
        print: file.print.clone(),
        size: file.size,
        runs: file.runs,
    };
    let made = serde_json::from_str(&one.made).unwrap_or(Made {
        at: one.at.saturating_mul(1000),
        workflow: String::new(),
        step: one.id.short(),
        origin: None,
    });
    let version = Version::told(one.files.iter().map(piece).collect(), made)?;
    (version.id == one.id).then_some(version)
}

/// Sends a version: only what the server does not have.
fn send(
    client: &Client,
    workspace: WorkspaceId,
    shelf: &Shelf,
    id: ArtifactId,
    worker: &Worker<String>,
) -> Result<(), Wrong> {
    let mut all = shelf.all().0.into_iter();
    let version = all.find(|one| one.id == id).ok_or(Unkept::NotThere)?;
    let files = version.files.iter().map(|file| Piece {
        path: file.path.clone(),
        print: file.print.clone(),
        size: file.size,
        runs: file.runs,
    });
    let keep = Keep {
        id,
        files: files.collect(),
        made: serde_json::to_string(&told(&version)).map_err(|_| Wrong::Odd)?,
    };
    let missing = client.keep(workspace, &keep)?.missing;
    if missing.is_empty() {
        return Ok(());
    }
    // One that changed on the disk is not sent to be refused at the end.
    shelf.check(&version, worker.stop_flag())?;
    let many = missing.len();
    for (at, print) in missing.iter().enumerate() {
        let both = version.files.iter().zip(&keep.files);
        let mut both = both.filter(|(_, piece)| piece.print == *print);
        let (kept, piece) = both.next().ok_or(Wrong::Odd)?;
        worker.send(format!("{} · {}/{many}", piece.path, at + 1));
        let sent = client.send_content(workspace, piece, &mut |to_server| {
            let from = shelf.opens(kept)?;
            to_server(&mut Going { from, worker })
        });
        if worker.stopped() {
            return Err(Unkept::Stopped.into());
        }
        sent?;
    }
    match client.keep(workspace, &keep)?.missing.is_empty() {
        true => Ok(()),
        false => Err(Wrong::Odd),
    }
}

/// Takes a version of the team on the shelf of this computer.
fn take(
    client: &Client,
    workspace: WorkspaceId,
    shelf: &Shelf,
    one: &Artifact,
    worker: &Worker<String>,
) -> Result<(), Wrong> {
    let version = version_of(one).ok_or(Wrong::Odd)?;
    let (many, mut at) = (one.files.len(), 0);
    let mut trouble = None;
    let mut fetch = |piece: &vyron_artifacts::Piece, to: &mut dyn Write| {
        at += 1;
        worker.send(format!("{} · {at}/{many}", piece.path));
        let piece = Piece {
            path: piece.path.clone(),
            print: piece.print.clone(),
            size: piece.size,
            runs: piece.runs,
        };
        match client.content(workspace, &piece) {
            Ok(from) => io::copy(&mut Going { from, worker }, to).map(|_| ()),
            Err(why) => {
                trouble = Some(why);
                Err(io::ErrorKind::Other.into())
            }
        }
    };
    let done = shelf.receive(version, &mut fetch, worker.stop_flag());
    if worker.stopped() {
        return Err(Unkept::Stopped.into());
    }
    match (done, trouble) {
        (Ok(_), _) => Ok(()),
        (Err(_), Some(why)) => Err(why.into()),
        (Err(why), None) => Err(why.into()),
    }
}

impl Files {
    /// The server says that they changed.
    pub(super) fn changed(&mut self) {
        self.old = true;
    }

    /// Takes what the work gave, and reads what is there when the window shows
    /// it.
    pub(super) fn follow(
        &mut self,
        host: &mut dyn Host,
        client: &Client,
        workspace: WorkspaceId,
        shown: bool,
    ) {
        if let Some((act, work)) = &mut self.act {
            if let Some(doing) = work.items().pop() {
                self.doing = doing;
            }
            let Some(ended) = work.poll() else {
                return;
            };
            let act = *act;
            self.act = None;
            self.doing.clear();
            let t = host.strings();
            let (wrong, there) = match ended {
                Ended::Done(done) => done,
                Ended::Lost => (Some(Wrong::Odd), None),
            };
            if let Some(there) = there {
                (self.team, self.mine) = (Some(there.team), there.mine);
            }
            self.said = match (wrong, act) {
                (Some(Wrong::Here(Unkept::Stopped)), _) => None,
                (Some(wrong), _) => {
                    let text = match wrong {
                        Wrong::Server(trouble) => trouble_text(trouble, client.place().host(), t),
                        Wrong::Here(trouble) => why(trouble, t),
                        Wrong::Odd => t.eq_file_odd.to_owned(),
                    };
                    Some((Level::Warn, text))
                }
                (None, Act::Send(_)) => Some((Level::Info, t.eq_sent.to_owned())),
                (None, Act::Take(_)) => Some((Level::Info, t.eq_taken.to_owned())),
                // What was said before stays under a list that is read again.
                (None, Act::Look) => self.said.take(),
                (None, _) => None,
            };
        }
        if shown && (self.team.is_none() || self.old) {
            self.old = false;
            self.team.get_or_insert_default();
            self.ask(host, client, workspace, Act::Look);
        }
    }

    pub(super) fn ask(
        &mut self,
        host: &mut dyn Host,
        client: &Client,
        workspace: WorkspaceId,
        act: Act,
    ) {
        match act {
            Act::Stop => {
                if let Some((_, work)) = &self.act {
                    work.stop();
                }
                return;
            }
            Act::Sure(id) => {
                self.sure = id;
                return;
            }
            // A reading gives its place: each work reads after it.
            _ if self.works() => return,
            // Read by itself, it takes no question away.
            Act::Look => {}
            _ => self.sure = None,
        }
        let root = host.root();
        // A project whose files nobody kept has no shelf yet: looking makes none.
        let there = host.kept_file("artifacts").is_some_and(|dir| dir.is_dir());
        let root = root.filter(|_| there || matches!(act, Act::Take(_)));
        let at: Option<Place> = root.and_then(|root| place(host, &root));
        let taken = match act {
            Act::Take(id) => self.team.iter().flatten().find(|one| one.id == id).cloned(),
            _ => None,
        };
        let client = client.clone();
        let work = Task::spawn("vyron-team-files", &host.repaint(), move |worker| {
            let shelf = at.and_then(shelf);
            let done = match (act, &shelf, &taken) {
                (Act::Send(id), Some(shelf), _) => send(&client, workspace, shelf, id, worker),
                (Act::Take(_), Some(shelf), Some(one)) => {
                    take(&client, workspace, shelf, one, worker)
                }
                (Act::Drop(id), ..) => client.drop_artifact(workspace, id).map_err(Wrong::from),
                (Act::Send(_) | Act::Take(_), ..) => Err(Wrong::Odd),
                (Act::Look | Act::Sure(_) | Act::Stop, ..) => Ok(()),
            };
            let mine = shelf.map(|shelf| shelf.all().0).unwrap_or_default();
            match client.artifacts(workspace) {
                Ok(team) => (done.err(), Some(There { team, mine })),
                Err(why) => (Some(done.err().unwrap_or(why.into())), None),
            }
        });
        self.act = Some((act, work));
    }

    pub(super) fn is_ready(&self) -> bool {
        self.team.is_some() && self.act.is_none() && !self.old
    }

    /// Whether something is at work, that is not only a reading.
    fn works(&self) -> bool {
        self.act.as_ref().is_some_and(|(act, _)| *act != Act::Look)
    }

    /// Shows them; what was clicked. `writes`: whether the person may send.
    pub(super) fn show(
        &self,
        ui: &mut Ui,
        writes: bool,
        t: &'static Strings,
        colors: &Palette,
    ) -> Option<Act> {
        let mut act = None;
        let muted = |text: &str| RichText::new(text).size(12.0).color(colors.text_muted);
        let team = self.team.as_deref().unwrap_or_default();
        if self.works() {
            ui.horizontal(|ui| {
                vyron_panel::spinner::spinner(ui);
                if ui.small_button(t.po_stop).clicked() {
                    act = Some(Act::Stop);
                }
                ui.add(egui::Label::new(muted(&self.doing)).truncate());
            });
        }
        if let Some((level, said)) = &self.said {
            let color = match level {
                Level::Info => colors.success,
                _ => colors.warning,
            };
            ui.label(RichText::new(said).size(12.5).color(color));
        }
        if team.is_empty() {
            ui.label(muted(t.eq_no_files));
        }
        let free = !self.works();
        for one in team {
            let size = one.files.iter().map(|file| file.size).sum();
            let files = fill(t.kf_files, &[&t.count(one.files.len()), &t.size(size)]);
            let step = version_of(one).map(|version| version.last().step.clone());
            let title = step.unwrap_or_else(|| one.id.short());
            ui.horizontal_wrapped(|ui| {
                let names = one.files.iter().take(12).map(|file| &*file.path);
                let names = names.collect::<Vec<_>>().join("\n");
                ui.label(RichText::new(title).strong().size(13.0))
                    .on_hover_text(names);
                let when = crate::workflows::when(one.at.saturating_mul(1000), t);
                ui.label(muted(&format!("{} · {when} · {files}", one.by)));
                if self.mine.iter().any(|mine| mine.id == one.id) {
                    ui.label(RichText::new(t.eq_have).size(12.0).color(colors.success));
                } else if ui
                    .add_enabled(free, Button::new(t.eq_take).small())
                    .on_hover_text(t.eq_take_why)
                    .clicked()
                {
                    act = Some(Act::Take(one.id));
                }
                if !writes {
                    return;
                }
                if self.sure == Some(one.id) {
                    let text = RichText::new(t.eq_drop_sure).color(colors.error);
                    if ui.add_enabled(free, Button::new(text)).clicked() {
                        act = Some(Act::Drop(one.id));
                    }
                    if ui.button(t.cancel).clicked() {
                        act = Some(Act::Sure(None));
                    }
                } else if ui.small_button(t.eq_drop).clicked() {
                    act = Some(Act::Sure(Some(one.id)));
                }
            });
        }
        let there = |mine: &&Version| !team.iter().any(|one| one.id == mine.id);
        let mine: Vec<&Version> = self.mine.iter().filter(there).take(MOST_MINE).collect();
        if !writes || mine.is_empty() || self.team.is_none() {
            return act;
        }
        ui.add_space(6.0);
        ui.label(muted(t.eq_here_only));
        for one in mine {
            ui.horizontal_wrapped(|ui| {
                let size = t.size(one.size());
                let files = fill(t.kf_files, &[&t.count(one.files.len()), &size]);
                let last = one.last();
                ui.label(RichText::new(&last.step).size(13.0));
                let when = crate::workflows::when(last.at, t);
                ui.label(muted(&format!("{when} · {files}")));
                let send = ui.add_enabled(free, Button::new(t.eq_send).small());
                if send.on_hover_text(t.eq_send_why).clicked() {
                    act = Some(Act::Send(one.id));
                }
            });
        }
        act
    }
}

/// How many versions of this computer are proposed, the last ones made.
const MOST_MINE: usize = 8;
