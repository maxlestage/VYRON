//! What the servers change in the files of the project: the open documents at
//! once, the others on a thread, one work after another; then they are told,
//! and what was done is said.

use super::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, Instant};
use vyron_core::paths::{name_of, real};
use vyron_filesystem::stamp::Stamp;
use vyron_filesystem::{By, Changes, Door, LineEnding};
use vyron_panel::host::Host;
use vyron_panel::task::Ended;

/// The server something is for: one started since then is not it.
pub(super) struct Asker {
    server: usize,
    root: PathBuf,
}

/// What is done once the changes are written.
pub(super) enum Then {
    /// A symbol was renamed.
    Renamed,
    /// An action was chosen, by its title: its command, for its server.
    Act(String, Asker, Option<(String, Value)>),
    /// The server asked for them itself: the request it has the answer of.
    Answer(Asker, Value),
    /// The file they are for is renamed, from this path to that one.
    RenameFile(PathBuf, PathBuf),
}

/// The changes of a file that is not open.
struct Edits {
    path: PathBuf,
    list: Vec<TextEdit>,
    enc: Encoding,
    /// What the disk said of it when they came: their places are those of the
    /// text it had.
    seen: Option<Stamp>,
}

/// Changes on their way to the disk.
pub(crate) struct Writing {
    /// The project open when they came.
    project: Option<PathBuf>,
    /// The files to write, by the folder of their project, with the door they
    /// go through.
    files: BTreeMap<PathBuf, (Door, Vec<Edits>)>,
    /// The files as the works before left them: these come after.
    ours: HashMap<PathBuf, Stamp>,
    done: Done,
    then: Then,
    /// The thread, and the folders it writes in; none while the works before
    /// go on.
    job: Option<(Task<Done>, Vec<PathBuf>)>,
}

/// What became of the changes.
#[derive(Default)]
struct Done {
    /// How many were made.
    changes: usize,
    /// The files that have them, open or not: one can be named twice.
    names: BTreeSet<PathBuf>,
    /// The files left as they were, and why.
    left: Vec<String>,
    /// Those the disk refused, and why.
    failed: Vec<(PathBuf, String)>,
    /// What was written on the disk.
    told: Vec<Changes>,
    /// What the disk said of each file once it was written, by the works
    /// before too.
    ours: HashMap<PathBuf, Stamp>,
}

impl Done {
    fn note(&mut self, path: PathBuf, changes: usize) {
        self.changes += changes;
        self.names.insert(path);
    }

    /// What was changed, in words: those for one file, or for more. None for
    /// nothing.
    fn said(
        &self,
        one: impl FnOnce(usize) -> String,
        more: impl FnOnce(usize, usize) -> String,
    ) -> Option<String> {
        match self.names.len() {
            0 => None,
            1 => Some(one(self.changes)),
            files => Some(more(self.changes, files)),
        }
    }
}

/// Writes the files of each folder; `ours` as in [`Writing::ours`].
fn write_all(files: BTreeMap<PathBuf, (Door, Vec<Edits>)>, ours: HashMap<PathBuf, Stamp>) -> Done {
    let mut done = Done {
        ours,
        ..Done::default()
    };
    for (mut door, list) in files.into_values() {
        for edits in list {
            match write(&mut door, &edits, &mut done.ours) {
                Ok(()) => done.note(edits.path, edits.list.len()),
                Err(why) => done.failed.push((edits.path, why)),
            }
        }
        done.told.push(door.close());
    }
    done
}

