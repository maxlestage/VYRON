//! What extensions do by themselves: the commands that say `on = ["open"]`
//! or `on = ["save"]` are run on the document the person opened or saved.
//!
//! The document is not held meanwhile: it can be typed in, saved and closed,
//! and an answer that comes for another text than the one it was given is
//! dropped. What an extension changes when a file is saved is saved too, and
//! that saving is told to nobody: none runs for what one of them wrote.

use super::reason;
use crate::workbench::Workbench;
use std::path::Path;
use std::time::Instant;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_extensions::{Moment, Reply, RunError};
use vyron_panel::task::Ended;
use vyron_panels::extensions::alone::{Call, Now, edits};
use vyron_panels::extensions::{MOST_TEXT, Running};

impl Workbench {
    /// The person opened or saved a file: the commands that want to know of
    /// it will run.
    pub(crate) fn extensions_told(&mut self, moment: Moment, file: &Path) {
        // Nobody asks for them: neither in a folder that is not trusted, nor
        // on a file that keeps secrets.
        let private = crate::ai_private::is_private(file);
        if !crate::rule::may_look_alone(!self.is_restricted(), private) {
            return;
        }
        let Some(doc) = self.docs.iter().find(|d| d.is_file(file)) else {
            return;
        };
        let document = doc.id;
        let language = doc.language.name().to_lowercase();
        let Some(library) = &self.app.extensions.library else {
            return;
        };
        let calls: Vec<Call> = (library.list.iter())
            .filter(|e| e.enabled && !e.modified)
            .flat_map(|e| {
                e.manifest.alone(moment, &language).map(|c| Call {
                    extension: e.manifest.id.clone(),
                    command: c.id.clone(),
                    document,
                    moment,
                })
            })
            .collect();
        for call in calls {
            self.app.extensions.alone.ask(call);
        }
    }

    /// Takes the answer of the command that runs by itself, if it came, and
    /// starts the next one.
    pub(super) fn extensions_alone(&mut self) {
        if let Some(now) = &mut self.app.extensions.alone.now {
            let (result, logs) = match now.running.answer.poll() {
                Some(Ended::Done(answer)) => answer,
                None => return,
                Some(Ended::Lost) => (Err(RunError::Crashed("panic".into())), Vec::new()),
            };
            if let Some(now) = self.app.extensions.alone.now.take() {
                self.extension_ended(&now.running, logs);
                match result {
                    Ok(reply) => self.did_alone(&now, reply),
                    Err(e) => self.failed_alone(&now, &e),
                }
            }
        }
        while let Some(call) = self.app.extensions.alone.take_next() {
            self.start_alone(&call);
        }
    }

    /// Starts a command on the whole of its document, unless it was closed,
    /// or its extension turned off, since.
    fn start_alone(&mut self, call: &Call) {
        let Some(doc) = self.docs.iter().find(|d| d.id == call.document) else {
            return;
        };
        let whole = 0..doc.buffer.rope().len_chars();
        if whole.end > MOST_TEXT {
            return;
        }
        let target = (doc.id, doc.buffer.version(), whole.clone());
        let saved = !doc.is_dirty();
        let request = self.extension_request(&call.command, Some((doc, whole)));
        let Some((name, answer)) =
            self.start_extension(&call.extension, request, Some(call.moment))
        else {
            return;
        };
        self.app.extensions.alone.now = Some(Now {
            running: Running {
                id: call.extension.clone(),
                command: call.command.clone(),
                name,
                target: Some(target),
                from_panel: false,
                again: false,
                root: self.root_open(),
                since: Instant::now(),
                answer,
            },
            moment: call.moment,
            saved,
        });
    }

    /// Does what a command that ran by itself answered.
    fn did_alone(&mut self, now: &Now, reply: Reply) {
        self.app.extensions.alone.did(&now.running.id);
        if let Some(panel) = reply.panel {
            self.show_extension_panel(&now.running, panel, false);
        }
        // Before the text changes: its lines are those of the text it read.
        self.show_found(&now.running, &reply.problems);
        if let Some(new) = reply.replace_selection {
            self.changed_alone(now, &new);
        }
        self.say_found(&now.running.name, &reply.problems);
        if let Some(message) = reply.notify {
            self.say(Level::Info, format!("{} · {message}", now.running.name));
        }
    }

