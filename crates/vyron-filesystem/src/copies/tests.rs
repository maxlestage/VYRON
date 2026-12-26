use super::*;
use std::cell::Cell;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use vyron_platform_core::By;

/// The name of a place, and what is done there.
type Meanwhile = (&'static str, fn());

thread_local! {
    /// VYRON stops at the place of this number.
    static STOP: Cell<Option<usize>> = const { Cell::new(None) };
    /// Or the person does this at the place of this name.
    static MEANWHILE: Cell<Option<Meanwhile>> = const { Cell::new(None) };
}

pub(super) fn cut_here(name: &str) {
    if let Some((at, work)) = MEANWHILE.get()
        && at == name
    {
        MEANWHILE.set(None);
        work();
    }
    match STOP.get() {
        Some(0) => {
            STOP.set(None);
            // Not a panic that says something: nothing is wrong.
            std::panic::resume_unwind(Box::new("stopped"));
        }
        Some(n) => STOP.set(Some(n - 1)),
        None => {}
    }
}

/// Runs `work` with the program stopped at the place `n`. False when there
/// are fewer places.
fn stopped_at(n: usize, work: impl FnOnce()) -> bool {
    STOP.set(Some(n));
    let stopped = catch_unwind(AssertUnwindSafe(work)).is_err();
    STOP.set(None);
    stopped
}

/// A project and its copies, in a folder of a test, gone at the end.
struct Bench {
    dir: PathBuf,
    root: PathBuf,
    copies: Copies,
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Bench {
    fn new(name: &str) -> Bench {
        let dir = std::env::temp_dir().join(format!("vyron-copies-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let root = dir.join("shop");
        fs::create_dir_all(root.join("src")).unwrap();
        let root = root.canonicalize().unwrap();
        Bench {
            copies: Copies::new(dir.join("data").join(FOLDER)),
            root,
            dir,
        }
    }

    fn keeper(&self) -> Keeper {
        Keeper::new(self.copies.store.clone(), &self.root, "Clean the shop")
    }

    fn small(&self, largest: u64, most: u64) -> Keeper {
        let limits = Limits { largest, most };
        Keeper::with(Some(self.copies.store.clone()), &self.root, "", limits)
    }

    fn put(&self, rel: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let full = self.root.join(rel);
        fs::write(&full, bytes).unwrap();
        full
    }

    fn at(&self, rel: &str) -> Option<Vec<u8>> {
        fs::read(self.root.join(rel)).ok()
    }

    /// Deletes a file as the agent does.
    fn delete(&self, keep: &Keeper, rel: &str) {
        let full = self.root.join(rel);
        let copied = keep.before(&full, rel, Doing::Delete, false).unwrap();
        fs::remove_file(&full).unwrap();
        keep.did(Some(copied), rel, None);
    }

    /// Changes a file as the agent does.
    fn change(&self, keep: &Keeper, rel: &str, bytes: &str) {
        let full = self.root.join(rel);
        let copied = keep.before(&full, rel, Doing::Change, false).unwrap();
        fs::write(&full, bytes).unwrap();
        keep.did(Some(copied), rel, Some(bytes.as_bytes()));
    }

    /// The files found again, of all the tasks.
    fn files(&self) -> Vec<FileKept> {
        self.copies
            .tasks()
            .into_iter()
            .flat_map(|t| t.files)
            .collect()
    }

    /// The files of bytes in the store.
    fn contents(&self) -> usize {
        all_tasks(&self.copies.store)
            .iter()
            .flat_map(|(_, f)| fs::read_dir(f).unwrap().flatten())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(|c: char| c.is_ascii_digit())
            })
            .count()
    }

    fn put_back(&self, id: &CopyId) -> Result<PathBuf, PutBack> {
        let keep = self.keeper();
        let mut door = Door::of_project(&self.root, By::Person, None);
        let done = self.copies.put_back(id, &self.root, &keep, &mut door);
        let told = door.close();
        assert!(told.files.len() <= usize::from(done.is_ok()), "{told:?}");
        keep.rest();
        done
    }
}

static NO: AtomicBool = AtomicBool::new(false);

#[test]
fn a_file_deleted_is_found_again() {
    let bench = Bench::new("deleted");
    let bytes = b"\x00\xff not text \x01";
    let full = bench.put("src/logo.bin", bytes);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&full, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let keep = bench.keeper();
    bench.delete(&keep, "src/logo.bin");
    assert!(bench.copies.tasks()[0].working);
    keep.rest();
    drop(keep);

    let tasks = bench.copies.tasks();
    let [task] = tasks.as_slice() else {
        panic!("{tasks:?}")
    };
    assert_eq!(
        (task.request.as_str(), task.working),
        ("Clean the shop", false)
    );
    assert_eq!(task.root.as_deref(), Some(bench.root.as_path()));
    assert!(task.is_of(&bench.root) && !task.is_of(&bench.dir));
    // One deletion: one copy, one row.
    let [file] = task.files.as_slice() else {
        panic!("{task:?}")
    };
    assert_eq!(bench.contents(), 1);
    assert_eq!(file.path, "src/logo.bin");
    assert_eq!((file.act, file.done, file.kept), (Did::Delete, true, true));
    assert_eq!(file.now(&bench.root), Now::Gone);
    assert_eq!(bench.copies.content(&file.id).unwrap(), bytes);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let place = file.id.task.folder.join("1");
        assert_eq!(mode(&place), 0o600);
        for folder in place.ancestors().skip(1).take(3) {
            assert_eq!(mode(folder), 0o700, "{folder:?}");
        }
        for name in [RUN, ENTRIES] {
            assert_eq!(mode(&file.id.task.folder.join(name)), 0o600);
        }
    }

    // Its folder is gone too.
    fs::remove_dir_all(bench.root.join("src")).unwrap();
    assert_eq!(bench.put_back(&file.id), Ok(full.clone()));
    assert_eq!(bench.at("src/logo.bin").unwrap(), bytes);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&full).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
    assert_eq!(file.now(&bench.root), Now::Same);
}