/// Changes a file: each line keeps its ending, and the file its encoding. One
/// that somebody else wrote since the changes came is left alone: they would
/// go in the wrong places.
fn write(door: &mut Door, edits: &Edits, ours: &mut HashMap<PathBuf, Stamp>) -> Result<(), String> {
    let read = vyron_filesystem::io::read_as_is(&edits.path, u64::MAX)?;
    // Looked at after it was read: what is written just now is seen too.
    let now = Stamp::of(&edits.path);
    let ours_still = now.is_some() && now.as_ref() == ours.get(&edits.path);
    if now != edits.seen && !ours_still {
        return Err("it changed in the meantime".to_owned());
    }
    let mut list = edits.list.clone();
    if read.line_ending == LineEnding::Crlf {
        for edit in &mut list {
            edit.text = edit.text.replace("\r\n", "\n").replace('\n', "\r\n");
        }
    }
    let new = apply_to_text(&read.text, &list, edits.enc);
    door.save(&edits.path, &new, read.encoding, LineEnding::Lf)
        .map_err(|e| e.to_string())?;
    if let Some(stamp) = door.stamp() {
        ours.insert(edits.path.clone(), stamp);
    }
    Ok(())
}

impl Workbench {
    /// The server at this place, to be found again later.
    pub(super) fn lsp_asker(&self, server: usize) -> Asker {
        let root = self.language.lsp.servers[server].root.clone();
        Asker { server, root }
    }

    /// Its place, if it is still there.
    fn lsp_place(&self, asker: &Asker) -> Option<usize> {
        let there = self.language.lsp.servers.get(asker.server)?;
        (there.root == asker.root).then_some(asker.server)
    }

    /// Makes the changes the servers asked for, each with how it counts the
    /// columns, then does `then`. The documents open change at once; the
    /// files on a thread, since there can be thousands.
    pub(super) fn lsp_change(&mut self, edits: &[(Encoding, WorkspaceEdits)], then: Then) {
        let mut writing = Writing {
            project: self.open_root(),
            files: BTreeMap::new(),
            ours: HashMap::new(),
            done: Done::default(),
            then,
            job: None,
        };
        let all = edits
            .iter()
            .flat_map(|(enc, files)| files.iter().map(move |file| (*enc, file)));
        for (enc, (path, list)) in all.filter(|(_, (_, list))| !list.is_empty()) {
            let path = std::fs::canonicalize(path).unwrap_or(path.clone());
            if let Err(why) = self.lsp_change_file(&mut writing, path, list, enc) {
                writing.done.left.push(why);
            }
        }
        self.language.writings.push_back(writing);
        // Without a file to write, it is over at once.
        self.lsp_written();
    }

    /// Changes a document, or leaves its file to `writing`; else why not.
    fn lsp_change_file(
        &mut self,
        writing: &mut Writing,
        path: PathBuf,
        list: &[TextEdit],
        enc: Encoding,
    ) -> Result<(), String> {
        let t = self.strings();
        if let Some(doc) = self.docs.iter_mut().find(|d| d.is_file(&path)) {
            if doc.buffer.is_read_only() {
                return Err(fill(t.read_only_refused, &[&doc.title()]));
            }
            let e = doc_edits(doc, list, enc);
            doc.buffer.apply_edits(&e);
            writing.done.note(path, list.len());
            return Ok(());
        }
        // Not on this computer, it can be only online.
        let missing = path.symlink_metadata().is_err();
        if let Some(why) = missing.then(|| self.online_taken(&path)).flatten() {
            return Err(why);
        }
        let root = self
            .tool_root(&path)
            .map_err(|why| self.not_written(&path, &why))?;
        let edits = Edits {
            seen: Stamp::of(&path),
            path,
            list: list.to_vec(),
            enc,
        };
        let (_, files) = writing.files.entry(root).or_insert_with_key(|root| {
            let door = self.door(root).in_batch();
            (door, Vec::new())
        });
        files.push(edits);
        Ok(())
    }

