//! The journal of what the AI did, and of what the person answered: who
//! writes in it, and what is told when it cannot be written.

use crate::workbench::Workbench;
use std::path::{Path, PathBuf};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_journal::{Scribe, Told, Trouble, What, Who, Writer};
use vyron_platform_core::TaskId;

/// The journal, as this window writes it.
#[derive(Default)]
pub(crate) struct AiJournal {
    /// It starts with the first line.
    writer: Option<Writer>,
}

impl Workbench {
    /// Where the journal is, when VYRON keeps files.
    pub(crate) fn ai_journal_folder(&self) -> Option<PathBuf> {
        Some(self.paths.as_ref()?.ai_journal.clone())
    }

    /// What writes the lines of a task that starts now, in this project: they
    /// all have the same number. It writes nothing when VYRON keeps no file.
    pub(crate) fn ai_scribe(&mut self, project: Option<&Path>, agent: Who) -> Scribe {
        let Some(folder) = self.ai_journal_folder() else {
            return Scribe::nowhere();
        };
        if self.ai.journal.writer.is_none() {
            match Writer::start(folder) {
                Ok(writer) => self.ai.journal.writer = Some(writer),
                Err(e) => tracing::warn!("no journal of the AI: {e}"),
            }
        }
        let Some(writer) = &self.ai.journal.writer else {
            return Scribe::nowhere();
        };
        let number = TaskId::random().map(|id| id.to_string());
        let scribe = writer.scribe().of(number.unwrap_or_default(), agent);
        let Some(project) = project else {
            return scribe;
        };
        // Not waited for: the folder is written in any case.
        let known = self.identity_of(project).now().flatten();
        let id = known.map(|p| p.id.to_string()).unwrap_or_default();
        scribe.at(project.to_string_lossy(), id)
    }

    /// The model asked, as the journal names it.
    pub(crate) fn ai_journal_model(&self, provider: &vyron_ai::Provider) -> String {
        let name = crate::ai::provider_name(provider.entry, self.strings());
        match provider.model.as_str() {
            "" => name,
            model => format!("{name} · {model}"),
        }
    }

    /// Tells the person what came of writing the journal.
    pub(crate) fn ai_journal_poll(&mut self) {
        let told = self.ai.journal.writer.as_ref().and_then(Writer::told);
        let t = self.strings();
        match told {
            Some(Told::Aside(file)) => {
                let shown = vyron_core::paths::readable(&file);
                self.say(Level::Warn, fill(t.aj_damaged, &[&shown]));
            }
            Some(Told::Trouble(Trouble::Newer)) => {
                self.say(Level::Warn, t.aj_newer.to_owned());
            }
            Some(Told::Trouble(why)) => {
                self.say(Level::Warn, fill(t.aj_not_written, &[&why]));
            }
            None => {}
        }
    }

    /// The window closes: what is left is written.
    pub(crate) fn ai_journal_settle(&self, most: std::time::Duration) {
        if let Some(writer) = &self.ai.journal.writer
            && !writer.settle(most)
        {
            tracing::warn!("the last lines of the journal of the AI are not written");
        }
    }
}

/// Writes that a task was given: what is asked, and to which model.
pub(crate) fn given(scribe: &Scribe, request: &str, model: &str) {
    scribe.person(What::Asked, model, request);
}