#[test]
fn a_stop_at_any_moment_loses_nothing() {
    let bench = Bench::new("stops");
    for changes in [false, true] {
        let mut places = 0;
        loop {
            let _ = fs::remove_dir_all(&bench.copies.store);
            bench.put("a.txt", "as it was");
            let keep = bench.keeper();
            let stopped = stopped_at(places, || {
                if changes {
                    bench.change(&keep, "a.txt", "as the agent left it");
                } else {
                    bench.delete(&keep, "a.txt");
                }
            });
            // The program is gone: its lock too.
            drop(keep);
            let there = bench.at("a.txt");
            if there.as_deref() != Some(b"as it was") {
                let files = bench.files();
                assert_eq!(files.len(), 1, "at {places}");
                assert_eq!(files[0].done, !stopped);
                assert_eq!(
                    bench.put_back(&files[0].id).unwrap(),
                    bench.root.join("a.txt")
                );
            }
            assert_eq!(bench.at("a.txt").unwrap(), b"as it was", "at {places}");
            // What nothing lists goes.
            bench.copies.prune(now_ms());
            let listed = bench.files().iter().filter(|f| f.kept).count();
            assert_eq!(bench.contents(), listed, "at {places}");
            if !stopped {
                break;
            }
            places += 1;
        }
        assert!(places >= 5, "{places}");
    }
}

#[test]
fn what_is_given_up_leaves_nothing() {
    let bench = Bench::new("given-up");
    let full = bench.put("a.txt", "a");
    let keep = bench.keeper();
    let copied = keep.before(&full, "a.txt", Doing::Delete, true).unwrap();
    assert_eq!((bench.files().len(), bench.contents()), (1, 1));
    keep.give_up(copied);
    assert_eq!((bench.files().len(), bench.contents()), (0, 0));
    keep.rest();
    assert!(all_tasks(&bench.copies.store).is_empty());
    // A task that touched nothing neither.
    bench.keeper().rest();
    assert!(all_tasks(&bench.copies.store).is_empty());
}

