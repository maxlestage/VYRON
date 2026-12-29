//! What a door does, alone: where it writes, what it keeps, what it gives.

use super::*;
use crate::history::versions;
use vyron_platform_core::permission::Place as Where;

#[path = "../../../vyron-platform-core/tests/cases/mod.rs"]
mod cases;

/// A project, `shop`, beside `history` and `theirs.txt`, gone at the end.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let dir = std::env::temp_dir().join(format!("vyron-door-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("shop/src")).unwrap();
        std::fs::write(dir.join("theirs.txt"), "theirs").unwrap();
        // The disk names it another way, on macOS and Windows.
        Place(real(&dir))
    }

    fn shop(&self) -> PathBuf {
        self.0.join("shop")
    }

    fn file(&self, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
        let path = self.shop().join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    fn door(&self, by: By) -> Door {
        Door::of_project(self.shop(), by, Some(self.0.join("history")))
    }

    fn of_person(&self) -> Door {
        Door::of_person(Some(self.0.join("history")))
    }

    /// The versions kept of a file, each with where it comes from.
    fn kept(&self, path: &Path) -> Vec<(Origin, String)> {
        let list = versions(&self.0.join("history"), path);
        list.iter().map(|v| (v.origin, v.text().unwrap())).collect()
    }

    /// Whether these bytes are anywhere in the history.
    fn history_holds(&self, text: &str) -> bool {
        let mut todo = vec![self.0.join("history")];
        while let Some(dir) = todo.pop() {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    todo.push(path);
                } else if String::from_utf8_lossy(&std::fs::read(path).unwrap()).contains(text) {
                    return true;
                }
            }
        }
        false
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// Puts a link there; false where this person may not make one.
fn linked(target: &Path, link: &Path) -> bool {
    inside::make_link(target, link).is_ok()
}

#[test]
fn what_was_done_is_given_once_the_work_is_over() {
    let place = Place::new("whole");
    let shop = place.shop();
    let a = place.file("a.txt", "one");
    let old = place.file("old.txt", "old");
    let mut door = place.door(By::Tool);
    door.write(&a, b"two", None).unwrap();
    door.write(&a, b"three", None).unwrap();
    door.create(&shop.join("docs/new.txt"), b"new").unwrap();
    door.folder(&shop.join("empty")).unwrap();
    door.folder(&shop.join("src")).unwrap();
    door.remove(&old).unwrap();
    door.rename(&a, &shop.join("b.txt")).unwrap();
    assert!(door.create(&shop.join("b.txt"), b"no").is_err());
    let mut expected = Changes::new(By::Tool);
    expected.note(&a, What::Written);
    expected.note(shop.join("docs/new.txt"), What::Created);
    expected.note(shop.join("empty"), What::Created);
    expected.note(&old, What::Deleted);
    expected.note(shop.join("b.txt"), What::Moved { from: a });
    assert_eq!(door.close(), expected);
    assert_eq!(read(&shop.join("b.txt")), "three");
    assert_eq!(read(&shop.join("docs/new.txt")), "new");
    assert!(place.door(By::Agent).close().is_empty());
}

/// A `?` that leaves in the middle would leave the window with old files.
#[test]
#[should_panic(expected = "a door was not closed")]
#[cfg(debug_assertions)]
fn a_door_that_is_forgotten_is_seen() {
    let place = Place::new("forgotten");
    let a = place.file("a.txt", "one");
    let mut door = place.door(By::Tool);
    door.write(&a, b"two", None).unwrap();
}