    /// Ends the works that are written, and starts the next one: never two at
    /// once, they can be about the same files.
    pub(crate) fn lsp_written(&mut self) {
        while let Some(writing) = self.language.writings.front() {
            // Saved since the servers answered, its file is renamed after.
            if let Then::RenameFile(from, _) = &writing.then
                && self.being_saved(from).is_some()
            {
                return;
            }
            let Some(writing) = self.language.writings.front_mut() else {
                return;
            };
            let ended = match &mut writing.job {
                Some((job, _)) => job.poll(),
                None if writing.files.is_empty() => Some(Ended::Done(Done::default())),
                None => {
                    let files = std::mem::take(&mut writing.files);
                    let folders = files.keys().cloned().collect();
                    let ours = std::mem::take(&mut writing.ours);
                    let work = move |_: &task::Worker<()>| write_all(files, ours);
                    let job = Task::spawn("vyron-lsp-writes", &self.repaint, work);
                    writing.job = Some((job, folders));
                    None
                }
            };
            let Some(ended) = ended else { return };
            if let Some(writing) = self.language.writings.pop_front() {
                self.lsp_finish_writing(writing, ended);
            }
        }
    }

    /// The files are written: they are told, and what waited for them is done.
    fn lsp_finish_writing(&mut self, writing: Writing, ended: Ended<Done>) {
        let t = self.strings();
        let mut done = writing.done;
        let mut lost = None;
        match ended {
            Ended::Done(on_disk) => {
                done.changes += on_disk.changes;
                done.names.extend(on_disk.names);
                let failed = on_disk.failed.iter();
                done.left
                    .extend(failed.map(|(path, why)| self.not_written(path, why)));
                done.told = on_disk.told;
                for next in &mut self.language.writings {
                    next.ours.extend(on_disk.ours.clone());
                }
            }
            // Nobody knows which it wrote before it stopped.
            Ended::Lost => {
                let folders = writing.job.into_iter().flat_map(|(_, folders)| folders);
                let anything = folders.map(|folder| Changes::anything_in(By::Tool, real(&folder)));
                done.told = anything.collect();
                let name = writing.project.as_deref().map(name_of).unwrap_or_default();
                lost = Some(fill(t.task_lost, &[&name]));
            }
        }
        let told = std::mem::take(&mut done.told);
        if let Some(text) = lost {
            self.all_changed(told);
            self.say(Level::Error, text.clone());
            if let Then::Answer(asker, id) = writing.then {
                self.lsp_answer_applied(&asker, id, &[text]);
            }
            return;
        }
        let project = writing.project.as_deref();
        match writing.then {
            Then::Renamed => {
                self.all_changed(told);
                let text = done.said(
                    |changes| fill(t.lsp_renamed_one, &[&changes]),
                    |changes, files| fill(t.lsp_renamed, &[&changes, &files]),
                );
                self.lsp_say_written(project, text, &done.left);
            }
            Then::Act(title, asker, command) => {
                self.all_changed(told);
                // Nothing could be changed: it is not done.
                let acted = !done.names.is_empty() || done.left.is_empty();
                let text = acted.then(|| fill(t.action_done, &[&title]));
                self.lsp_say_written(project, text, &done.left);
                if let (Some(s), Some((command, arguments))) = (self.lsp_place(&asker), command) {
                    self.lsp_run_command(s, &command, &arguments);
                }
            }
            Then::Answer(asker, id) => {
                self.all_changed(told);
                self.lsp_say_written(project, None, &done.left);
                self.lsp_answer_applied(&asker, id, &done.left);
            }
            Then::RenameFile(from, to) => {
                // Told with the file renamed, as one thing the person did.
                let mut told = told;
                for changes in &mut told {
                    changes.by = By::Person;
                }
                if self.rename_and_tell(&from, &to, writing.project.clone(), told) {
                    let name = name_of(&to);
                    let text = done.said(
                        |changes| fill(t.lsp_file_renamed_one, &[&name, &changes]),
                        |changes, files| fill(t.lsp_file_renamed, &[&name, &changes, &files]),
                    );
                    self.lsp_say_written(project, text, &done.left);
                }
            }
        }
    }

    /// Says it in one sentence, with the name of the project if it was left.
    fn lsp_say_written(
        &mut self,
        project: Option<&Path>,
        written: Option<String>,
        left: &[String],
    ) {
        let said = vyron_tools::written_and_left(self.strings(), written, left);
        if let Some((level, text)) = said {
            let text = match project {
                Some(root) => self.of_project(root, text),
                None => text,
            };
            self.say(level, text);
        }
    }