#[test]
fn a_new_file_asks_for_no_copy() {
    let bench = Bench::new("made");
    let new = bench.root.join("new/a.txt");
    // Without a place either, nor under a file.
    let nowhere = Keeper::nowhere();
    let copied = nowhere
        .before(&new, "new/a.txt", Doing::Change, false)
        .unwrap();
    assert_eq!(copied.stamp, None);
    nowhere.did(Some(copied), "new/a.txt", Some(b"a"));
    bench.put("file", "");
    let under = bench.root.join("file/a.txt");
    let copied = nowhere.before(&under, "file/a.txt", Doing::Change, false);
    nowhere.give_up(copied.unwrap());
    let keep = bench.keeper();
    bench.change(&keep, "src/new.txt", "one");
    // What it left itself is not copied, but before it is deleted.
    bench.change(&keep, "src/new.txt", "two");
    assert_eq!(bench.contents(), 0);
    let files = bench.files();
    assert_eq!(files.len(), 1);
    assert_eq!((files[0].act, files[0].kept), (Did::Make, false));
    bench.delete(&keep, "src/new.txt");
    assert_eq!(bench.copies.content(&bench.files()[1].id).unwrap(), b"two");
}

#[test]
fn what_cannot_be_copied_says_why() {
    let bench = Bench::new("why");
    let full = bench.put("a.txt", "12345");
    let ask = |keep: &Keeper, full: &Path| keep.before(full, "a.txt", Doing::Change, false).err();
    assert_eq!(ask(&Keeper::nowhere(), &full), Some(NotKept::Nowhere));
    assert_eq!(ask(&bench.small(4, 100), &full), Some(NotKept::TooLarge));
    assert_eq!(ask(&bench.small(100, 4), &full), Some(NotKept::Full));
    assert_eq!(ask(&bench.keeper(), &bench.root), Some(NotKept::NotAFile));
    // The real limit: nothing is read.
    let large = bench.root.join("large");
    fs::File::create(&large)
        .unwrap()
        .set_len(LARGEST + 1)
        .unwrap();
    assert_eq!(ask(&bench.keeper(), &large), Some(NotKept::TooLarge));
    // A file where the folder should be, as a disk that refuses.
    let _ = fs::remove_dir_all(&bench.copies.store);
    fs::create_dir_all(bench.copies.store.parent().unwrap()).unwrap();
    fs::write(&bench.copies.store, "").unwrap();
    assert!(matches!(
        ask(&bench.keeper(), &full),
        Some(NotKept::Disk(_))
    ));
    assert_eq!(bench.at("a.txt").unwrap(), b"12345");
}

#[cfg(unix)]
#[test]
fn a_pipe_does_not_wait() {
    let bench = Bench::new("pipe");
    let pipe = bench.root.join("pipe");
    let mut mkfifo = std::process::Command::new("mkfifo");
    let made = vyron_core::process::no_window(mkfifo.arg(&pipe)).status();
    if !made.is_ok_and(|s| s.success()) {
        return;
    }
    let refused = bench.keeper().before(&pipe, "pipe", Doing::Delete, false);
    assert_eq!(refused.err(), Some(NotKept::NotAFile));
}

#[test]
fn a_file_written_while_it_is_read_is_read_again() {
    let bench = Bench::new("changing");
    thread_local!(static FILE: Cell<Option<PathBuf>> = const { Cell::new(None) });
    let full = bench.put("a.txt", "one");
    FILE.set(Some(full.clone()));
    MEANWHILE.set(Some(("half copied", || {
        fs::write(FILE.take().unwrap(), "the other one").unwrap();
    })));
    let keep = bench.keeper();
    let copied = keep.before(&full, "a.txt", Doing::Change, false).unwrap();
    assert_eq!(copied.stamp, Stamp::of(&full).unwrap());
    keep.did(Some(copied), "a.txt", Some(b"two"));
    let files = bench.files();
    assert_eq!((files.len(), bench.contents()), (1, 1));
    assert_eq!(
        bench.copies.content(&files[0].id).unwrap(),
        b"the other one"
    );
}

#[test]
fn a_change_by_somebody_else_is_copied() {
    let bench = Bench::new("ours");
    bench.put("a.txt", "one");
    let keep = bench.keeper();
    bench.change(&keep, "a.txt", "two");
    let full = bench.root.join("a.txt");
    assert!(keep.ours(&full, "a.txt"));
    bench.put("a.txt", "three");
    assert!(!keep.ours(&full, "a.txt"));
    bench.change(&keep, "a.txt", "four");
    let texts: Vec<_> = bench
        .files()
        .iter()
        .map(|f| bench.copies.content(&f.id).unwrap())
        .collect();
    assert_eq!(texts, [b"one".to_vec(), b"three".to_vec()]);
    // Accepted without a copy, what was left is known too.
    keep.did(None, "b.txt", None);
    assert!(keep.ours(&bench.root.join("b.txt"), "b.txt"));
    bench.put("b.txt", "of the person");
    assert!(!keep.ours(&bench.root.join("b.txt"), "b.txt"));
}