#[test]
fn nothing_goes_out_of_the_project() {
    let place = Place::new("out");
    let shop = place.shop();
    let theirs = place.0.join("theirs.txt");
    std::fs::create_dir(shop.join(".git")).unwrap();
    let mut door = place.door(By::Agent);
    let copies = Path::new(crate::copies::FOLDER).join("1/2/1");
    for path in [
        theirs.clone(),
        shop.join("../theirs.txt"),
        shop.join(".git/config"),
        shop.join(".GIT/hooks/new"),
        shop.join(copies),
    ] {
        assert!(door.write(&path, b"x", None).is_err(), "{path:?}");
        assert!(door.create(&path, b"x").is_err(), "{path:?}");
        assert!(door.folder(&path).is_err(), "{path:?}");
        assert!(door.remove(&path).is_err(), "{path:?}");
        assert!(door.trash(&path).is_err(), "{path:?}");
        assert!(door.delete_for_good(&path).is_err(), "{path:?}");
        assert!(door.rename(&shop.join("src"), &path).is_err(), "{path:?}");
    }
    assert!(door.remove(&shop.join(".git")).is_err());
    assert!(door.rename(&shop.join(".git"), &shop.join("git")).is_err());
    // A folder that is not there yet has no inside.
    let mut new = Door::of_project(place.0.join("none"), By::Agent, None);
    assert!(new.write(&place.0.join("none/a.txt"), b"x", None).is_err());
    if linked(&theirs, &shop.join("out.txt")) && linked(&place.0, &shop.join("up")) {
        assert!(door.write(&shop.join("out.txt"), b"x", None).is_err());
        assert!(door.write(&shop.join("up/new.txt"), b"x", None).is_err());
        assert!(door.remove(&shop.join("up/theirs.txt")).is_err());
    }
    assert!(door.close().is_empty() && new.close().is_empty());
    assert_eq!(read(&theirs), "theirs");
    // The person chooses where they want.
    let mut door = place.of_person();
    door.write(&theirs, b"mine", None).unwrap();
    assert_eq!(
        door.close(),
        Changes::one(By::Person, &theirs, What::Written)
    );
    assert_eq!(place.kept(&theirs), []);
}

#[test]
fn a_link_is_told_as_itself_and_a_file_as_the_disk_names_it() {
    let place = Place::new("links");
    let shop = place.shop();
    let a = place.file("a.txt", "one");
    let link = shop.join("link.txt");
    if !linked(Path::new("a.txt"), &link) {
        return;
    }
    let mut door = place.door(By::Agent);
    // Written through a link, it is the file that has a history.
    door.write(&link, b"two", None).unwrap();
    assert_eq!(door.close(), Changes::one(By::Agent, &a, What::Written));
    let kept = [
        (Origin::Before, "one".into()),
        (Origin::Agent, "two".into()),
    ];
    assert_eq!(place.kept(&a), kept);
    // Deleted, it is the link that goes, and what it leads to is not kept.
    let mut door = place.door(By::Agent);
    door.remove(&link).unwrap();
    assert_eq!(door.close(), Changes::one(By::Agent, &link, What::Deleted));
    assert!(a.exists() && place.kept(&link).is_empty());
    // Put back, then replaced by a file.
    let mut door = place.door(By::Person);
    door.link(Path::new("a.txt"), &link).unwrap();
    assert_eq!(door.close(), Changes::one(By::Person, &link, What::Created));
    let mut door = place.door(By::Agent);
    door.replace_link(&link, Path::new("a.txt"), b"three", None)
        .unwrap();
    assert_eq!(door.close(), Changes::one(By::Agent, &link, What::Written));
    assert_eq!((read(&a), read(&link)), ("two".into(), "three".into()));
    assert_eq!(place.kept(&link), [(Origin::Agent, "three".into())]);
    // The project named by another way is the same.
    let way = place.0.join("way");
    if linked(&shop, &way) {
        let mut door = Door::of_project(&way, By::Tool, None);
        door.write(&way.join("a.txt"), b"four", None).unwrap();
        assert_eq!(door.close(), Changes::one(By::Tool, &a, What::Written));
    }
}

/// The disks of macOS and Windows do not tell the case of a name: the history
/// of a file must not be cut in two by it.
#[test]
fn a_file_named_in_another_case_is_the_same() {
    let place = Place::new("case");
    let a = place.file("Notes.txt", "one");
    let other = place.shop().join("NOTES.TXT");
    if !other.exists() {
        return;
    }
    let mut door = place.door(By::Tool);
    door.write(&other, b"two", None).unwrap();
    assert_eq!(door.close(), Changes::one(By::Tool, &a, What::Written));
    assert_eq!(place.kept(&a).len(), 2);
}

#[test]
fn a_text_keeps_its_encoding_and_its_line_endings() {
    let place = Place::new("text");
    let a = place.file("a.txt", b"\xEF\xBB\xBFone\r\ntwo\r\n");
    let read = io::read_text(&a, 1000).unwrap();
    let mut door = place.door(By::Tool).in_batch();
    let text = read.text.replace("two", "three");
    door.save(&a, &text, read.encoding, read.line_ending)
        .unwrap();
    let _ = door.close();
    let bytes = std::fs::read(&a).unwrap();
    assert_eq!(bytes, b"\xEF\xBB\xBFone\r\nthree\r\n");
    let kept = [
        (Origin::Before, "one\ntwo\n".into()),
        (Origin::Tool, "one\nthree\n".into()),
    ];
    assert_eq!(place.kept(&a), kept);
}

