//! The window while nobody sees it: minimized, or behind another one.
//!
//! Nothing is drawn then, and [`Workbench::ui`] is not called: the integration
//! only calls [`Workbench::logic`]. What must go on without being seen is done
//! there: the work at its end is taken, what is not saved is kept aside, and a
//! window asked to close (from the task bar, the Dock) asks its questions
//! first, as when it is in view.

use crate::workbench::Workbench;
use std::time::Instant;

/// When the window was last drawn, and whether it is in view since.
#[derive(Default)]
pub(crate) struct Drawn {
    /// The time of its last image, for egui and for the computer.
    last: Option<(f64, Instant)>,
    /// It was not drawn the last time something was to be done.
    unseen: bool,
}

impl Workbench {
    /// An image starts: the window is in view.
    pub(crate) fn drawn(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.app.drawn = Drawn {
            last: Some((now, Instant::now())),
            unseen: false,
        };
    }

    /// The time, as egui counts it. Its own stops while nothing is drawn.
    pub(crate) fn time(&self, ctx: &egui::Context) -> f64 {
        let drawn = &self.app.drawn;
        match drawn.last {
            Some((time, at)) if drawn.unseen => time + at.elapsed().as_secs_f64(),
            _ => ctx.input(|i| i.time),
        }
    }

    /// Called before each image, and alone while the window is not in view:
    /// what must be done without an image is done then.
    pub fn logic(&mut self, ctx: &egui::Context) {
        let (now, visible) = ctx.input(|i| (i.time, i.viewport().visible()));
        // An image has a time of its own. Not every system tells that the
        // window is hidden.
        let again = self.app.drawn.last.is_some_and(|(time, _)| time == now);
        if !again && visible != Some(false) {
            return;
        }
        self.app.drawn.unseen = true;
        let _ = self.repaint.set(ctx.clone());
        self.poll();
        self.updates_poll();
        self.nvim_poll();
        self.terminal_poll(ctx);
        self.called_poll(ctx);
        self.afar_poll(ctx);
        self.lsp_tick(ctx);
        let question = self.app.confirm.is_some();
        let asked = self.close_asked(ctx);
        for command in std::mem::take(&mut self.queue) {
            self.run(command);
        }
        self.markdown_links_poll();
        self.tell_brought();
        self.auto_save(ctx);
        self.keep_unsaved_tick(ctx);
        self.ruff_poll();
        self.lsp_format_timeouts(ctx);
        self.json_poll();
        self.update_title(ctx);
        self.close_window(ctx);
        let asks = !question && self.app.confirm.is_some();
        if asks || asked && !self.app.closing {
            // It asks, or says why it stays: nobody would see it.
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }
}