#[cfg(unix)]
#[test]
fn a_link_is_kept_as_a_link() {
    use std::os::unix::fs::symlink;
    let bench = Bench::new("link");
    let real = bench.put("real.txt", "real");
    let link = bench.root.join("link.txt");
    symlink("real.txt", &link).unwrap();
    let keep = bench.keeper();
    bench.delete(&keep, "link.txt");
    assert_eq!(bench.at("real.txt").unwrap(), b"real");
    let file = bench.files().remove(0);
    assert_eq!(file.path, "link.txt");
    assert_eq!(file.link.as_deref(), Some(Path::new("real.txt")));
    // A file took its place: it is kept in its turn.
    bench.put("link.txt", "a file");
    bench.put_back(&file.id).unwrap();
    assert_eq!(fs::read_link(&link).unwrap(), Path::new("real.txt"));
    assert_eq!(file.now(&bench.root), Now::Same);
    let replaced = bench.files();
    let replaced = replaced.iter().find(|f| f.act == Did::PutBack).unwrap();
    assert_eq!(bench.copies.content(&replaced.id).unwrap(), b"a file");
    // Changed through the link, the file behind it is the one kept.
    let copied = keep
        .before(&link, "link.txt", Doing::Change, false)
        .unwrap();
    fs::write(&real, "changed").unwrap();
    keep.did(Some(copied), "link.txt", Some(b"changed"));
    let file = bench.files().into_iter().find(|f| f.act == Did::Change);
    let file = file.unwrap();
    assert_eq!((file.path.as_str(), file.link.clone()), ("real.txt", None));
    // One that leads out of the project is kept, not what it leads to.
    let theirs = bench.dir.join("theirs.txt");
    fs::write(&theirs, "theirs").unwrap();
    let out = bench.root.join("out.txt");
    symlink(&theirs, &out).unwrap();
    let copied = keep.before(&out, "out.txt", Doing::PutBack, false).unwrap();
    keep.did(Some(copied), "out.txt", None);
    let out = bench.files().into_iter().find(|f| f.path == "out.txt");
    assert_eq!(out.unwrap().link.as_deref(), Some(theirs.as_path()));
}

#[cfg(target_os = "linux")]
#[test]
fn a_name_that_is_not_text_is_kept() {
    use std::os::unix::ffi::OsStrExt;
    let bench = Bench::new("name");
    let name = std::ffi::OsStr::from_bytes(b"caf\xe9.txt");
    let full = bench.root.join(name);
    fs::write(&full, "coffee").unwrap();
    let keep = bench.keeper();
    let rel = name.to_string_lossy().into_owned();
    let copied = keep.before(&full, &rel, Doing::Delete, false).unwrap();
    fs::remove_file(&full).unwrap();
    keep.did(Some(copied), &rel, None);
    let file = bench.files().remove(0);
    assert_eq!((file.path, file.place), (rel, PathBuf::from(name)));
    bench.put_back(&file.id).unwrap();
    assert_eq!(fs::read(&full).unwrap(), b"coffee");
}

#[test]
fn a_command_is_told_what_it_changed() {
    let bench = Bench::new("command");
    let files: Vec<ToKeep> = ["a.txt", "b.txt", "c.txt", "gone.txt"]
        .map(|rel| ToKeep {
            full: bench.root.join(rel),
            rel: rel.into(),
            private: rel == "b.txt",
        })
        .into();
    for file in &files[..3] {
        fs::write(&file.full, &file.rel).unwrap();
    }
    let keep = bench.keeper();
    assert_eq!(keep.before_command(&files, &NO), Missed::default());
    assert_eq!(bench.contents(), 3);
    fs::remove_file(&files[0].full).unwrap();
    fs::write(&files[1].full, "written by the command").unwrap();
    keep.after_command();
    // The one not touched is not copied again: it waits.
    assert_eq!(keep.before_command(&files, &NO), Missed::default());
    assert_eq!(bench.contents(), 4, "b.txt, as it is now");
    keep.after_command();
    // It serves for the agent too.
    bench.delete(&keep, "c.txt");
    assert_eq!(bench.contents(), 4);
    keep.rest();
    assert_eq!(bench.contents(), 3);
    let seen: Vec<_> = bench
        .files()
        .into_iter()
        .map(|f| (f.path, f.act, f.done, f.private))
        .collect();
    assert_eq!(
        seen,
        [
            ("a.txt".into(), Did::Command, true, false),
            ("b.txt".into(), Did::Command, true, true),
            ("c.txt".into(), Did::Delete, true, false),
        ]
    );
}