    /// Puts the text a command answered in its document, if it is still the
    /// one it was given; saved if it was, when that is why it ran.
    fn changed_alone(&mut self, now: &Now, new: &str) {
        let Some((id, version, _)) = now.running.target else {
            return;
        };
        let Some(i) = self.index_of(id) else {
            return;
        };
        let buffer = &mut self.docs[i].buffer;
        if buffer.version() != version || buffer.is_read_only() {
            return;
        }
        let edits = edits(&buffer.text(), new);
        if edits.is_empty() {
            return;
        }
        buffer.apply_edits(&edits);
        if now.moment == Moment::Save && now.saved && self.write(i, false) {
            self.app.extensions.alone.saving.insert(id);
        }
    }

    /// Says why a command that ran by itself failed, and whether its
    /// extension is put aside for it.
    fn failed_alone(&mut self, now: &Now, error: &RunError) {
        let t = self.strings();
        let why = reason(error, t);
        let Running { id, name, .. } = &now.running;
        let aside = self.app.extensions.alone.failed(id, error, &why);
        let text = if aside {
            fill(t.ext_put_aside, &[name, &why])
        } else {
            fill(t.ext_run_error, &[name, &why])
        };
        self.say(Level::Warn, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Options;
    use std::path::PathBuf;
    use std::time::Duration;
    use vyron_extensions::{Package, Sandbox};
    use vyron_settings::Paths;

    /// What it answers is what it is given, in capitals, and it says that it
    /// ran in its log.
    const LOUD: &str = r#"
fn run(cx)
  print("{cx.command} {cx.path}")
  upper(cx.selection)
end
"#;

    struct Place(PathBuf);

    impl Place {
        /// A project with `a.py` and `.env`, and an extension that writes in
        /// capitals what is opened or saved.
        fn new(name: &str, program: &str) -> Place {
            let name = format!("vyron-alone-{name}-{}", std::process::id());
            let place = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&place);
            std::fs::create_dir_all(place.join("shop")).unwrap();
            std::fs::create_dir_all(place.join("loud")).unwrap();
            let place = Place(place.canonicalize().unwrap());
            std::fs::write(place.0.join("shop/a.py"), "one\n").unwrap();
            std::fs::write(place.0.join("shop/.env"), "key\n").unwrap();
            let manifest = "id = \"nora.loud\"\nname = \"Loud\"\nversion = \"1.0.0\"\n\
                 api = \"1.3\"\nmain = \"main.ry\"\n\
                 permissions = [\"editor.read\", \"editor.write\", \"on.open\", \"on.save\"]\n\n\
                 [[commands]]\nid = \"opened\"\ntitle = \"Opened\"\non = [\"open\"]\n\
                 languages = [\"rust\"]\n\n\
                 [[commands]]\nid = \"saved\"\ntitle = \"Saved\"\non = [\"save\"]\n";
            std::fs::write(place.0.join("loud/extension.toml"), manifest).unwrap();
            std::fs::write(place.0.join("loud/main.ry"), program).unwrap();
            place
        }

        /// The project open, the extension installed.
        fn window(&self) -> Workbench {
            let data = self.0.join("data");
            let mut wb = Workbench::new(Options {
                paths: Some(Paths::under(&data, &data)),
                folder: Some(self.0.join("shop")),
                ..Options::default()
            });
            wb.wait_until_idle();
            let loud = Package::from_folder(&Sandbox::new(), &self.0.join("loud")).unwrap();
            wb.install_extension(&loud);
            wb
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn log(wb: &Workbench) -> Vec<String> {
        let kept = wb.app.extensions.logs.get("nora.loud");
        kept.into_iter().flatten().cloned().collect()
    }

    /// Until a command runs by itself.
    fn until_it_runs(wb: &mut Workbench) {
        let start = Instant::now();
        while wb.app.extensions.alone.now.is_none() {
            assert!(start.elapsed() < Duration::from_secs(20), "nothing runs");
            wb.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Until the files are read and written, and nothing runs by itself.
    fn settle(wb: &mut Workbench) {
        let start = Instant::now();
        loop {
            wb.wait_until_idle();
            wb.poll();
            if !wb.app.extensions.alone.is_busy() && !wb.files_busy() {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(30), "it never ends");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn what_it_changes_is_saved_once_and_undone_as_one() {
        let place = Place::new("saved", LOUD);
        let a = place.0.join("shop/a.py");
        let mut wb = place.window();
        wb.open_path(a.clone());
        settle(&mut wb);
        // Its command for the files opened is for another language.
        assert!(log(&wb).is_empty());
        wb.docs[0].buffer.set_caret(3, false);
        wb.docs[0].buffer.insert("!");
        assert!(wb.save(0));
        settle(&mut wb);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "ONE!\n");
        assert!(!wb.docs[0].is_dirty());
        assert_eq!(wb.docs[0].buffer.selection().head, 4);
        // Its own change did not run it again.
        assert_eq!(log(&wb), ["saved a.py"]);
        // Its card says that nobody asked for it.
        let used = |permission| {
            let library = wb.app.extensions.library.as_ref().unwrap();
            let used = library.get("nora.loud").unwrap().used.of(permission);
            used.map(|used| (used.times, used.last.clone()))
        };
        let once = Some((1, "a.py".to_owned()));
        assert_eq!(used(vyron_extensions::Permission::OnSave), once);
        assert_eq!(used(vyron_extensions::Permission::OnOpen), None);
        wb.docs[0].buffer.undo();
        assert_eq!(wb.docs[0].buffer.text(), "one!\n");

        // Saved by VYRON, and not by the person: it is not told.
        wb.guard.auto_save.quiet.insert(wb.docs[0].id);
        assert!(wb.write(0, true));
        settle(&mut wb);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "one!\n");
        assert_eq!(log(&wb).len(), 1);
    }

    #[test]
    fn what_was_typed_meanwhile_is_never_lost() {
        let place = Place::new("typed", LOUD);
        let a = place.0.join("shop/a.py");
        let mut wb = place.window();
        wb.open_path(a.clone());
        settle(&mut wb);
        assert!(wb.save(0));
        until_it_runs(&mut wb);
        wb.docs[0].buffer.insert("more ");
        settle(&mut wb);
        assert_eq!(log(&wb).len(), 1);
        assert_eq!(wb.docs[0].buffer.text(), "more one\n");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "one\n");
    }

    #[test]
    fn it_sees_neither_a_private_file_nor_a_folder_that_is_not_trusted() {
        let place = Place::new("private", LOUD);
        let mut wb = place.window();
        for name in [".env", "a.py"] {
            wb.app.restricted = name == "a.py";
            wb.open_path(place.0.join("shop").join(name));
            settle(&mut wb);
            let i = wb.active.unwrap();
            assert!(wb.save(i));
            settle(&mut wb);
        }
        assert!(log(&wb).is_empty());
        assert_eq!(wb.docs[0].buffer.text(), "key\n");
    }

    #[test]
    fn one_that_never_ends_is_put_aside_and_the_file_is_saved_all_the_same() {
        let endless = "fn run(cx)\n  n = 0\n  while true do\n    n = n + 1\n  end\nend\n";
        let place = Place::new("endless", endless);
        let a = place.0.join("shop/a.py");
        let mut wb = place.window();
        wb.open_path(a.clone());
        settle(&mut wb);
        wb.docs[0].buffer.insert("now ");
        assert!(wb.save(0));
        until_it_runs(&mut wb);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "now one\n");
        settle(&mut wb);
        let aside = |wb: &Workbench| {
            let why = wb.app.extensions.alone.aside("nora.loud");
            why.map(str::to_owned)
        };
        assert!(aside(&wb).is_some());
        let said = wb.message().unwrap().text.clone();
        assert!(said.contains("will no longer run by itself"), "{said}");
        // The next saving does not start it; it is taken back in its card.
        assert!(wb.save(0));
        settle(&mut wb);
        assert_eq!(wb.message().unwrap().text, "a.py saved.");
        wb.app.extensions.alone.resume("nora.loud");
        assert_eq!(aside(&wb), None);
    }
}
