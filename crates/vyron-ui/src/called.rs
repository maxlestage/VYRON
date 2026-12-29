//! The person is called back when a long work ends, or when an agent waits
//! for them, while they are in another window.
//!
//! Everywhere: the button of the window asks for attention (the task bar, the
//! Dock) and its title says why. Where the app gives a way to tell the desktop
//! ([`TellDesktop`]), a notification says it too. It only says what came and
//! the name of the project: it can be read on a locked screen, or by whoever
//! looks at the shared one. Never a command, a file, or what a model wrote.

use crate::workbench::Workbench;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::i18n::Strings;
use vyron_core::paths::name_of;
use vyron_panel::task::{Task, Worker};

/// What the desktop is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The name of the project.
    pub title: String,
    /// What came.
    pub text: String,
}

/// What tells the desktop, or takes back what it was told. It can wait for
/// it: it is called on a thread of its own, once at a time.
pub type TellDesktop = Arc<dyn Fn(Option<&Notice>) + Send + Sync>;

/// Why the person is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Why {
    Done,
    Failed,
    AgentOver,
    AgentAsks,
}

impl Why {
    fn text(self, t: &Strings) -> &'static str {
        match self {
            Why::Done => t.nt_done,
            Why::Failed => t.nt_failed,
            Why::AgentOver => t.nt_agent_over,
            Why::AgentAsks => t.nt_agent_asks,
        }
    }
}

/// The agents, as they were at the last look.
#[derive(Debug, Clone, Default, PartialEq)]
struct Agents {
    /// Those at work.
    at_work: usize,
    /// Those whose work is over.
    over: usize,
    /// Those that wait for the person.
    waiting: usize,
    /// The project of the last one that waits, and that is over.
    asks: Option<PathBuf>,
    ended: Option<PathBuf>,
}

/// What calls the person back.
#[derive(Default)]
pub(crate) struct Called {
    /// What tells the desktop, where there is one.
    pub(crate) tell: Option<TellDesktop>,
    telling: Option<Task<(), ()>>,
    /// To tell once the desktop has heard what is before.
    next: Option<Option<Notice>>,
    agents: Agents,
    /// A work ended since the last look.
    ended: Option<(PathBuf, Why)>,
    /// Why the person was called and did not come back yet.
    calling: Option<Why>,
}

impl Called {
    /// The desktop is being told.
    pub(crate) fn is_busy(&self) -> bool {
        self.telling.is_some() || self.next.is_some()
    }
}

impl Workbench {
    /// A program run for the project at `root` is over, and nobody stopped it.
    pub(crate) fn work_ended(&mut self, root: &Path, failed: bool) {
        let why = if failed { Why::Failed } else { Why::Done };
        self.app.called.ended = Some((root.to_path_buf(), why));
    }

    /// Why the person is called, for the title of the window.
    pub(crate) fn calls_for(&self) -> Option<&'static str> {
        let why = self.app.called.calling?;
        Some(why.text(self.strings()))
    }

    fn agents_now(&self) -> Agents {
        let mut now = Agents::default();
        for turn in self.ai.assistant.all_turns() {
            let own = turn
                .run
                .as_deref()
                .map(|r| (&r.root, r.running(), r.pending.is_some()));
            let other = turn
                .external
                .as_deref()
                .map(|r| (&r.request.root, r.running(), r.pending.is_some()));
            for (root, running, waits) in own.into_iter().chain(other) {
                if !running {
                    now.over += 1;
                    now.ended = Some(root.clone());
                    continue;
                }
                now.at_work += 1;
                if waits {
                    now.waiting += 1;
                    now.asks = Some(root.clone());
                }
            }
        }
        now
    }

    /// Each image, and without one: calls the person back when something
    /// came while they are elsewhere, and stops once they are there.
    pub(crate) fn called_poll(&mut self, ctx: &egui::Context) {
        let now = self.agents_now();
        let ended = self.app.called.ended.take();
        let before = std::mem::replace(&mut self.app.called.agents, now.clone());
        let away = ctx.input(|i| i.viewport().focused) == Some(false);
        if !away {
            if self.app.called.calling.take().is_some() {
                self.app.called.next = Some(None);
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                    egui::UserAttentionType::Reset,
                ));
            }
        } else if self.config.settings.comfort.call_back {
            // What waits for the person is said before what is over.
            let asks = now.asks.filter(|_| now.waiting > before.waiting);
            let over = now
                .ended
                .filter(|_| now.over > before.over && now.at_work < before.at_work);
            let came = asks
                .map(|root| (root, Why::AgentAsks))
                .or(over.map(|root| (root, Why::AgentOver)))
                .or(ended);
            if let Some((root, why)) = came {
                self.call_back(ctx, &root, why);
            }
        }
        self.tell_desktop(ctx);
    }

    fn call_back(&mut self, ctx: &egui::Context, root: &Path, why: Why) {
        // An agent that waits is not hidden by a work that ends after.
        let still = self.app.called.calling == Some(Why::AgentAsks)
            && self.app.called.agents.waiting > 0
            && why < Why::AgentAsks;
        if still {
            return;
        }
        self.app.called.calling = Some(why);
        self.app.called.next = Some(Some(Notice {
            title: name_of(root),
            text: why.text(self.strings()).to_owned(),
        }));
        let how = match why {
            Why::AgentAsks => egui::UserAttentionType::Critical,
            _ => egui::UserAttentionType::Informational,
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(how));
    }

    /// One thing at a time, in order: what is taken back was told before.
    fn tell_desktop(&mut self, ctx: &egui::Context) {
        let called = &mut self.app.called;
        let Some(tell) = called.tell.clone() else {
            called.next = None;
            return;
        };
        if called.telling.as_mut().is_some_and(|t| t.poll().is_some()) {
            called.telling = None;
        }
        if called.telling.is_some() {
            return;
        }
        if let Some(notice) = called.next.take() {
            let task = Task::spawn("vyron-notice", &self.repaint, move |_: &Worker<()>| {
                tell(notice.as_ref());
            });
            self.app.called.telling = Some(task);
            ctx.request_repaint();
        }
    }
}