#[test]
fn a_stop_during_a_command_leaves_too_many_copies() {
    let bench = Bench::new("command-stop");
    let file = ToKeep {
        full: bench.put("a.txt", "a"),
        rel: "a.txt".into(),
        private: false,
    };
    let keep = bench.keeper();
    keep.before_command(std::slice::from_ref(&file), &NO);
    fs::remove_file(&file.full).unwrap();
    assert!(stopped_at(0, || keep.after_command()));
    drop(keep);
    let file = bench.files().remove(0);
    assert!(!file.done);
    bench.put_back(&file.id).unwrap();
    assert_eq!(bench.at("a.txt").unwrap(), b"a");
}

#[test]
fn what_a_program_left_behind_changes_later_is_found_again() {
    let bench = Bench::new("command-later");
    let files: Vec<ToKeep> = ["a.txt", "b.txt", "same.txt"]
        .map(|rel| ToKeep {
            full: bench.put(rel, "mine"),
            rel: rel.into(),
            private: false,
        })
        .into();
    let keep = bench.keeper();
    // Copied, and the command did not run: the person refused it.
    keep.before_command(&files, &NO);
    fs::write(&files[0].full, "mine, again").unwrap();
    keep.before_command(&files, &NO);
    assert_eq!(bench.contents(), 3);
    keep.after_command();
    fs::write(&files[0].full, "theirs").unwrap();
    keep.before_command(&files, &NO);
    keep.after_command();
    fs::write(&files[1].full, "theirs too").unwrap();
    keep.rest();
    let seen: Vec<_> = (bench.files().into_iter())
        .map(|f| (f.path.clone(), f.done, bench.copies.content(&f.id).unwrap()))
        .collect();
    assert_eq!(
        seen,
        [
            ("b.txt".into(), false, b"mine".to_vec()),
            ("a.txt".into(), false, b"mine, again".to_vec()),
        ]
    );
}

#[cfg(unix)]
#[test]
fn a_link_kept_for_a_command_is_not_what_it_leads_to() {
    let bench = Bench::new("command-link");
    bench.put("real.txt", "real");
    let link = bench.root.join("link.txt");
    std::os::unix::fs::symlink("real.txt", &link).unwrap();
    let keep = bench.keeper();
    let file = ToKeep {
        full: link.clone(),
        rel: "link.txt".into(),
        private: false,
    };
    keep.before_command(&[file], &NO);
    keep.after_command();
    bench.change(&keep, "link.txt", "changed");
    let files = bench.files();
    let file = files.iter().find(|f| f.act == Did::Change).unwrap();
    assert_eq!(bench.copies.content(&file.id).unwrap(), b"real");
}

#[test]
fn files_too_many_for_the_room_are_told() {
    let bench = Bench::new("command-room");
    let files: Vec<ToKeep> = (0..4)
        .map(|i| ToKeep {
            full: bench.put(&format!("{i}"), "12345"),
            rel: i.to_string(),
            private: false,
        })
        .collect();
    let keep = bench.small(100, 12);
    let missed = keep.before_command(&files, &NO);
    let full = |rel: &str| (rel.to_owned(), NotKept::Full);
    assert_eq!(missed, Missed(vec![full("2"), full("3")]));
    assert_eq!(bench.contents(), 2);
}