    /// Tells a server whether the changes it asked for were made.
    fn lsp_answer_applied(&self, asker: &Asker, id: Value, left: &[String]) {
        let place = self.lsp_place(asker);
        let client = place.and_then(|s| self.language.lsp.servers[s].client.as_ref());
        if let Some(client) = client {
            let answer = match left {
                [] => json!({ "applied": true }),
                left => json!({ "applied": false, "failureReason": left.join(" ") }),
            };
            client.respond(id, answer);
        }
    }

    /// The folders that the works not over write in, or rename a file of.
    pub(crate) fn lsp_folders_written(&self) -> Vec<PathBuf> {
        let writings = self.language.writings.iter().flat_map(|writing| {
            let under_way = writing.job.iter().flat_map(|(_, folders)| folders);
            let renamed = match &writing.then {
                Then::RenameFile(_, to) => to.parent().map(Path::to_path_buf),
                _ => None,
            };
            let folders = writing.files.keys().chain(under_way);
            folders.cloned().chain(renamed)
        });
        writings.map(|folder| real(&folder)).collect()
    }

    /// Before the program closes: what was started ends, or half of a name
    /// would be the new one.
    pub(crate) fn lsp_finish_writings(&mut self, within: Duration) {
        let start = Instant::now();
        while !self.language.writings.is_empty() && start.elapsed() < within {
            self.lsp_written();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project of these files, open in a window that keeps its own beside
    /// it, with the local history.
    fn shop(name: &str, files: &[(String, &str)]) -> (PathBuf, Workbench) {
        let place =
            std::env::temp_dir().join(format!("vyron-writes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(place.join("shop")).unwrap();
        let shop = place.join("shop").canonicalize().unwrap();
        for (name, text) in files {
            std::fs::write(shop.join(name), text).unwrap();
        }
        let data = place.join("data");
        let mut wb = Workbench::new(crate::Options {
            paths: Some(vyron_settings::Paths::under(&data, &data)),
            folder: Some(shop.clone()),
            trust_folders: true,
            ..Default::default()
        });
        wb.wait_until_idle();
        (shop, wb)
    }

    /// The first characters of the first line, in place of so many.
    fn put(old: usize, text: &str) -> Vec<TextEdit> {
        let at = |character| Position { line: 0, character };
        let range = proto::Range {
            start: at(0),
            end: at(old),
        };
        let text = text.to_owned();
        vec![TextEdit { range, text }]
    }

    /// Waits for the works to end, `count` of them told.
    fn end(wb: &mut Workbench, count: usize) -> Vec<Arc<Changes>> {
        let start = Instant::now();
        while !wb.language.writings.is_empty() {
            assert!(start.elapsed().as_secs() < 60, "for ever");
            wb.lsp_written();
            std::thread::sleep(Duration::from_millis(2));
        }
        let told = wb.files_told();
        assert_eq!(told.len(), count);
        told
    }

    /// The window goes on while hundreds of files are written, and what comes
    /// meanwhile about the same ones waits for them.
    #[test]
    fn the_window_is_free_while_many_files_are_written() {
        let names: Vec<String> = (0..300).map(|i| format!("{i:03}.rs")).collect();
        let mut files: Vec<(String, &str)> = names.iter().map(|n| (n.clone(), "one\n")).collect();
        files.push(("menu.rs".into(), "menu\n"));
        let (shop, mut wb) = shop("many", &files);
        let edits = |old, new: &str| -> [(Encoding, WorkspaceEdits); 1] {
            let list = names.iter().map(|n| (shop.join(n), put(old, new)));
            [(Encoding::Utf16, list.collect())]
        };
        wb.lsp_change(&edits(3, "three"), Then::Renamed);
        wb.lsp_change(&edits(5, "two"), Then::Renamed);
        let moved = Then::RenameFile(shop.join("menu.rs"), shop.join("card.rs"));
        wb.lsp_change(&[], moved);
        // Each comes back before its end is known, and says nothing yet.
        assert!(wb.is_busy() && wb.files_told().is_empty());
        assert!(shop.join("menu.rs").exists());
        let told = end(&mut wb, 3);
        let counts: Vec<usize> = told.iter().map(|changes| changes.files.len()).collect();
        assert_eq!(counts, [300, 300, 1]);
        assert_eq!((told[0].by, told[2].by), (By::Tool, By::Person));
        for name in &names {
            assert_eq!(std::fs::read_to_string(shop.join(name)).unwrap(), "two\n");
        }
        assert!(shop.join("card.rs").exists() && !shop.join("menu.rs").exists());
        let _ = std::fs::remove_dir_all(shop.parent().unwrap());
    }

    /// The project is left meanwhile: everything is written, and what is said
    /// has its name. The files that may hold secrets keep no version.
    #[test]
    fn a_project_left_meanwhile_is_told_whole() {
        let secret = [".env", "prod.env", ".envrc", "id_rsa"];
        let mut files: Vec<(String, &str)> = secret.map(|n| (n.into(), "CITY=Lyon\n")).into();
        files.push(("a.rs".into(), "one\r\nend\r\n"));
        let (shop, mut wb) = shop("left", &files);
        let list = files
            .iter()
            .map(|(n, _)| (shop.join(n), put(3, "two\nTWN")));
        let gone = (shop.join("gone.rs"), put(1, "x"));
        let edits: WorkspaceEdits = list.chain([gone]).collect();
        wb.lsp_change(&[(Encoding::Utf16, edits)], Then::Renamed);
        let other = shop.with_file_name("other");
        std::fs::create_dir(&other).unwrap();
        wb.open_folder(other.canonicalize().unwrap());
        let told = end(&mut wb, 1);
        assert_eq!(told[0].files.len(), 5);
        let said = wb.message().unwrap().text.clone();
        let t = wb.strings();
        assert!(
            said.starts_with(&fill(t.in_project, &[&"shop", &""])),
            "{said}"
        );
        assert!(said.contains("gone.rs"), "{said}");
        assert!(said.contains(&fill(t.lsp_renamed, &[&5, &5])), "{said}");
        // Its lines end as they did, the new one too.
        let read = |name: &str| std::fs::read_to_string(shop.join(name)).unwrap();
        assert_eq!(read("a.rs"), "two\r\nTWN\r\nend\r\n");
        assert_eq!(read(".env"), "two\nTWNY=Lyon\n");
        let history = wb.history_place().unwrap();
        let versions = |name: &str| {
            let kept = vyron_filesystem::history::versions(&history, &shop.join(name));
            kept.len()
        };
        assert_eq!(versions("a.rs"), 2);
        for name in secret {
            assert_eq!(versions(name), 0, "{name}");
        }
        let _ = std::fs::remove_dir_all(shop.parent().unwrap());
    }

    impl Workbench {
        /// A work in this folder, before the others, that goes on until what
        /// is given is dropped.
        pub(crate) fn lsp_hold(&mut self, folder: &Path) -> std::sync::mpsc::Sender<()> {
            let (go, wait) = std::sync::mpsc::channel();
            let job = Task::spawn("vyron-lsp-writes", &self.repaint, move |_| {
                let _ = wait.recv();
                Done::default()
            });
            self.language.writings.push_back(Writing {
                project: self.open_root(),
                files: BTreeMap::new(),
                ours: HashMap::new(),
                done: Done::default(),
                then: Then::Renamed,
                job: Some((job, vec![folder.to_path_buf()])),
            });
            go
        }
    }

    /// The places are those of the text there was when the answer came: a file
    /// that the person opened and saved since is left alone, and named.
    #[test]
    fn a_file_saved_meanwhile_is_left_and_named() {
        let files = [("a.rs".into(), "cart one\n"), ("z.rs".into(), "cart one\n")];
        let (shop, mut wb) = shop("saved", &files);
        let go = wb.lsp_hold(&shop);
        let list = files.iter().map(|(n, _)| (shop.join(n), put(4, "basket")));
        wb.lsp_change(&[(Encoding::Utf16, list.collect())], Then::Renamed);
        let z = shop.join("z.rs");
        wb.open_path(z.clone());
        wb.wait_until_idle();
        let i = wb.docs.iter().position(|d| d.is_file(&z)).unwrap();
        wb.docs[i].buffer.set_text("mine\ncart one\n");
        assert!(wb.save(i));
        wb.wait_until_idle();
        drop(go);
        // The person's own save, the work before, that has none, then this one.
        end(&mut wb, 2);
        let read = |path: &Path| std::fs::read_to_string(path).unwrap();
        assert_eq!(read(&z), "mine\ncart one\n");
        assert_eq!(read(&shop.join("a.rs")), "basket one\n");
        let t = wb.strings();
        let left = wb.not_written(&z, "it changed in the meantime");
        let done = fill(t.lsp_renamed_one, &[&1]);
        let said = wb.message().unwrap().text.clone();
        assert_eq!(said, format!("{left}. {done}"));
        let _ = std::fs::remove_dir_all(shop.parent().unwrap());
    }

    /// The project is left before its file is renamed: the links to it are
    /// those of its own notes.
    #[test]
    fn the_links_follow_in_the_project_that_was_left() {
        let files = [
            ("menu.md".into(), "# Menu\n"),
            ("a.md".into(), "[m](menu.md)\n"),
        ];
        let (shop, mut wb) = shop("links", &files);
        let go = wb.lsp_hold(&shop);
        let moved = Then::RenameFile(shop.join("menu.md"), shop.join("card.md"));
        wb.lsp_change(&[], moved);
        let other = shop.with_file_name("other");
        std::fs::create_dir(&other).unwrap();
        wb.open_folder(other.canonicalize().unwrap());
        drop(go);
        end(&mut wb, 1);
        let start = Instant::now();
        while wb.editing.md_links.following() {
            assert!(start.elapsed().as_secs() < 60, "for ever");
            wb.markdown_links_followed();
            std::thread::sleep(Duration::from_millis(2));
        }
        let note = std::fs::read_to_string(shop.join("a.md")).unwrap();
        assert_eq!(note, "[m](card.md)\n");
        let t = wb.strings();
        let said = wb.message().unwrap().text.clone();
        let moved = fill(t.md_links_moved, &[&1, &1]);
        assert!(
            said.starts_with(&fill(t.in_project, &[&"shop", &moved])),
            "{said}"
        );
        let _ = std::fs::remove_dir_all(shop.parent().unwrap());
    }

    /// Nobody knows what a work that is lost left: the project is read again,
    /// and the file it was for keeps its name.
    #[test]
    fn a_work_that_is_lost_is_told_and_goes_no_further() {
        let files = [("menu.rs".to_owned(), "menu\n")];
        let (shop, mut wb) = shop("lost", &files);
        let bug = |_: &task::Worker<()>| -> Done { panic!("a bug in the work") };
        let job = Task::spawn("vyron-lsp-writes", &wb.repaint, bug);
        wb.language.writings.push_back(Writing {
            project: wb.open_root(),
            files: BTreeMap::new(),
            ours: HashMap::new(),
            done: Done::default(),
            then: Then::RenameFile(shop.join("menu.rs"), shop.join("card.rs")),
            job: Some((job, vec![shop.clone()])),
        });
        let told = end(&mut wb, 1);
        assert_eq!(*told[0], Changes::anything_in(By::Tool, real(&shop)));
        assert!(shop.join("menu.rs").exists());
        let said = wb.message().unwrap().text.clone();
        assert_eq!(said, fill(wb.strings().task_lost, &[&"shop"]));
        let _ = std::fs::remove_dir_all(shop.parent().unwrap());
    }
}