#[cfg(unix)]
#[test]
fn a_file_keeps_its_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let place = Place::new("mode");
    let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
    let run = place.file("run.sh", "one");
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o750)).unwrap();
    let new = place.shop().join("new.sh");
    let mut door = place.door(By::Agent);
    door.write(&run, b"two", None).unwrap();
    door.write(&new, b"new", Some(0o700)).unwrap();
    let _ = door.close();
    assert_eq!((mode(&run), mode(&new)), (0o750, 0o700));
    // What only the person reads is not read in its history either.
    let list = versions(&place.0.join("history"), &new);
    assert_eq!(mode(&list[0].file), 0o600);
}

/// A tool leaves what somebody protected, and says it could not write.
#[test]
fn a_tool_does_not_write_over_a_protected_file() {
    leaves_what_is_protected(By::Tool, "protected");
}

/// An agent too, and what the person accepted of it. It does not delete the
/// file either, to make it again.
#[test]
fn an_agent_does_not_touch_a_protected_file() {
    leaves_what_is_protected(By::Agent, "protected-agent");
}

fn leaves_what_is_protected(by: By, name: &str) {
    let place = Place::new(name);
    let (a, b) = (place.file("a.txt", "one"), place.file("b.txt", "one"));
    let protect = |yes: bool| {
        let mut allowed = std::fs::metadata(&a).unwrap().permissions();
        allowed.set_readonly(yes);
        std::fs::set_permissions(&a, allowed).unwrap();
    };
    protect(true);
    let mut door = place.door(by);
    let refused = door.write(&a, b"two", None).unwrap_err();
    assert_eq!(refused.kind(), ErrorKind::PermissionDenied);
    let saved = door.save(&a, "two", Encoding::Utf8, LineEnding::Lf);
    assert_eq!(saved.unwrap_err().kind(), ErrorKind::PermissionDenied);
    if by == By::Agent {
        let refused = door.remove(&a).unwrap_err();
        assert_eq!(refused.to_string(), "the file is read-only");
    }
    // The others are done, and nothing is said of this one.
    door.write(&b, b"two", None).unwrap();
    assert_eq!(door.close(), Changes::one(by, &b, What::Written));
    assert_eq!((read(&a), read(&b)), ("one".into(), "two".into()));
    assert_eq!(place.kept(&a), []);
    // The person does as they like.
    let mut door = place.of_person();
    door.write(&a, b"mine", None).unwrap();
    assert!(!door.close().is_empty());
    assert_eq!(read(&a), "mine");
    protect(false);
    let mut door = place.door(by);
    door.write(&a, b"two", None).unwrap();
    assert!(!door.close().is_empty());
}