#[test]
fn what_is_damaged_or_newer_is_not_put_back() {
    let bench = Bench::new("damaged");
    bench.put("a.txt", "as it was");
    let keep = bench.keeper();
    bench.delete(&keep, "a.txt");
    keep.rest();
    let file = bench.files().remove(0);
    let folder = file.id.task.folder.clone();
    let place = folder.join("1");
    for wrong in ["as it wax", "as"] {
        fs::write(&place, wrong).unwrap();
        assert_eq!(bench.put_back(&file.id), Err(PutBack::Damaged));
        assert!(bench.copies.content(&file.id).is_err());
    }
    fs::write(&place, "as it was").unwrap();
    // A path changed by hand does not lead out.
    let entries = fs::read_to_string(folder.join(ENTRIES)).unwrap();
    for (path, why) in [
        ("../a.txt", PutBack::Outside),
        (".git/config", PutBack::Outside),
        ("/etc/vyron", PutBack::Outside),
    ] {
        let changed = entries.replace("\"a.txt\"", &format!("\"{path}\""));
        fs::write(folder.join(ENTRIES), changed).unwrap();
        assert_eq!(bench.put_back(&file.id), Err(why));
    }
    // A line cut does not hide the others, nor those after it.
    let half = &entries[..entries.len() / 3];
    fs::write(folder.join(ENTRIES), format!("{half}\n{entries}")).unwrap();
    assert_eq!(bench.copies.tasks()[0].unread, 1);
    // A line of the future.
    let newer = format!("{entries}{{\"v\":2,\"n\":9}}\n");
    fs::write(folder.join(ENTRIES), newer).unwrap();
    assert!(bench.copies.tasks()[0].newer);
    assert_eq!(bench.put_back(&file.id), Err(PutBack::Newer));
    bench.copies.prune(now_ms() + 90 * DAY);
    assert!(place.exists());
    fs::write(folder.join(ENTRIES), entries).unwrap();
    // Without its first file, a task is still found.
    fs::write(folder.join(RUN), "{\"v\":1,\"ro").unwrap();
    let task = bench.copies.tasks().remove(0);
    assert_eq!((task.root, task.files.len()), (None, 1));
    bench.put_back(&file.id).unwrap();
    assert_eq!(bench.at("a.txt").unwrap(), b"as it was");
}

#[test]
fn what_is_there_is_kept_before_it_is_replaced() {
    let bench = Bench::new("replaced");
    bench.put("a.txt", "one");
    let keep = bench.keeper();
    bench.change(&keep, "a.txt", "two");
    keep.rest();
    let file = bench.files().remove(0);
    bench.put("a.txt", "of the person");
    // No room to keep it: nothing is touched.
    let keep = bench.small(4, 100);
    let mut door = Door::of_project(&bench.root, By::Person, None);
    let refused = (bench.copies).put_back(&file.id, &bench.root, &keep, &mut door);
    assert!(door.close().is_empty());
    assert_eq!(refused, Err(PutBack::NotKept(NotKept::TooLarge)));
    assert_eq!(bench.at("a.txt").unwrap(), b"of the person");
    bench.put_back(&file.id).unwrap();
    assert_eq!(bench.at("a.txt").unwrap(), b"one");
    let files = bench.files();
    let replaced = files.iter().find(|f| f.act == Did::PutBack).unwrap();
    assert_eq!(
        bench.copies.content(&replaced.id).unwrap(),
        b"of the person"
    );
}

#[test]
fn the_old_ones_go_but_never_one_at_work() {
    let bench = Bench::new("prune");
    let now = now_ms();
    let mut tasks = Vec::new();
    for rel in ["a", "b", "c"] {
        bench.put(rel, "12345");
        let keep = bench.keeper();
        bench.delete(&keep, rel);
        tasks.push(keep);
    }
    tasks[1].rest();
    tasks[2].rest();
    // Nothing is old.
    bench.copies.prune(now);
    assert_eq!(bench.files().len(), 3);
    // Nor when the clock went back.
    bench.copies.prune(now - 90 * DAY);
    assert_eq!(bench.files().len(), 3);
    // To make room, not those of the last hour.
    prune(&bench.copies.store, now + 1000, 1);
    assert_eq!(bench.files().len(), 3);
    let room = bench.copies.size() - 1;
    prune(&bench.copies.store, now + 2 * YOUNG, room);
    let left: Vec<_> = bench.files().into_iter().map(|f| f.path).collect();
    assert_eq!(left, ["c", "a"], "the oldest that does not work");
    bench.copies.prune(now + (DAYS + 1) * DAY);
    let left: Vec<_> = bench.files().into_iter().map(|f| f.path).collect();
    assert_eq!(left, ["a"], "at work");
    tasks[0].rest();
    bench.copies.prune(now + (DAYS + 1) * DAY);
    assert!(bench.files().is_empty());
    assert!(folders(&bench.copies.store).is_empty());
}

