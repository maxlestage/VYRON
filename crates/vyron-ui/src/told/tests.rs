//! What each of those who listen does of files told by hand, whoever wrote.

use crate::Options;
use crate::heard::LISTENERS;
use crate::workbench::Workbench;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vyron_event_bus::{Listener, PlatformEvent};
use vyron_filesystem::{By, Change, Changes, What};
use vyron_settings::Paths;

/// A project with `a.txt`, `b.txt` and `src`, in a folder gone at the end.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let name = format!("vyron-told-{name}-{}", std::process::id());
        let place = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&place);
        let place = place.join("shop");
        std::fs::create_dir_all(place.join("src")).unwrap();
        let place = Place(place.canonicalize().unwrap());
        place.write("a.txt", "one\n");
        place.write("b.txt", "two\n");
        place
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    /// The project open, with `a.txt` in a tab.
    fn window(&self) -> Workbench {
        let data = self.0.with_file_name("data");
        let mut wb = Workbench::new(Options {
            paths: Some(Paths::under(&data, &data)),
            folder: Some(self.0.clone()),
            ..Options::default()
        });
        wb.wait_until_idle();
        wb.open_path(self.0.join("a.txt"));
        wb.wait_until_idle();
        wb
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

fn said(wb: &Workbench) -> String {
    wb.message().map(|m| m.text.clone()).unwrap_or_default()
}

/// Whether the explorer shows a file of the project.
fn shows(wb: &Workbench, path: &Path) -> bool {
    let mut rows = Vec::new();
    let tree = wb.tree().unwrap();
    for folder in [tree.root().to_path_buf(), path.parent().unwrap().into()] {
        if let Some(vyron_filesystem::Folder::Loaded(entries)) = tree.folder(&folder) {
            rows.extend(entries.iter().map(|e| e.path.clone()));
        }
    }
    rows.iter().any(|row| row == path)
}

/// Each of those who do something of files, and the test that says what.
const TRIED: &[(&str, fn())] = &[
    ("documents", a_document_follows_its_file),
    ("explorer", the_explorer_reads_the_folder),
    ("git", git_is_read_again),
    ("languages", the_language_servers_hear_of_their_files),
    ("links", the_links_of_the_notes_are_checked_again),
    ("neovim", the_file_that_neovim_shows_is_read_again),
    ("preview", the_pages_reload_once),
    ("project", the_files_of_the_project_are_found_again),
    ("remotes", what_is_saved_in_a_copy_waits_to_leave),
    ("settings", the_settings_are_read_again),
    ("timeline", the_versions_of_the_file_shown_are_read_again),
    ("tools", the_viewers_read_their_file_again),
];

/// Those who do nothing of them, and say so: `nothing_else_moves`.
const STILL: &[&str] = &[
    "assistant",
    "extensions",
    "health",
    "meaning",
    "running",
    "studios",
    "workflows",
    "workspaces",
];

/// One added without its test is refused.
#[test]
fn each_of_those_who_listen_is_tried() {
    let mut names: Vec<&str> = LISTENERS.iter().map(|l| l.name).collect();
    names.sort_unstable();
    let tried = TRIED.iter().map(|(name, _)| *name);
    let mut tried: Vec<&str> = tried.chain(STILL.iter().copied()).collect();
    tried.sort_unstable();
    assert_eq!(names, tried);
}

#[test]
fn a_document_follows_its_file() {
    let place = Place::new("document");
    let a = place.0.join("a.txt");
    let mut wb = place.window();
    let id = wb.docs[0].id;
    // The one it comes from has it already.
    place.write("a.txt", "six\n");
    let mut own = Changes::one(By::Person, &a, What::Written);
    own.document = Some(id);
    wb.files_changed(own);
    assert_eq!(wb.docs[0].buffer.text(), "one\n");
    // Another writing at the same date, of the same length: read all the same.
    wb.stamp(id, vyron_filesystem::Stamp::of(&a));
    wb.files_changed(Changes::one(By::Agent, &a, What::Written));
    assert_eq!(wb.docs[0].buffer.text(), "six\n");
    // What the person typed stays, and they are told once.
    wb.docs[0].buffer.insert("mine ");
    for text in ["seven\n", "eight\n"] {
        place.write("a.txt", text);
        wb.message = None;
        wb.files_changed(Changes::one(By::Agent, &a, What::Written));
        assert_eq!(wb.docs[0].buffer.text(), "mine six\n");
        let told = said(&wb).contains("your changes are not saved");
        assert_eq!(told, text == "seven\n", "{}", said(&wb));
    }
    // Deleted: it does not come back by itself.
    std::fs::remove_file(&a).unwrap();
    wb.files_changed(Changes::one(By::Agent, &a, What::Deleted));
    assert!(said(&wb).contains("was deleted on the disk"));
    assert!(wb.guard.disk.both.contains(&id));
}

/// The text of the person is told of even when the disk says nothing new: the
/// next save would be over what was written.
#[test]
fn a_document_with_changes_is_told_of_at_the_same_date_too() {
    let place = Place::new("same-date");
    let a = place.0.join("a.txt");
    let mut wb = place.window();
    wb.docs[0].buffer.insert("mine ");
    // Another text, of the same length and at the same date.
    let before = std::fs::metadata(&a).unwrap().modified().unwrap();
    let known = vyron_filesystem::Stamp::of(&a);
    place.write("a.txt", "six\n");
    let file = std::fs::File::options().write(true).open(&a).unwrap();
    file.set_modified(before).unwrap();
    drop(file);
    assert_eq!(vyron_filesystem::Stamp::of(&a), known);
    wb.files_changed(Changes::one(By::Agent, &a, What::Written));
    assert!(said(&wb).contains("your changes are not saved"));
    assert!(wb.guard.disk.both.contains(&wb.docs[0].id));
}

/// A text that the document has already is not told of as a new one, and is
/// saved by itself as before.
#[test]
fn what_a_document_has_read_already_is_not_told_of_again() {
    let place = Place::new("already");
    let a = place.0.join("a.txt");
    let mut wb = place.window();
    let both = |wb: &Workbench| wb.guard.disk.both.contains(&wb.docs[0].id);
    // Of many files, this one is written; the look at the disk sees it before
    // the end of the work, and the person types.
    place.write("a.txt", "of the agent\n");
    wb.look_at_file(0);
    wb.docs[0].buffer.insert("mine ");
    wb.message = None;
    let written = Changes::one(By::Agent, &a, What::Written);
    wb.files_changed(written.clone());
    assert_eq!((both(&wb), said(&wb)), (false, String::new()));
    assert_eq!(wb.docs[0].buffer.text(), "mine of the agent\n");
    // Another text, then the one it was typed over again.
    place.write("a.txt", "another\n");
    wb.files_changed(written.clone());
    assert!(both(&wb) && said(&wb).contains("your changes are not saved"));
    place.write("a.txt", "of the agent\n");
    wb.files_changed(written.clone());
    assert!(!both(&wb));
    // Saved, what it was read from is of the past: put back, it is another.
    wb.save(0);
    wb.wait_until_idle();
    wb.docs[0].buffer.insert("more ");
    place.write("a.txt", "of the agent\n");
    wb.files_changed(written);
    assert!(both(&wb));
}

/// Only the case of its name changes: it is the same file, for a disk that
/// takes both names for one.
#[test]
fn a_document_renamed_in_another_case_is_not_told_of() {
    let place = Place::new("case");
    let mut wb = place.window();
    wb.docs[0].buffer.insert("mine ");
    let (from, to) = (place.0.join("a.txt"), place.0.join("A.txt"));
    assert!(wb.rename_path(&from, &to));
    wb.wait_until_idle();
    assert!(
        !wb.guard.disk.both.contains(&wb.docs[0].id),
        "{}",
        said(&wb)
    );
    let told = wb.files_told();
    let moved = Changes::one(By::Person, to, What::Moved { from });
    assert_eq!(told.last().map(|c| &**c), Some(&moved));
}

/// A folder renamed or deleted takes its documents with it.
#[test]
fn a_document_follows_its_folder() {
    let place = Place::new("folder");
    let cart = place.write("src/cart.rs", "one\n");
    let mut wb = place.window();
    wb.open_path(cart.clone());
    wb.wait_until_idle();
    wb.docs[1].buffer.insert("mine ");
    std::fs::remove_dir_all(place.0.join("src")).unwrap();
    wb.files_changed(Changes::one(By::Agent, place.0.join("src"), What::Deleted));
    assert!(wb.guard.disk.both.contains(&wb.docs[1].id));
    // What was moved here is the document itself, its changes too.
    let kept = place.0.join("kept.rs");
    std::fs::write(&kept, "one\n").unwrap();
    wb.docs[1].set_path(kept.clone());
    wb.guard.disk.both.clear();
    wb.files_changed(Changes::one(By::Person, kept, What::Moved { from: cart }));
    assert!(wb.guard.disk.both.is_empty());
}

/// Told between its reading and its coming, a file is read again: its date
/// may be the same.
#[test]
fn a_file_told_while_it_opens_is_read_again() {
    let place = Place::new("opening");
    let b = place.0.join("b.txt");
    let mut wb = place.window();
    wb.open_path(b.clone());
    let read = wb.worker.wait().unwrap();
    place.write("b.txt", "six\n");
    wb.files_changed(Changes::one(By::Agent, &b, What::Written));
    wb.on_response(read);
    let shown = wb.docs.iter().find(|d| d.is_file(&b)).unwrap();
    assert_eq!(shown.buffer.text(), "six\n");
}

/// The folder of another computer, that nothing can be reached on: what is
/// written in its copy waits, whoever wrote; what came from it does not.
#[test]
fn what_is_saved_in_a_copy_waits_to_leave() {
    let place = Place::new("copy");
    let data = place.0.with_file_name("data");
    let paths = Paths::under(&data, &data);
    let address = vyron_ssh::Address::read("workshop:/srv/shop").unwrap();
    std::fs::create_dir_all(&paths.remote).unwrap();
    let shelf = paths.remote.canonicalize().unwrap();
    let mirror = vyron_ssh::mirror::Mirror::open(&shelf, &address, |name| name.into()).unwrap();
    let copy = mirror.folder().to_path_buf();
    let mut wb = Workbench::new(Options {
        paths: Some(paths),
        ..Options::default()
    });
    if let Some(ssh) = vyron_ssh::Ssh::found() {
        // It stops there: no connection, no question.
        wb.ssh.connect_with(ssh.with_settings(data.join("none")));
    }
    wb.open_folder(copy.clone());
    let write = |wb: &mut Workbench, name: &str, by: By| {
        std::fs::write(copy.join(name), "one\n").unwrap();
        wb.files_changed(Changes::one(by, copy.join(name), What::Created));
        for _ in 0..40 {
            wb.ssh_poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        wb.ssh.project().unwrap().waiting()
    };
    // A slow Windows looks long for a computer of this name before it says
    // there is none, and other tests run meanwhile.
    const PATIENT: Duration = Duration::from_secs(120);
    // The folder is counted whole when it opens: what is written while it is
    // would be seen then, whoever wrote.
    let start = Instant::now();
    while !wb.ssh.project().unwrap().is_quiet() {
        assert!(start.elapsed() < PATIENT, "it is counted");
        wb.ssh_poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(write(&mut wb, "came.txt", By::Git), 0);
    while write(&mut wb, "mine.txt", By::Person) != 1 {
        assert!(start.elapsed() < PATIENT, "it is not noted");
    }
    while write(&mut wb, "agent.txt", By::Agent) != 2 {
        assert!(start.elapsed() < PATIENT, "it is not noted");
    }
    // Beside it, nothing leaves.
    let beside = place.write("c.txt", "x");
    wb.files_changed(Changes::one(By::Person, beside, What::Created));
    assert_eq!(write(&mut wb, "came.txt", By::Git), 2);
}

#[test]
fn git_is_read_again() {
    let place = Place::new("git");
    let mut wb = place.window();
    wb.git.state.stale = false;
    wb.files_changed(Changes::one(By::Tool, place.0.join("b.txt"), What::Written));
    assert!(wb.git.state.stale);
}

#[test]
fn the_explorer_reads_the_folder() {
    let place = Place::new("explorer");
    let mut wb = place.window();
    let told = |wb: &mut Workbench, changes: Changes| {
        wb.files_changed(changes);
        wb.wait_until_idle();
    };
    // Its folder is not known yet: the nearest one is read.
    let made = place.write("docs/notes.md", "");
    assert!(!shows(&wb, &place.0.join("docs")));
    told(&mut wb, Changes::one(By::Tool, &made, What::Created));
    assert!(shows(&wb, &place.0.join("docs")));
    // Written, a file is at its place already: nothing is read.
    let before = place.write("unknown.txt", "");
    told(&mut wb, Changes::one(By::Tool, &made, What::Written));
    assert!(!shows(&wb, &before));
    // Moved: gone from one place, come to the other.
    let from = place.0.join("b.txt");
    let to = place.0.join("c.txt");
    std::fs::rename(&from, &to).unwrap();
    let moved = What::Moved { from: from.clone() };
    told(&mut wb, Changes::one(By::Person, &to, moved));
    assert!(shows(&wb, &to) && !shows(&wb, &from));
    std::fs::remove_file(&to).unwrap();
    told(&mut wb, Changes::one(By::Agent, &to, What::Deleted));
    assert!(!shows(&wb, &to));
    // Anything may have changed, here or above; another project is not it.
    let new = place.write("new.txt", "");
    told(
        &mut wb,
        Changes::anything_in(By::Git, place.0.with_file_name("site")),
    );
    assert!(!shows(&wb, &new));
    told(&mut wb, Changes::anything_in(By::Git, &place.0));
    assert!(shows(&wb, &new));
    // Without a project, nothing is read.
    wb.close_folder();
    wb.files_changed(Changes::anything_in(By::Git, &place.0));
}

/// The names that the explorer shows in a folder.
fn rows(wb: &Workbench, folder: &Path) -> Vec<String> {
    match wb.tree().unwrap().folder(folder) {
        Some(vyron_filesystem::Folder::Loaded(all)) => all.iter().map(|e| e.name.clone()).collect(),
        other => panic!("{other:?}"),
    }
}

/// A link that leads to `target`: Windows does not let every person make one.
fn make_link(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return match target.is_dir() {
        true => std::os::windows::fs::symlink_dir(target, link),
        false => std::os::windows::fs::symlink_file(target, link),
    };
}

/// A folder unfolded by the way of a link follows, whoever writes in it: what
/// is told is where its files are.
#[test]
fn the_explorer_reads_a_folder_that_is_a_link() {
    let place = Place::new("linked");
    let notes = place.0.with_file_name("notes");
    std::fs::create_dir_all(&notes).unwrap();
    std::fs::write(notes.join("w.txt"), "w").unwrap();
    std::fs::write(notes.join("x.txt"), "x").unwrap();
    let linked = place.0.join("linked");
    if make_link(&notes, &linked).is_err() {
        return; // This person may not make one.
    }
    let mut wb = place.window();
    let read = wb.explorer.tree.as_mut().unwrap();
    let read = read.reveal(&linked.join("x.txt"));
    wb.read_dirs(read);
    wb.wait_until_idle();
    assert_eq!(rows(&wb, &linked), ["w.txt", "x.txt"]);
    assert!(wb.rename_path(&linked.join("x.txt"), &linked.join("y.txt")));
    wb.wait_until_idle();
    assert_eq!(rows(&wb, &linked), ["w.txt", "y.txt"]);
    // The agent, by the path of the disk; then a folder nobody read yet.
    std::fs::write(notes.join("z.txt"), "z").unwrap();
    wb.files_changed(Changes::one(By::Agent, notes.join("z.txt"), What::Created));
    wb.wait_until_idle();
    assert_eq!(rows(&wb, &linked), ["w.txt", "y.txt", "z.txt"]);
    std::fs::create_dir(notes.join("deep")).unwrap();
    std::fs::write(notes.join("deep/new.txt"), "").unwrap();
    let new = Changes::one(By::Agent, notes.join("deep/new.txt"), What::Created);
    wb.files_changed(new);
    wb.wait_until_idle();
    assert_eq!(rows(&wb, &linked), ["deep", "w.txt", "y.txt", "z.txt"]);
    std::fs::remove_file(notes.join("z.txt")).unwrap();
    wb.files_changed(Changes::anything_in(By::Git, &notes));
    wb.wait_until_idle();
    assert_eq!(rows(&wb, &linked), ["deep", "w.txt", "y.txt"]);
}

/// A link that is moved or copied is what is told, and not what it leads to:
/// that has not moved.
#[test]
fn a_link_of_the_explorer_is_told_as_itself() {
    let place = Place::new("link");
    let deep = place.write("src/deep.txt", "deep\n");
    std::fs::create_dir(place.0.join("docs")).unwrap();
    let (from, to) = (place.0.join("latest.txt"), place.0.join("docs/latest.txt"));
    if make_link(&deep, &from).is_err() {
        return; // This person may not make one.
    }
    let mut wb = place.window();
    assert!(wb.rename_path(&from, &to));
    wb.wait_until_idle();
    let last = |wb: &Workbench| wb.files_told().last().unwrap().as_ref().clone();
    let moved = What::Moved { from: from.clone() };
    assert_eq!(last(&wb), Changes::one(By::Person, &to, moved));
    assert_eq!(rows(&wb, &place.0.join("docs")), ["latest.txt"]);
    assert!(!shows(&wb, &from));
    // Copied back, to where it was.
    assert!(wb.put_file(&to, &place.0, false));
    let start = Instant::now();
    while !wb.explorer.file_jobs.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(30), "not copied");
        std::thread::sleep(Duration::from_millis(5));
        wb.file_jobs_poll(&egui::Context::default());
    }
    assert_eq!(last(&wb), Changes::one(By::Person, &from, What::Created));
}

#[test]
fn the_versions_of_the_file_shown_are_read_again() {
    let place = Place::new("timeline");
    let mut wb = place.window();
    let (a, b) = (place.0.join("a.txt"), place.0.join("b.txt"));
    // Closed, it reads nothing.
    wb.files_changed(Changes::one(By::Agent, &a, What::Written));
    assert!(!wb.understand.timeline.loading());
    for (changes, reads) in [
        (Changes::one(By::Agent, &b, What::Written), false),
        (Changes::one(By::Agent, &a, What::Written), true),
        (Changes::anything_in(By::Git, &place.0), true),
    ] {
        wb.understand.timeline = Default::default();
        wb.understand.timeline.path = Some(a.clone());
        wb.files_changed(changes);
        assert_eq!(wb.understand.timeline.loading(), reads);
    }
}

#[test]
fn the_settings_are_read_again() {
    let place = Place::new("settings");
    let mut wb = place.window();
    let tab = |wb: &Workbench| wb.settings().editor.tab_size;
    let write = |size: u32| {
        let text = format!("[editor]\ntab_size = {size}\n");
        place.write(".vyron/settings.toml", &text)
    };
    let file = write(7);
    wb.files_changed(Changes::one(By::Tool, place.0.join("a.txt"), What::Written));
    assert_ne!(tab(&wb), 7);
    wb.files_changed(Changes::one(By::Agent, &file, What::Created));
    assert_eq!(tab(&wb), 7);
    // Where anything may have changed: only when they did, or the person is
    // told so at each pull.
    wb.message = None;
    wb.files_changed(Changes::anything_in(By::Git, &place.0));
    assert_eq!(said(&wb), "");
    write(12);
    wb.files_changed(Changes::anything_in(By::Git, &place.0));
    assert_eq!(tab(&wb), 12);
    // Deleted with its folder.
    std::fs::remove_dir_all(place.0.join(".vyron")).unwrap();
    let folder = place.0.join(".vyron");
    wb.files_changed(Changes::one(By::Agent, folder, What::Deleted));
    assert_ne!(tab(&wb), 12);
}

/// A document indents as the `.editorconfig` above it says now.
#[test]
fn the_indentation_of_the_project_is_followed() {
    let place = Place::new("indentation");
    let mut wb = place.window();
    let size = |wb: &Workbench| wb.docs[0].buffer.indent.tab_size;
    let write = |name: &str, size: u32| {
        let text = format!("[*]\nindent_style = space\nindent_size = {size}\n");
        place.write(name, &text)
    };
    let usual = size(&wb);
    let file = write(".editorconfig", 7);
    wb.files_changed(Changes::one(By::Tool, &file, What::Created));
    assert_eq!(size(&wb), 7);
    // One of another folder says nothing of this file: what the person chose
    // for it stays.
    wb.docs[0].buffer.indent.tab_size = 3;
    let other = write("src/.editorconfig", 5);
    wb.files_changed(Changes::one(By::Tool, other, What::Created));
    assert_eq!(size(&wb), 3);
    std::fs::remove_file(&file).unwrap();
    wb.files_changed(Changes::one(By::Agent, file, What::Deleted));
    assert_eq!(size(&wb), usual);
    // Brought by Git, which does not say what: only once it says another
    // thing, or each pull would undo what the person chose.
    let pull = || Changes::anything_in(By::Git, &place.0);
    write(".editorconfig", 6);
    wb.files_changed(pull());
    assert_eq!(size(&wb), 6);
    wb.docs[0].buffer.indent.tab_size = 3;
    wb.files_changed(pull());
    assert_eq!(size(&wb), 3);
}

/// Waits for a work of the window, polled with `poll`.
#[track_caller]
fn ends(wb: &mut Workbench, what: &str, mut done: impl FnMut(&mut Workbench) -> bool) {
    let start = Instant::now();
    while !done(wb) {
        assert!(start.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Each server hears of what is in its folder; that it does: the tests with a
/// server, in `tests/fake_language_server.rs`.
#[test]
fn the_language_servers_hear_of_their_files() {
    use vyron_lsp::proto::FileChange::{Changed, Created, Deleted};
    let place = Place::new("languages");
    let at = |name: &str| place.0.join(name);
    let mut changes = Changes::one(By::Agent, at("src/new.rs"), What::Created);
    changes.note(at("b.txt"), What::Written);
    changes.note(place.0.with_file_name("other.rs"), What::Deleted);
    // Moved, it is gone from one place and has come to the other.
    let from = at("src/old.rs");
    changes.note(at("kept.rs"), What::Moved { from: from.clone() });
    let all = vec![
        (at("src/new.rs"), Created),
        (at("b.txt"), Changed),
        (from.clone(), Deleted),
        (at("kept.rs"), Created),
    ];
    assert_eq!(crate::lsp::watched(&changes, &place.0), all);
    let some = vec![(at("src/new.rs"), Created), (from, Deleted)];
    assert_eq!(crate::lsp::watched(&changes, &at("src")), some);
    // Its folder may be the way of a link: it is told of what it knows.
    let way = place.0.with_file_name("way");
    if make_link(&place.0, &way).is_ok() {
        let heard = crate::lsp::watched(&changes, &way);
        assert_eq!(heard[0], (way.join("src/new.rs"), Created));
    }
    // Nobody knows which files: nothing is said.
    let pull = Changes::anything_in(By::Git, &place.0);
    assert_eq!(crate::lsp::watched(&pull, &place.0), []);
}

#[test]
fn the_links_of_the_notes_are_checked_again() {
    let place = Place::new("links");
    let notes = place.write("notes.md", "[guide](guide.md)\n");
    let mut wb = place.window();
    wb.open_path(notes.clone());
    wb.wait_until_idle();
    let broken = |wb: &mut Workbench| {
        wb.markdown_links_poll();
        wb.language.lsp.diagnostics.get(&notes).map_or(0, Vec::len)
    };
    assert_eq!(broken(&mut wb), 1);
    let guide = place.write("guide.md", "");
    wb.files_changed(Changes::one(By::Agent, guide, What::Created));
    assert_eq!(broken(&mut wb), 0);
}

/// What Neovim shows is read again when its file changes, as its own reading
/// waits for its window to be left and come back to.
#[test]
fn the_file_that_neovim_shows_is_read_again() {
    if vyron_nvim::find_program("", &vyron_nvim::NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let place = Place::new("neovim");
    let a = place.0.join("a.txt");
    let mut wb = place.window();
    let _ = wb.repaint.set(egui::Context::default());
    wb.trust_folder();
    wb.change_settings(|s| s.neovim.args = vec!["--clean".into(), "-n".into()]);
    wb.toggle_neovim();
    let shows = |text: &'static str| {
        move |wb: &mut Workbench| {
            wb.nvim_poll();
            wb.neovim_screen().is_some_and(|s| s.contains(text))
        }
    };
    ends(&mut wb, "Neovim starts", shows("one"));
    place.write("a.txt", "written by the agent\n");
    wb.files_changed(Changes::one(By::Agent, &a, What::Written));
    ends(&mut wb, "Neovim reads", shows("written by the agent"));
    // What the person typed there stays, and Neovim asks.
    let typed = |wb: &Workbench, keys| wb.app.nvim.view.as_ref().unwrap().nvim.input(keys);
    typed(&wb, "imine <Esc>");
    ends(&mut wb, "typed", shows("mine written"));
    place.write("a.txt", "another text of the agent\n");
    wb.files_changed(Changes::one(By::Agent, &a, What::Written));
    ends(&mut wb, "Neovim asks", shows("W12"));
    typed(&wb, "O");
    ends(&mut wb, "answered", |wb| {
        wb.nvim_poll();
        wb.neovim_screen()
            .is_some_and(|s| !s.contains("W12") && s.contains("mine written"))
    });
}

#[test]
fn the_files_of_the_project_are_found_again() {
    let place = Place::new("project");
    let mut wb = place.window();
    let listed = |wb: &mut Workbench| {
        wb.want_project_files();
        ends(wb, "not listed", |wb| {
            wb.poll_project();
            !wb.project.files.is_busy()
        });
        wb.want_project_files().unwrap().to_vec()
    };
    let before = listed(&mut wb);
    assert_eq!(before, ["a.txt", "b.txt"]);
    // Its text only: the files are the same ones.
    place.write("hidden.txt", "one\n");
    let b = place.0.join("b.txt");
    wb.files_changed(Changes::one(By::Agent, &b, What::Written));
    assert_eq!(listed(&mut wb), before);
    // Whether what is looked for is looked for again.
    wb.project.search.query = "one".to_owned();
    let again = |wb: &mut Workbench| {
        wb.search_if_changed();
        let again = wb.project.search.is_busy();
        ends(wb, "not searched", |wb| {
            wb.poll_project();
            !wb.project.search.is_busy()
        });
        again
    };
    assert!(again(&mut wb) && !again(&mut wb));
    let new = place.write("new.txt", "one\n");
    wb.files_changed(Changes::one(By::Tool, &new, What::Created));
    assert_eq!(listed(&mut wb), ["a.txt", "b.txt", "hidden.txt", "new.txt"]);
    assert!(again(&mut wb));
    // What the person saves does not move what they go through.
    let mut own = Changes::one(By::Person, &b, What::Written);
    own.document = Some(wb.docs[0].id);
    wb.files_changed(own);
    assert!(!again(&mut wb));
    std::fs::remove_file(&new).unwrap();
    wb.files_changed(Changes::anything_in(By::Git, &place.0));
    assert_eq!(listed(&mut wb), ["a.txt", "b.txt", "hidden.txt"]);
    assert!(again(&mut wb));
}

/// The Data Viewer and the hex viewer show the file of the disk, and stay
/// where the person was in it.
#[test]
fn the_viewers_read_their_file_again() {
    use vyron_tools::data::Data;
    let place = Place::new("viewers");
    let data = place.write("prices.csv", "name,price\nplum,4\npear,3\nfig,9\n");
    let mut wb = place.window();
    wb.open_path(data.clone());
    wb.wait_until_idle();
    wb.run(vyron_core::CommandId::ShowDataViewer);
    let read = |wb: &mut Workbench| -> Vec<Vec<String>> {
        ends(wb, "not read", |wb| {
            wb.everyday_poll();
            !wb.everyday.data_viewer.reading()
        });
        let viewer = &mut wb.everyday.data_viewer;
        let rows = viewer.rows().to_vec();
        match &viewer.data {
            Some(Data::Table(table)) => rows.iter().map(|&r| table.rows[r].clone()).collect(),
            other => panic!("{other:?}"),
        }
    };
    read(&mut wb);
    let viewer = &mut wb.everyday.data_viewer;
    viewer.filter = "p".into();
    viewer.click_column(1);
    viewer.cell = Some((2, 1));
    place.write("prices.csv", "name,price\nplum,2\napple,1\n");
    wb.files_changed(Changes::one(By::Agent, &data, What::Written));
    assert!(wb.everyday.data_viewer.data.is_some(), "in view meanwhile");
    assert_eq!(read(&mut wb), [["apple", "1"], ["plum", "2"]]);
    let viewer = &wb.everyday.data_viewer;
    assert_eq!((viewer.column, viewer.cell), (Some(1), None));

    // The bytes of the same file.
    wb.run(vyron_core::CommandId::OpenInHexViewer);
    let hex = &mut wb.everyday.hex;
    assert_eq!(hex.bytes(0, 4), b"name");
    hex.select(20);
    place.write("prices.csv", "fruit;price\n");
    wb.files_changed(Changes::one(By::Agent, &data, What::Written));
    let hex = &mut wb.everyday.hex;
    assert_eq!((hex.size, hex.selected), (12, Some(11)));
    assert_eq!(hex.bytes(0, 6), b"fruit;");
    read(&mut wb);
    // Another file is not theirs; gone, they show what it was.
    let other = place.0.join("a.txt");
    wb.files_changed(Changes::one(By::Agent, other, What::Written));
    assert!(!wb.everyday.data_viewer.reading());
    std::fs::remove_file(&data).unwrap();
    wb.files_changed(Changes::one(By::Agent, &data, What::Deleted));
    assert!(!wb.everyday.data_viewer.reading());
    assert_eq!(wb.everyday.hex.bytes(0, 6), b"fruit;");
}

/// The picture shown is the one of the disk, at the zoom the person chose.
#[test]
fn the_picture_shown_is_read_again() {
    let place = Place::new("picture");
    let mut wb = place.window();
    let (a, b) = (place.0.join("a.png"), place.0.join("b.png"));
    let show = |wb: &mut Workbench| {
        wb.files.image.path = Some(a.clone());
        wb.files.image.zoom = Some(2.0);
    };
    image::RgbaImage::new(4, 3).save(&a).unwrap();
    // Closed, it reads nothing.
    wb.files_changed(Changes::one(By::Agent, &a, What::Written));
    assert!(!wb.files.image.loading());
    wb.files.image_largest = 1024;
    let ctx = egui::Context::default();
    let read = |wb: &mut Workbench| {
        let start = Instant::now();
        while wb.files.image.loading() {
            assert!(start.elapsed() < Duration::from_secs(30), "not read");
            std::thread::sleep(Duration::from_millis(5));
            wb.image_poll(&ctx);
        }
        wb.files.image.image.as_ref().map(|d| (d.width, d.height))
    };
    wb.image_open(a.clone());
    assert_eq!(read(&mut wb), Some((4, 3)));
    image::RgbaImage::new(6, 2).save(&a).unwrap();
    wb.files_changed(Changes::one(By::Agent, &a, What::Written));
    assert_eq!(wb.files.image.image.as_ref().unwrap().width, 4, "in view");
    assert_eq!(read(&mut wb), Some((6, 2)));
    for (changes, reads) in [
        (Changes::one(By::Agent, &b, What::Written), false),
        (Changes::one(By::Agent, &a, What::Written), true),
        (Changes::anything_in(By::Git, &place.0), true),
        // Gone: it stays as it was.
        (Changes::one(By::Agent, &a, What::Deleted), false),
    ] {
        wb.files.image.close();
        show(&mut wb);
        if matches!(changes.files.first(), Some(c) if c.what == What::Deleted) {
            std::fs::remove_file(&a).unwrap();
        }
        wb.files_changed(changes);
        assert_eq!(wb.files.image.loading(), reads);
        assert_eq!(wb.files.image.zoom, Some(2.0));
    }
}

/// The page of the Live Preview at `path`.
fn page(port: u16, path: &str) -> String {
    let mut visit = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let asks = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    visit.write_all(asks.as_bytes()).unwrap();
    let mut text = String::new();
    visit.read_to_string(&mut text).unwrap();
    text
}

#[test]
fn the_pages_reload_once() {
    let place = Place::new("preview");
    let index = place.write("index.html", "<html><body>one</body></html>");
    let mut wb = place.window();
    wb.open_path(index.clone());
    wb.wait_until_idle();
    wb.live_preview();
    let live = |wb: &Workbench| {
        let server = &wb.files.live.as_ref().unwrap().server;
        (server.port(), server.version())
    };
    let (port, before) = live(&wb);
    assert!(page(port, "/index.html").contains("one"));
    place.write("index.html", "<html><body>two, longer</body></html>");
    for _ in 0..2 {
        wb.files_changed(Changes::one(By::Agent, &index, What::Written));
        assert_eq!(live(&wb).1, before + 1, "once, whoever sees it first");
    }
    assert!(page(port, "/index.html").contains("two, longer"));
    // A file no page asked for.
    wb.files_changed(Changes::one(
        By::Agent,
        place.0.join("a.txt"),
        What::Written,
    ));
    assert_eq!(live(&wb).1, before + 1);
}

/// The others read the project when they are asked to: what they show does not
/// move by itself.
#[test]
fn nothing_else_moves() {
    let place = Place::new("others");
    let mut wb = place.window();
    let others = LISTENERS.iter().filter(|l| STILL.contains(&l.name));
    wb.heard.listeners = Vec::leak(others.copied().collect());
    wb.wait_until_idle();
    wb.files_changed(Changes::anything_in(By::Git, &place.0));
    assert!(!wb.heard.is_busy() && said(&wb).is_empty());
}

/// A thousand files are told once.
#[test]
fn many_files_are_told_as_one() {
    let place = Place::new("many");
    let mut wb = place.window();
    let one = |i: usize| {
        let path = place.0.join(format!("made/{i}.txt"));
        Changes::one(By::Agent, path, What::Created)
    };
    wb.all_changed((0..1000).map(one));
    let git = Changes::anything_in(By::Git, &place.0);
    wb.all_changed([one(1), git.clone(), one(2)]);
    let told = wb.files_told();
    assert_eq!(told[0].files.len(), 1000);
    assert_eq!(told.len(), 4, "another origin is told apart, in its turn");
    assert_eq!(*told[2], git);
    // Only the last ones are kept.
    for i in 0..40 {
        wb.files_changed(one(i));
    }
    assert_eq!(wb.files_told().len(), 32);
    // Nothing done is not told.
    wb.files_changed(Changes::new(By::Agent));
    assert_eq!(wb.files_told().last().unwrap().files.len(), 1);
}

/// What a tool leaves is told at the end of the image, or of its command.
#[test]
fn what_is_left_is_told_later() {
    let place = Place::new("left");
    let mut wb = place.window();
    let b = place.0.join("b.txt");
    wb.bring(Changes::one(By::Tool, &b, What::Created));
    wb.bring(Changes::one(By::Tool, &b, What::Written));
    assert!(wb.files_told().is_empty() && wb.is_busy());
    wb.run(vyron_core::CommandId::RefreshExplorer);
    let told = wb.files_told();
    let expected = Change {
        path: b,
        what: What::Created,
    };
    assert_eq!((told.len(), &told[0].files), (1, &vec![expected]));
    assert!(!wb.heard.is_busy());
}

/// Told while another event is: after it, and counted, for no way to write
/// does so.
#[test]
fn files_told_amid_an_event_wait_for_its_end() {
    let place = Place::new("amid");
    let mut wb = place.window();
    let writes = Listener {
        name: "writes",
        hear: |wb: &mut Workbench, event: &PlatformEvent| {
            if let PlatformEvent::ProjectClosed(place) = event {
                let file = place.folder.join("a.txt");
                wb.files_changed(Changes::one(By::Agent, file, What::Written));
                assert!(wb.heard.told.documents.is_empty(), "heard at once");
            }
        },
    };
    let all = LISTENERS.iter().copied().chain([writes]).collect();
    wb.heard.listeners = Vec::leak(all);
    place.write("a.txt", "six\n");
    wb.close_folder();
    assert_eq!(wb.files_told_amid(), 1);
    wb.tell_brought();
    assert_eq!(wb.docs[0].buffer.text(), "six\n");
}

/// Polls until Git has done what it was asked.
#[track_caller]
fn git_ends(wb: &mut Workbench) {
    let start = Instant::now();
    while wb.git.state.is_busy() {
        assert!(start.elapsed() < Duration::from_secs(30), "Git still works");
        std::thread::sleep(Duration::from_millis(5));
        wb.poll();
    }
}

/// Only what Git may change is told: at each `+` of its view, the whole
/// explorer would be read again.
#[test]
fn what_git_does_is_told_when_it_changes_files() {
    let place = Place::new("commands");
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        vyron_core::process::no_window(&mut git);
        git.args(["-c", "user.name=Nora Petit"]);
        git.args(["-c", "user.email=nora@example.com"]);
        git.args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"]);
        let done = git.args(args).current_dir(&place.0).output();
        done.is_ok_and(|out| out.status.success())
    };
    if !git(&["init", "-q", "-b", "main"]) {
        return; // No git here.
    }
    assert!(git(&["config", "core.autocrlf", "false"]));
    assert!(git(&["add", "."]) && git(&["commit", "-qm", "First"]));
    place.write("a.txt", "two\n");
    let new = place.write("new.txt", "mine\n");
    let mut wb = place.window();
    wb.git_tick(true);
    git_ends(&mut wb);
    assert!(wb.git.state.repo.is_some());

    wb.git_stage_all();
    git_ends(&mut wb);
    wb.git_unstage(vec!["a.txt".into(), "new.txt".into()]);
    git_ends(&mut wb);
    assert_eq!(wb.files_told(), []);
    wb.git_tick(true);
    git_ends(&mut wb);
    let a = place.0.join("a.txt");
    for (file, path, what) in [
        ("a.txt", a, What::Written),
        ("new.txt", new.clone(), What::Deleted),
    ] {
        wb.git_discard(file.into());
        git_ends(&mut wb);
        let told = wb.files_told().last().cloned();
        assert_eq!(told.as_deref(), Some(&Changes::one(By::Git, path, what)));
    }
    assert!(!new.exists());
    assert_eq!(wb.docs[0].buffer.text(), "one\n");
    // Git never had what it held: Code Timeline has it.
    let history = wb.history_place().unwrap();
    let kept = vyron_filesystem::history::versions(&history, &new);
    let kept: Vec<_> = kept.iter().map(|v| (v.origin, v.text())).collect();
    let before = vyron_filesystem::history::Origin::Before;
    assert_eq!(kept, [(before, Some("mine\n".to_owned()))]);
    // One that fails may have stopped half way.
    wb.git_run(|_| Err(vyron_git::GitError::Failed("a conflict".into())));
    // Its project is left meanwhile: its documents are still open.
    let other = place.0.with_file_name("site");
    std::fs::create_dir_all(&other).unwrap();
    wb.open_folder(other);
    let start = Instant::now();
    while wb.files_told().len() < 3 {
        assert!(start.elapsed() < Duration::from_secs(30), "not told");
        std::thread::sleep(Duration::from_millis(5));
        wb.poll();
    }
    let told = wb.files_told().last().cloned();
    let whole = Changes::anything_in(By::Git, &place.0);
    assert_eq!(told.as_deref(), Some(&whole));
}
