//! What the Work Journal writes down as the work happens: the files
//! saved, the tasks run, the minutes a document is changed.

use crate::workbench::Workbench;
use std::path::Path;
use vyron_understand::journal::{End, Event, Journal, Kind};

impl Workbench {
    /// The journal, when VYRON keeps files.
    fn journal(&self) -> Option<Journal> {
        let paths = self.paths.as_ref()?;
        Some(Journal::new(paths.state.with_file_name("journal")))
    }

    /// Writes down an event, unless the journal is paused.
    pub(crate) fn journal_record(&mut self, kind: Kind, path: Option<&Path>, text: &str) {
        if self.state.journal_paused {
            return;
        }
        let Some(journal) = self.journal() else {
            return;
        };
        let root = self.explorer.tree.as_ref().map(|t| t.root().to_path_buf());
        let (project, file) = match (path, &root) {
            (Some(p), Some(r)) if p.starts_with(r) => (
                r.to_string_lossy().into_owned(),
                p.strip_prefix(r)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .replace('\\', "/"),
            ),
            (Some(p), _) => (String::new(), p.to_string_lossy().into_owned()),
            (None, Some(r)) => (r.to_string_lossy().into_owned(), String::new()),
            (None, None) => (String::new(), String::new()),
        };
        let event = Event::now(kind, &project, &file, text);
        if let Err(e) = journal.append(&event) {
            tracing::warn!("could not write the journal: {e}");
        }
    }

    /// A task starts, in the project open. `run` tells it from its other
    /// runs, when its end will be known.
    pub(crate) fn journal_task(&mut self, title: &str, run: Option<String>) {
        let project = self.open_root().unwrap_or_default();
        self.journal_append(Event {
            run: run.unwrap_or_default(),
            ..Event::now(Kind::Task, &project.to_string_lossy(), "", title)
        });
    }

    /// A task of `project`, which may not be the one open any more, ended.
    pub(crate) fn journal_ended(&mut self, project: &Path, title: &str, run: String, end: End) {
        self.journal_append(Event {
            run,
            end: Some(end),
            ..Event::now(Kind::Ended, &project.to_string_lossy(), "", title)
        });
    }

    /// Nothing is written while the journal is paused.
    fn journal_append(&mut self, event: Event) {
        if self.state.journal_paused {
            return;
        }
        if let Some(journal) = self.journal()
            && let Err(e) = journal.append(&event)
        {
            tracing::warn!("could not write the journal: {e}");
        }
    }

    /// Each frame: writes down the minutes the document shown is changed.
    pub(crate) fn journal_tick(&mut self) {
        let Some(i) = self.active else {
            return;
        };
        let Some(doc) = self.docs.get(i) else {
            return;
        };
        let (id, version) = (doc.id, doc.buffer.version());
        let before = self.everyday.work_journal.versions.insert(id, version);
        if before.is_none_or(|v| v == version) {
            return;
        }
        let Some(path) = doc.path.clone() else {
            return;
        };
        let minute = jiff::Timestamp::now().as_second().div_euclid(60);
        if self.everyday.work_journal.last_edit == Some((id, minute)) {
            return;
        }
        self.everyday.work_journal.last_edit = Some((id, minute));
        self.journal_record(Kind::Edit, Some(&path), "");
    }
}