#[test]
fn room_is_made_with_the_old_tasks() {
    let bench = Bench::new("room");
    bench.put("old", "x".repeat(4000));
    let keep = bench.keeper();
    bench.delete(&keep, "old");
    keep.rest();
    let full = bench.put("new", "y".repeat(4000));
    let ask = || {
        bench
            .small(5000, 6000)
            .before(&full, "new", Doing::Delete, false)
    };
    // It is of this hour: it stays, and the person is asked.
    assert_eq!(ask().err(), Some(NotKept::Full));
    began(&bench.files()[0].id.task, now_ms() - 2 * YOUNG);
    // The task began long ago, and deleted the file just now.
    assert_eq!(ask().err(), Some(NotKept::Full));
    touched(&bench.files()[0].id, now_ms() - 2 * YOUNG);
    assert!(ask().is_ok());
}

/// Makes a task begin at this time.
fn began(task: &TaskId, at: i64) {
    let name = task.folder.file_name().unwrap().to_str().unwrap();
    let rest = name.split_once('-').unwrap().1;
    let new = task.folder.with_file_name(format!("{at}-{rest}"));
    fs::rename(&task.folder, new).unwrap();
}

/// Makes a file touched at this time, on both its lines.
fn touched(id: &CopyId, at: i64) {
    let list = id.task.folder.join(ENTRIES);
    let mut text = String::new();
    for line in fs::read_to_string(&list).unwrap().lines() {
        let mut line: serde_json::Value = serde_json::from_str(line).unwrap();
        if line["n"] == id.n {
            line["at"] = at.into();
        }
        text.push_str(&format!("{line}\n"));
    }
    fs::write(list, text).unwrap();
}

#[test]
fn a_long_task_is_as_old_as_the_last_file_it_touched() {
    let bench = Bench::new("long");
    let now = now_ms();
    for rel in ["first", "last"] {
        bench.put(rel, "12345");
    }
    // Copied for a command, the last one waits and serves for the deletion:
    // what counts is when it was deleted.
    let keep = bench.keeper();
    bench.delete(&keep, "first");
    let file = ToKeep {
        full: bench.root.join("last"),
        rel: "last".into(),
        private: false,
    };
    assert_eq!(keep.before_command(&[file], &NO), Missed::default());
    keep.after_command();
    bench.delete(&keep, "last");
    keep.rest();
    let days = |n: i64| now - n * DAY;
    let files = bench.files();
    touched(&files[0].id, days(29));
    let list = files[1].id.task.folder.join(ENTRIES);
    let text = fs::read_to_string(&list).unwrap();
    let mut lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let first = lines.iter_mut().find(|l| l["path"] == "last").unwrap();
    first["at"] = days(29).into();
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    fs::write(&list, text).unwrap();
    began(&files[0].id.task, days(29));
    let left = || -> Vec<String> { bench.files().into_iter().map(|f| f.path).collect() };
    // Too much is kept: not a reason to lose what was deleted just now.
    prune(&bench.copies.store, now + 1000, 1);
    assert_eq!(left(), ["first", "last"]);
    // Each file has its thirty days, and no more.
    bench.copies.prune(now + 2 * DAY);
    assert_eq!(left(), ["last"]);
    assert_eq!(bench.contents(), 1);
    bench.copies.prune(now + (DAYS + 1) * DAY);
    assert!(left().is_empty());
    assert!(folders(&bench.copies.store).is_empty());
}

#[test]
fn a_file_each_command_changes_does_not_fill_the_room() {
    let bench = Bench::new("command-many");
    let full = bench.put("dev.db", "the data");
    let file = ToKeep {
        full: full.clone(),
        rel: "dev.db".into(),
        private: false,
    };
    let keep = bench.small(100, 200);
    // Never twice the same size: the clock of some disks is slow.
    let run = |size: usize| {
        let missed = keep.before_command(std::slice::from_ref(&file), &NO);
        assert_eq!(missed, Missed::default(), "{size}");
        fs::write(&full, "x".repeat(size)).unwrap();
        keep.after_command();
    };
    for i in 10..40 {
        run(i);
    }
    let texts = || -> Vec<String> {
        let files = bench.files();
        let text = |f: &FileKept| bench.copies.content(&f.id).unwrap();
        files
            .iter()
            .map(|f| String::from_utf8(text(f)).unwrap())
            .collect()
    };
    // What the person had, and what the last command replaced.
    assert_eq!(texts(), ["the data", "x".repeat(38).as_str()]);
    assert_eq!(bench.contents(), 2);
    // What the person writes in between is not one of those.
    fs::write(&full, "my own work").unwrap();
    for i in 40..45 {
        run(i);
    }
    assert_eq!(
        texts(),
        ["the data", "my own work", "x".repeat(43).as_str()]
    );
    // Nor what the agent writes.
    bench.change(&keep, "dev.db", "the agent's");
    for i in 45..50 {
        run(i);
    }
    let seen = texts();
    assert!(seen.contains(&"the agent's".into()), "{seen:?}");
    assert!(seen.contains(&"my own work".into()), "{seen:?}");
    keep.rest();
    assert_eq!(texts(), seen);
}