/// What the one rule refuses to an agent or to a tool, the door refuses as
/// well; what it allows, or asks before, the door does.
#[test]
fn the_door_answers_as_the_table_of_the_rule() {
    use cases::{ACTORS, CASES};
    use vyron_platform_core::permission::Answer;
    let mut played = 0;
    for (number, case) in CASES.iter().enumerate() {
        let (target, deletes) = match case.wish {
            Wish::Write(target, _) => (target, false),
            Wish::Delete(target, _) => (target, true),
            Wish::Read { .. } | Wish::Run { .. } | Wish::Send { .. } | Wish::Network { .. } => {
                continue;
            }
        };
        for (who, answer) in ACTORS.into_iter().zip(case.answers) {
            let by = match who {
                Actor::Agent => By::Agent,
                Actor::Tool => By::Tool,
                // Written by the hand of VYRON: see the tests of its agents.
                Actor::External => continue,
            };
            let place = Place::new(&format!("table-{number}-{by:?}"));
            let shop = place.shop();
            let copies = Path::new(crate::copies::FOLDER).join("1/2/1");
            let name = match (target.place, target.private, target.runs_code) {
                (Where::Outside, ..) => PathBuf::from("../theirs.txt"),
                (Where::Git, ..) => ".git/config".into(),
                (Where::Copies, ..) => copies,
                (Where::Project | Where::Online, true, _) => ".env".into(),
                (Where::Project | Where::Online, _, true) => "build.rs".into(),
                (Where::Project | Where::Online, ..) => "a.lock".into(),
            };
            let file = shop.join(&name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            if target.place != Where::Online {
                std::fs::write(&file, "one").unwrap();
            }
            let protect = |yes: bool| {
                let mut allowed = std::fs::metadata(&file).unwrap().permissions();
                allowed.set_readonly(yes);
                std::fs::set_permissions(&file, allowed).unwrap();
            };
            let mut door = place.door(by);
            match target.lock {
                Lock::Free => {}
                Lock::Disk => protect(true),
                Lock::Pattern => {
                    door = door.with_read_only(Some(PathFilter::new("*.lock", "")));
                }
            }
            if target.place == Where::Online {
                let away = Away::new(&shop, &[name], false, |s| s.into());
                door = door.with_away(Some(Arc::new(away)));
            }
            let done = match deletes {
                true => door.remove(&file),
                false => door.write(&file, b"two", None),
            };
            let refused = matches!(answer, Answer::Refused(_));
            assert_eq!(done.is_err(), refused, "{by:?}, {}: {done:?}", case.name);
            assert_eq!(door.close().is_empty(), refused, "{by:?}, {}", case.name);
            if refused && target.place != Where::Online {
                assert_eq!(read(&file), "one", "{by:?}, {}", case.name);
            }
            if target.lock == Lock::Disk {
                protect(false);
            }
            played += 1;
        }
    }
    assert!(played > 20, "{played}");
}

/// The patterns of the person protect a file from the tools and the agents, by
/// its place in the project; not a new one, nor from the person.
#[test]
fn a_tool_leaves_the_files_of_the_patterns() {
    leaves_the_patterns(By::Tool, "patterns");
}

#[test]
fn an_agent_leaves_the_files_of_the_patterns() {
    leaves_the_patterns(By::Agent, "patterns-agent");
}

fn leaves_the_patterns(by: By, name: &str) {
    let place = Place::new(name);
    std::fs::create_dir(place.shop().join("old")).unwrap();
    let (a, b) = (place.file("a.lock", "one"), place.file("old/b.txt", "one"));
    let c = place.file("c.txt", "one");
    let kept = || Some(PathFilter::new("*.lock,./old", ""));
    let mut door = place.door(by).with_read_only(kept());
    for path in [&a, &b] {
        let refused = door.write(path, b"two", None).unwrap_err();
        assert_eq!(refused.to_string(), "it is read-only in VYRON");
    }
    door.write(&c, b"two", None).unwrap();
    let new = place.shop().join("new.lock");
    door.write(&new, b"new", None).unwrap();
    assert_eq!(door.close().files.len(), 2);
    assert_eq!((read(&a), read(&b)), ("one".into(), "one".into()));
    let mut door = place.door(By::Person).with_read_only(kept());
    door.write(&a, b"two", None).unwrap();
    assert!(!door.close().is_empty());
}

#[test]
fn what_the_person_saves_is_kept_alone() {
    let place = Place::new("saved");
    let a = place.file("a.txt", "one");
    let save = |path: &Path, text: &str| {
        let mut door = place.of_person();
        door.save(path, text, Encoding::Utf8, LineEnding::Lf)
            .unwrap();
        let _ = door.close();
    };
    save(&a, "two");
    assert_eq!(place.kept(&a), [(Origin::Saved, "two".into())]);
    // Even of a private file, as long as the person writes it.
    let env = place.shop().join(".env");
    save(&env, "PORT=3000");
    assert_eq!(place.kept(&env), [(Origin::Saved, "PORT=3000".into())]);
    // What was saved last is not kept twice.
    let mut door = place.door(By::Agent);
    door.write(&a, b"three", None).unwrap();
    door.remove(&a).unwrap();
    let _ = door.close();
    let kept = [
        (Origin::Saved, "two".into()),
        (Origin::Agent, "three".into()),
    ];
    assert_eq!(place.kept(&a), kept);
    // What the person puts back is theirs.
    let mut door = place.door(By::Person);
    door.write(&a, b"two", None).unwrap();
    let _ = door.close();
    assert_eq!(place.kept(&a)[2], (Origin::Saved, "two".into()));
}

#[test]
fn what_is_private_is_not_kept() {
    let place = Place::new("private");
    let shop = place.shop();
    let secret = "only for Nora Petit";
    let mut names = vec!["prod.env", ".envrc", "id_rsa", "src/.env.local", ".env"];
    // By a link, whose own name says nothing.
    place.file(".env", format!("{secret}, before"));
    if linked(Path::new(".env"), &shop.join("notes.txt")) {
        names.insert(0, "notes.txt");
    }
    for name in names {
        let path = shop.join(name);
        if !path.is_symlink() {
            place.file(name, format!("{secret}, before"));
        }
        for by in [By::Agent, By::Tool, By::Person] {
            let mut door = place.door(by);
            door.write(&path, secret.as_bytes(), None).unwrap();
            door.save(&path, secret, Encoding::Utf8, LineEnding::Lf)
                .unwrap();
            if path.is_symlink() {
                door.replace_link(&path, Path::new(".env"), secret.as_bytes(), None)
                    .unwrap();
                assert!(linked(Path::new(".env"), &path));
            }
            let _ = door.close();
        }
        let mut door = place.door(By::Agent);
        door.remove(&path).unwrap();
        let _ = door.close();
    }
    assert!(!place.history_holds(secret));
}

#[test]
fn what_is_not_text_is_written_and_not_kept() {
    let place = Place::new("bytes");
    let a = place.file("a.txt", b"\x00\x01\x02");
    let mut door = place.door(By::Agent);
    door.write(&a, b"\x00\x03", None).unwrap();
    door.write(&a, "x".repeat(history::LARGEST + 1).as_bytes(), None)
        .unwrap();
    let _ = door.close();
    assert_eq!(place.kept(&a), []);
    // And nothing is kept when the person does not want it.
    let mut door = Door::of_project(place.shop(), By::Agent, None);
    door.write(&a, b"text", None).unwrap();
    let _ = door.close();
    assert_eq!(place.kept(&a), []);
}

#[test]
fn nothing_takes_the_place_of_a_file_that_is_only_online() {
    let place = Place::new("away");
    let shop = place.shop();
    let a = place.file("a.txt", "one");
    let online = ["a.txt", "b.txt", "docs/c.txt"].map(PathBuf::from);
    let away = Arc::new(Away::new(&shop, &online, false, |s| s.into()));
    let open = || place.door(By::Agent).with_away(Some(away.clone()));
    let mut door = open();
    let b = shop.join("b.txt");
    let kind = |r: Result<()>| r.unwrap_err().kind();
    assert_eq!(kind(door.write(&b, b"x", None)), ErrorKind::AlreadyExists);
    assert_eq!(kind(door.create(&b, b"x")), ErrorKind::AlreadyExists);
    assert_eq!(kind(door.folder(&b)), ErrorKind::AlreadyExists);
    assert_eq!(kind(door.rename(&a, &b)), ErrorKind::AlreadyExists);
    assert_eq!(
        kind(door.write(&shop.join("docs"), b"x", None)),
        ErrorKind::AlreadyExists
    );
    let (done, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
    assert!(door.copy(&a, &b, &done, &stop).is_err());
    assert!(door.close().is_empty());
    // What is on this disk is written, and a new file goes beside.
    let mut door = open();
    door.write(&a, b"two", None).unwrap();
    door.create(&shop.join("docs/new.txt"), b"new").unwrap();
    assert_eq!(door.close().files.len(), 2);
}

#[test]
fn a_copy_that_is_stopped_leaves_nothing_to_tell() {
    let place = Place::new("copy");
    let shop = place.shop();
    place.file("src/a.txt", "one");
    let to = shop.join("copy");
    let (done, stop) = (AtomicUsize::new(0), AtomicBool::new(true));
    let mut door = place.of_person();
    let stopped = door.copy(&shop.join("src"), &to, &done, &stop);
    assert_eq!(stopped.unwrap_err().kind(), ErrorKind::Interrupted);
    assert!(door.close().is_empty() && !to.exists());
    let mut door = place.of_person();
    stop.store(false, std::sync::atomic::Ordering::Relaxed);
    door.copy(&shop.join("src"), &to, &done, &stop).unwrap();
    // A folder is one thing, whatever it holds.
    assert_eq!(door.close(), Changes::one(By::Person, &to, What::Created));
    assert_eq!(read(&to.join("a.txt")), "one");
}

/// Where there is no trash, the person deletes for good, and nobody else: a
/// link goes, never what it leads to.
#[test]
fn only_the_person_deletes_for_good() {
    let place = Place::new("for-good");
    let shop = place.shop();
    let file = place.file("src/a.txt", "one");
    for by in [By::Agent, By::Tool] {
        let mut door = place.door(by);
        assert!(door.delete_for_good(&file).is_err());
        assert!(file.exists() && door.close().is_empty());
    }
    let mut door = place.of_person();
    let kept = place.0.join("theirs.txt");
    let link = shop.join("src/link.txt");
    if linked(&kept, &link) {
        door.delete_for_good(&link).unwrap();
        assert!(kept.exists() && link.symlink_metadata().is_err());
    }
    door.delete_for_good(&file).unwrap();
    door.delete_for_good(&shop.join("src")).unwrap();
    assert!(!shop.join("src").exists() && shop.exists());
    assert!(door.delete_for_good(&file).is_err());
    let told = door.close();
    assert!(!told.is_empty());
}
