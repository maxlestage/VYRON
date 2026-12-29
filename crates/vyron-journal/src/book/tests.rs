use super::*;

/// A folder of its own, taken away at the end.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let folder = std::env::temp_dir().join(format!("vyron-book-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        Place(folder)
    }

    fn open(&self) -> Book {
        Book::open(&self.0).unwrap()
    }

    /// Somebody else changes the file.
    fn change(&self, sql: &str) {
        let base = Connection::open(self.0.join("journal.sqlite")).unwrap();
        base.execute_batch(sql).unwrap();
    }

    fn faults(&self) -> Vec<Fault> {
        self.open().check().unwrap().faults
    }

    fn with(name: &str, count: u64) -> Place {
        let place = Place::new(name);
        let entries: Vec<_> = (1..=count).map(|i| did(&format!("file{i}.rs"))).collect();
        place.open().write(&entries).unwrap();
        place
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn did(on: &str) -> Entry {
    Entry::new(Who::Agent, What::Did).on(on)
}

fn all() -> Search {
    Search {
        most: 100,
        ..Search::default()
    }
}

#[test]
fn lines_are_found_again_and_fit() {
    let place = Place::new("again");
    let first = Entry {
        task: "t1".into(),
        project: "/p".into(),
        ..Entry::new(Who::Person, What::Asked)
            .on("model")
            .said("Range")
    };
    place
        .open()
        .write(&[first.clone(), did("a").ok(false)])
        .unwrap();
    place.open().write(&[did("b")]).unwrap();
    let lines = place.open().read(&all()).unwrap();
    assert_eq!(lines.iter().map(|l| l.n).collect::<Vec<_>>(), [3, 2, 1]);
    assert_eq!(lines[2].entry, first);
    assert_eq!(lines[1].entry.ok, Some(false));
    let check = place.open().check().unwrap();
    assert_eq!((check.lines, check.faults), (3, vec![]));
}

#[test]
fn a_line_changed_later_shows() {
    let place = Place::with("changed", 5);
    place.change("UPDATE line SET about = 'other.rs' WHERE n = 3");
    assert_eq!(place.faults(), [Fault::Changed(3)]);
    // What is written after does not hide it.
    place.open().write(&[did("later")]).unwrap();
    assert_eq!(place.faults(), [Fault::Changed(3)]);
}

#[test]
fn each_part_of_a_line_is_sealed() {
    for change in [
        "at = at + 1",
        "task = 'x'",
        "project = 'x'",
        "project_id = 'x'",
        "who = 'person'",
        "what = 'came'",
        "said = 'x'",
        "ok = 1",
        "seal = 'x'",
        // The same letters, on the other side of the border.
        "about = 'file', said = '3.rs'",
    ] {
        let place = Place::with("part", 5);
        place.change(&format!("UPDATE line SET {change} WHERE n = 3"));
        assert!(!place.faults().is_empty(), "{change}");
    }
}

#[test]
fn lines_taken_out_show() {
    let place = Place::with("middle", 6);
    place.change("DELETE FROM line WHERE n IN (3, 4)");
    assert_eq!(place.faults(), [Fault::Missing(3, 4)]);
    let place = Place::with("start", 6);
    place.change("DELETE FROM line WHERE n < 3");
    assert_eq!(place.faults()[0], Fault::Missing(1, 2));
}

#[test]
fn lines_cut_at_the_end_show_even_once_others_are_written() {
    let place = Place::with("end", 6);
    place.change("DELETE FROM line WHERE n > 4");
    assert_eq!(place.faults(), [Fault::Missing(5, 6)]);
    place.open().write(&[did("later")]).unwrap();
    assert_eq!(place.faults(), [Fault::Missing(5, 6)]);
    let lines = place.open().read(&all()).unwrap();
    assert_eq!((lines[0].n, lines[1].n), (8, 7));
    assert_eq!(lines[1].entry.what, What::Broken);
    assert_eq!(lines[1].entry.on, "5-6");
}

#[test]
fn an_older_copy_put_back_shows() {
    let place = Place::with("older", 3);
    let file = place.0.join("journal.sqlite");
    let old = std::fs::read(&file).unwrap();
    place.open().write(&[did("x"), did("y")]).unwrap();
    std::fs::write(&file, old).unwrap();
    assert_eq!(place.faults(), [Fault::Missing(4, 5)]);
}

#[test]
fn a_file_or_an_end_taken_away_shows() {
    let place = Place::with("file", 3);
    std::fs::remove_file(place.0.join("journal.sqlite")).unwrap();
    assert_eq!(place.faults(), [Fault::Missing(1, 3)]);
    let place = Place::with("no-end", 3);
    std::fs::remove_file(place.0.join("journal.end")).unwrap();
    assert_eq!(place.faults(), [Fault::NoEnd]);
    place.open().write(&[did("later")]).unwrap();
    assert_eq!(place.faults(), [Fault::Changed(3)]);
}

#[test]
fn only_the_person_erases_and_it_is_written() {
    let place = Place::with("erase", 4);
    std::fs::write(place.0.join("journal.sqlite.damaged-1"), "old").unwrap();
    let mut book = place.open();
    assert_eq!(book.erase().unwrap(), Erased { lines: 4 });
    book.write(&[did("after")]).unwrap();
    let lines = book.read(&all()).unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!((lines[1].n, &lines[1].entry.what), (5, &What::Erased));
    assert_eq!(lines[1].entry.on, "4");
    assert!(book.check().unwrap().faults.is_empty());
    assert!(!place.0.join("journal.sqlite.damaged-1").exists());
    // Nothing of it is left in the file.
    let bytes = std::fs::read(place.0.join("journal.sqlite")).unwrap();
    assert!(!bytes.windows(8).any(|w| w == b"file2.rs"));
}

#[test]
fn a_damaged_file_is_set_aside_and_said() {
    for damage in [b"not a database, for sure".as_slice(), b""] {
        let place = Place::with("damaged", 40);
        let file = place.0.join("journal.sqlite");
        let mut bytes = std::fs::read(&file).unwrap();
        if damage.is_empty() {
            // Its first page is whole, what follows is not.
            let from = 4096.min(bytes.len() / 2);
            bytes[from..].fill(0x5a);
        } else {
            bytes = damage.to_vec();
        }
        std::fs::write(&file, &bytes).unwrap();
        let mut book = place.open();
        let aside = book.aside().expect("set aside").to_path_buf();
        assert_eq!(std::fs::read(aside).unwrap(), bytes);
        book.write(&[did("after")]).unwrap();
        let lines = book.read(&all()).unwrap();
        assert_eq!(lines[1].entry.what, What::Restarted);
        assert_eq!((lines.len(), lines[1].n), (2, 41));
        assert_eq!(book.check().unwrap().faults, []);
        drop(book);
        assert!(place.open().aside().is_none(), "once");
    }
}

#[test]
fn the_journal_of_a_newer_vyron_is_left_alone() {
    let place = Place::with("newer", 2);
    place.change("PRAGMA user_version = 2");
    let before = std::fs::read(place.0.join("journal.sqlite")).unwrap();
    assert_eq!(Book::open(&place.0).err(), Some(Trouble::Newer));
    assert_eq!(
        std::fs::read(place.0.join("journal.sqlite")).unwrap(),
        before
    );
}

#[test]
fn a_kind_of_a_later_vyron_fits_too() {
    let place = Place::with("later", 1);
    let later = Entry::new(
        Who::External("later:x".into()),
        What::Other("dreamt".into()),
    );
    place.open().write(&[later]).unwrap();
    assert_eq!(place.faults(), []);
}

#[test]
fn several_windows_write_in_one_chain() {
    let place = Place::with("windows", 1);
    std::thread::scope(|s| {
        for window in 0..4 {
            let place = &place;
            s.spawn(move || {
                let mut book = place.open();
                for i in 0..10 {
                    book.write(&[did(&format!("{window}-{i}"))]).unwrap();
                }
            });
        }
    });
    let check = place.open().check().unwrap();
    assert_eq!((check.lines, check.faults), (41, vec![]));
}

#[test]
fn a_search_brings_the_whole_task() {
    let place = Place::new("search");
    let of = |task: &str, project: &str, entry: Entry| Entry {
        task: task.into(),
        project: project.into(),
        ..entry
    };
    place
        .open()
        .write(&[
            of("t1", "/a", did("src/Cart.rs")),
            of("t1", "/a", did("cargo test")),
            of("t2", "/b", did("Écran d'accueil.md")),
        ])
        .unwrap();
    let book = place.open();
    let on = |search: Search| -> Vec<String> {
        let lines = book.read(&search).unwrap();
        lines.into_iter().map(|l| l.entry.on).collect()
    };
    let text = Search {
        text: "cart".into(),
        ..all()
    };
    assert_eq!(on(text), ["cargo test", "src/Cart.rs"]);
    // Whatever the case and the accents, on both sides.
    for text in ["écran", "ECRAN", "Écran"] {
        let text = Search {
            text: text.into(),
            ..all()
        };
        assert_eq!(on(text), ["Écran d'accueil.md"]);
    }
    let project = Search {
        project: Some("/b".into()),
        ..all()
    };
    assert_eq!(on(project), ["Écran d'accueil.md"]);
    let older = Search {
        before: Some(3),
        most: 1,
        ..all()
    };
    assert_eq!(on(older), ["cargo test"]);
}

#[cfg(unix)]
#[test]
fn only_the_person_can_read_it() {
    use std::os::unix::fs::PermissionsExt;
    let place = Place::with("private", 1);
    for name in ["journal.sqlite", "journal.end"] {
        let meta = std::fs::metadata(place.0.join(name)).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o600, "{name}");
    }
}