#[test]
fn what_is_to_be_forgotten_goes() {
    let bench = Bench::new("forget");
    bench.put("a.txt", "a");
    bench.put("b.txt", "b");
    let done = bench.keeper();
    bench.delete(&done, "a.txt");
    done.rest();
    let works = bench.keeper();
    bench.delete(&works, "b.txt");
    assert_eq!(bench.copies.forget(Forget::All).unwrap(), 1);
    assert_eq!(bench.contents(), 1);
    // Asked to be forgotten, it is not shown any more.
    assert!(bench.copies.tasks().is_empty());
    bench.put("c.txt", "c");
    bench.delete(&works, "c.txt");
    works.rest();
    assert_eq!(bench.contents(), 0);
    assert!(folders(&bench.copies.store).is_empty());
    // It goes on with a folder of its own.
    bench.put("d.txt", "d");
    bench.delete(&works, "d.txt");
    works.rest();
    let task = bench.copies.tasks().remove(0);
    assert_eq!(task.files[0].path, "d.txt");
    // Stopped before it could, the next launch does it.
    bench.put("e.txt", "e");
    let stopped = bench.keeper();
    bench.delete(&stopped, "e.txt");
    let other = bench.copies.tasks().remove(0);
    assert_eq!(bench.copies.forget(Forget::Task(other.id)).unwrap(), 1);
    drop(stopped);
    bench.copies.prune(now_ms());
    let left: Vec<_> = bench.files().into_iter().map(|f| f.path).collect();
    assert_eq!(left, ["d.txt"]);
    // A project removed from the computer.
    assert_eq!(
        bench
            .copies
            .forget(Forget::Project(bench.dir.clone()))
            .unwrap(),
        0
    );
    assert_eq!(bench.files().len(), 1);
    fs::remove_dir_all(&bench.root).unwrap();
    assert_eq!(
        bench
            .copies
            .forget(Forget::Project(bench.root.clone()))
            .unwrap(),
        0
    );
    assert!(bench.files().is_empty());
}

#[test]
fn two_tasks_at_once_do_not_share_a_folder() {
    let bench = Bench::new("two");
    let write = |i: usize| {
        let keep = bench.keeper();
        for k in 0..5 {
            let rel = format!("{i}-{k}");
            bench.put(&rel, &rel);
            bench.delete(&keep, &rel);
        }
        keep.rest();
    };
    std::thread::scope(|scope| {
        for i in 0..4 {
            let write = &write;
            scope.spawn(move || write(i));
        }
    });
    let tasks = bench.copies.tasks();
    assert_eq!(tasks.len(), 4);
    for file in bench.files() {
        assert_eq!(
            bench.copies.content(&file.id).unwrap(),
            file.path.as_bytes()
        );
    }
}

#[test]
fn the_searches_skip_the_copies() {
    let bench = Bench::new("skipped");
    bench.put("a.txt", "a");
    // The project holds the store: somebody opened their home folder.
    let store = bench.root.join(FOLDER);
    let keep = Keeper::new(store.clone(), &bench.root, "");
    bench.delete(&keep, "a.txt");
    bench.put("b.txt", "b");
    let none = crate::Exclude::default();
    let list = |root: &Path| crate::project::list_files(root, &none, &NO).0;
    assert_eq!(list(&bench.root), [PathBuf::from("b.txt")]);
    assert!(list(&store).is_empty());
    assert!(is_folder("VYRON-Agent-Copies") && !is_folder("vyron-agent"));
}
