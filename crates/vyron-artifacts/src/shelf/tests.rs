use super::*;
use crate::{Difference, What, compare};

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let name = format!("vyron-shelf-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("project")).unwrap();
        Place(dir)
    }

    fn shelf(&self) -> Shelf {
        Shelf::new(self.0.join("kept"))
    }

    fn root(&self) -> PathBuf {
        self.0.join("project")
    }

    fn put(&self, name: &str, text: &str) {
        let file = self.root().join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    /// Makes these files, and keeps them.
    fn makes(&self, at: i64, step: &str, files: &[(&str, &str)]) -> Kept {
        for (name, text) in files {
            self.put(name, text);
        }
        let names: Vec<PathBuf> = files.iter().map(|(name, _)| name.into()).collect();
        let kept = self
            .shelf()
            .keep(&self.root(), &names, Making::Now(made(at, step)), &GO);
        kept.unwrap()
    }

    fn ids(&self) -> Vec<ArtifactId> {
        self.shelf().all().0.iter().map(|v| v.id).collect()
    }

    fn contents(&self) -> usize {
        std::fs::read_dir(self.shelf().contents()).unwrap().count()
    }

    fn content_of(&self, version: &Version, at: usize) -> PathBuf {
        self.shelf().content(&version.files[at])
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

static GO: AtomicBool = AtomicBool::new(false);

fn made(at: i64, step: &str) -> Made {
    Made {
        at,
        workflow: "release".into(),
        step: step.into(),
        origin: None,
    }
}

#[test]
fn what_a_step_made_is_given_back_as_it_was() {
    let place = Place::new("back");
    let files = [("dist/app", "one"), ("dist/notes/read.txt", "two")];
    let kept = place.makes(1, "build", &files);
    assert!(kept.is_new);
    // The next build writes over it.
    place.put("dist/app", "other");
    let to = place.0.join("given");
    place.shelf().give(&kept.version, &to, &GO).unwrap();
    for (name, text) in files {
        assert_eq!(std::fs::read_to_string(to.join(name)).unwrap(), text);
    }
    // Never over a folder that is there.
    let again = place.shelf().give(&kept.version, &to, &GO);
    assert!(matches!(again, Err(Trouble::Disk(_))), "{again:?}");
    let stands = Shelf::stands(&kept.version, &place.root(), &GO).unwrap();
    assert_eq!(stands, [Stands::Other, Stands::Same]);
    std::fs::remove_file(place.root().join("dist/app")).unwrap();
    let stands = Shelf::stands(&kept.version, &place.root(), &GO).unwrap();
    assert_eq!(stands, [Stands::Gone, Stands::Same]);
}

#[cfg(unix)]
#[test]
fn a_program_can_still_be_run_and_nobody_else_reads_what_is_kept() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |file: &Path| file.metadata().unwrap().permissions().mode();
    let place = Place::new("runs");
    let plain = place.makes(1, "build", &[("app", "one")]);
    let runs = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(place.root().join("app"), runs).unwrap();
    let kept = place.makes(2, "build", &[("app", "one")]);
    assert!(kept.is_new, "it can be run now: it is not the same");
    let change = Difference {
        path: "app".into(),
        what: What::Runs(true),
    };
    assert_eq!(compare(&plain.version, &kept.version), [change]);
    assert_eq!(mode(&place.content_of(&kept.version, 0)) & 0o077, 0);
    let to = place.0.join("app");
    place.shelf().give(&kept.version, &to, &GO).unwrap();
    assert_eq!(mode(&to) & 0o100, 0o100);
    place.shelf().give(&plain.version, &to, &GO).unwrap();
    assert_eq!(mode(&to) & 0o111, 0);
}

#[test]
fn a_file_that_changed_since_is_refused_and_nothing_is_given() {
    let place = Place::new("altered");
    let kept = place.makes(1, "build", &[("a", "first"), ("b", "second")]);
    let shelf = place.shelf();
    shelf.check(&kept.version, &GO).unwrap();
    let to = place.0.join("given");
    let refused = |wanted: &str| {
        let is = |e: Trouble| match e {
            Trouble::Altered(path) => format!("altered {path}"),
            Trouble::Gone(path) => format!("gone {path}"),
            other => format!("{other:?}"),
        };
        assert_eq!(is(shelf.check(&kept.version, &GO).unwrap_err()), wanted);
        assert_eq!(is(shelf.give(&kept.version, &to, &GO).unwrap_err()), wanted);
        let left = std::fs::read_dir(&place.0).unwrap().count();
        assert_eq!(left, 2, "only the project and what is kept");
    };
    let b = place.content_of(&kept.version, 1);
    // As long as it was, then longer.
    for other in ["secOnd", "second and more", ""] {
        std::fs::write(&b, other).unwrap();
        refused("altered b");
    }
    std::fs::remove_file(&b).unwrap();
    refused("gone b");
    // Made again, it is sound again.
    let again = place.makes(2, "build", &[("a", "first"), ("b", "second")]);
    assert!(!again.is_new);
    shelf.check(&again.version, &GO).unwrap();
}

/// The list of its files too: changed, it does not name itself any more.
#[test]
fn a_version_whose_list_changed_is_not_one_any_more() {
    let place = Place::new("list");
    let kept = place.makes(1, "build", &[("a", "first")]);
    let shelf = place.shelf();
    let file = shelf.file(kept.version.id);
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("\"a\"", "\"z\"")).unwrap();
    assert_eq!(shelf.all(), (Vec::new(), 1));
    assert!(matches!(
        shelf.hold(kept.version.id, true),
        Err(Trouble::NotThere)
    ));
    // It may be one the person keeps: no cleaning takes it, nor its files.
    assert_eq!(shelf.clean(1).unwrap(), Cleaned::default());
    assert!(file.is_file());
    assert_eq!(place.contents(), 1);
    let bytes = "first".len() as u64;
    let gone = Cleaned { versions: 1, bytes };
    assert_eq!(shelf.drop_damaged().unwrap(), gone);
    assert_eq!((shelf.all(), place.contents()), ((Vec::new(), 0), 0));
}

#[test]
fn the_same_files_made_again_are_the_same_version() {
    let place = Place::new("same");
    let first = place.makes(1, "build", &[("a", "one"), ("b", "two")]);
    let second = place.makes(2, "build", &[("a", "one"), ("b", "three")]);
    let again = place.makes(3, "build", &[("a", "one"), ("b", "two")]);
    assert!(second.is_new && !again.is_new);
    assert_eq!(again.version.id, first.version.id);
    assert_eq!(again.version.made.len(), 2);
    // The last made is first, and `a` is there once.
    assert_eq!(place.ids(), [first.version.id, second.version.id]);
    assert_eq!(place.contents(), 3);
    let (all, _) = place.shelf().all();
    assert_eq!(Shelf::size(&all), 3 + 3 + 5);
    let change = Difference {
        path: "b".into(),
        what: What::Changed(3, 5),
    };
    assert_eq!(compare(&first.version, &second.version), [change]);
    // Nothing had to be done again: it is not one time more.
    let since = Making::Since(made(4, "build"));
    let names = [PathBuf::from("a"), PathBuf::from("b")];
    let left = place
        .shelf()
        .keep(&place.root(), &names, since.clone(), &GO);
    assert_eq!(left.unwrap().version, again.version);
    assert_eq!(place.shelf().all().0[0].made.len(), 2);
    // Forgotten meanwhile, it is kept again, from that time.
    place.shelf().forget(first.version.id).unwrap();
    let left = place
        .shelf()
        .keep(&place.root(), &names, since, &GO)
        .unwrap();
    assert!(left.is_new && left.version.last().at == 4);
}

#[test]
fn a_file_that_comes_or_goes_shows() {
    let place = Place::new("compare");
    let old = place.makes(1, "build", &[("a", "1"), ("b", "22")]).version;
    let new = place
        .makes(2, "build", &[("b", "22"), ("c", "333")])
        .version;
    let what = |old, new| -> Vec<(String, What)> {
        let all = compare(old, new).into_iter();
        all.map(|d| (d.path, d.what)).collect()
    };
    let there = [("a".into(), What::Gone(1)), ("c".into(), What::Added(3))];
    assert_eq!(what(&old, &new), there);
    assert_eq!(what(&new, &new), []);
}

#[test]
fn cleaning_never_takes_a_version_the_person_keeps() {
    let place = Place::new("held");
    let shelf = place.shelf();
    let text = |at: i64| format!("version {at}");
    let first = place.makes(0, "build", &[("app", &text(0))]).version;
    shelf.hold(first.id, true).unwrap();
    for at in 1..=(MOST as i64 + 5) {
        place.makes(at, "build", &[("app", &text(at))]);
    }
    // The last ones, and the first one.
    let ids = place.ids();
    assert_eq!((ids.len(), place.contents()), (MOST + 1, MOST + 1));
    assert_eq!(ids.last(), Some(&first.id));
    let cleaned = shelf.clean(1).unwrap();
    assert_eq!(cleaned.versions, MOST - 1);
    assert!(cleaned.bytes > 0);
    assert_eq!(place.ids(), [ids[0], first.id]);
    shelf.check(&first, &GO).unwrap();
    // Made again, it stays kept.
    let again = place.makes(99, "build", &[("app", &text(0))]);
    assert!(again.version.held);
    assert!(matches!(shelf.forget(first.id), Err(Trouble::Held)));
    shelf.hold(first.id, false).unwrap();
    assert_eq!(shelf.forget(first.id).unwrap().versions, 1);
    assert!(matches!(shelf.forget(first.id), Err(Trouble::NotThere)));
    assert_eq!((place.ids().len(), place.contents()), (1, 1));
}

/// A thousand ways to make, to keep and to clean, against the rule.
#[test]
fn whatever_the_order_what_must_stay_stays() {
    let mut seed = 0x9e37_79b9_u64;
    let mut next = move |most: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % most
    };
    for _ in 0..1_000 {
        let mut versions: Vec<Version> = Vec::new();
        for at in 0..(1 + next(12) as i64) {
            let step = ["build", "pack", "notes"][next(3) as usize];
            let piece = Piece {
                path: "app".into(),
                print: format!("{:064x}", next(9)),
                size: next(40),
                runs: false,
            };
            let mut new = Version::new(vec![piece], made(at, step));
            new.held = next(4) == 0;
            match versions.iter_mut().find(|v| v.id == new.id) {
                Some(version) => _ = version.again(made(at, step)),
                None => versions.push(new),
            }
        }
        let (most, bytes) = (1 + next(3) as usize, next(120));
        let gone = leaving(&versions, most, bytes);
        for step in ["build", "pack", "notes"] {
            let last = |v: &Version| {
                let its = v.made.iter().filter(|m| m.step == step);
                its.map(|m| m.at).max()
            };
            let mut its: Vec<_> = versions.iter().filter(|v| last(v).is_some()).collect();
            its.sort_by_key(|v| std::cmp::Reverse(last(v)));
            let newest = its.first();
            assert!(newest.is_none_or(|v| !gone.contains(&v.id)));
        }
        let held = versions.iter().filter(|v| v.held);
        assert_eq!(held.filter(|v| gone.contains(&v.id)).count(), 0);
    }
}

#[test]
fn past_a_size_the_oldest_go_first() {
    let version = |at: i64, size: u64, step: &str| {
        let piece = Piece {
            path: "app".into(),
            print: format!("{at:064x}"),
            size,
            runs: false,
        };
        Version::new(vec![piece], made(at, step))
    };
    let mut all: Vec<Version> = (0..5).map(|at| version(at, 10, "build")).collect();
    // The only one of its step: old, and large, it stays.
    all.push(version(-1, 30, "notes"));
    let gone = |all: &[Version], bytes| -> Vec<usize> {
        let gone = leaving(all, 10, bytes);
        (0..all.len())
            .filter(|at| gone.contains(&all[*at].id))
            .collect()
    };
    assert_eq!(gone(&all, 80), [0_usize; 0]);
    assert_eq!(gone(&all, 65), [0, 1]);
    assert_eq!(gone(&all, 0), [0, 1, 2, 3]);
    all[1].held = true;
    assert_eq!(gone(&all, 65), [0, 2]);
}

#[test]
fn what_cannot_be_kept_is_said_and_leaves_nothing() {
    let place = Place::new("refused");
    let shelf = place.shelf();
    let keep = |names: &[&str], stop: &AtomicBool| {
        let names: Vec<PathBuf> = names.iter().map(PathBuf::from).collect();
        let kept = shelf.keep(&place.root(), &names, Making::Now(made(1, "build")), stop);
        kept.unwrap_err()
    };
    place.put("a", "one");
    place.put("key", "of the person");
    assert!(matches!(keep(&["a", "gone"], &GO), Trouble::Unread(p) if p == Path::new("gone")));
    assert!(matches!(keep(&["../key"], &GO), Trouble::Unread(_)));
    assert!(matches!(keep(&[], &GO), Trouble::NotThere));
    let many = vec!["a"; MOST_FILES + 1];
    assert!(matches!(keep(&many, &GO), Trouble::TooMuch(..)));
    let stop = AtomicBool::new(true);
    assert!(matches!(keep(&["a"], &stop), Trouble::Stopped));
    assert_eq!(shelf.all(), (Vec::new(), 0));
    // The content of `a` waits for nobody.
    shelf.clean(1).unwrap();
    assert_eq!(place.contents(), 0);
}

/// Written by a newer VYRON, a version is not read, and nothing it may name
/// goes away.
#[test]
fn what_a_newer_vyron_keeps_is_left_as_it_is() {
    let place = Place::new("newer");
    let shelf = place.shelf();
    let kept = place.makes(1, "build", &[("a", "one")]).version;
    let file = shelf.file(kept.id);
    let text = std::fs::read_to_string(&file).unwrap();
    let newer = text.replace("\"version\": 1", "\"version\": 2");
    std::fs::write(&file, &newer).unwrap();
    assert_eq!(shelf.all(), (Vec::new(), 0));
    place.makes(2, "build", &[("a", "two")]);
    place.makes(3, "build", &[("a", "one")]);
    shelf.clean(1).unwrap();
    shelf.drop_damaged().unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
    assert_eq!(place.contents(), 2);
}

/// Several windows keep at the same time: none takes what another writes.
#[test]
fn two_windows_that_keep_at_once_lose_nothing() {
    let place = Place::new("windows");
    for side in 0..4 {
        for at in 0..8 {
            place.put(&format!("{side}/{at}"), &format!("{side} {at}"));
        }
    }
    std::thread::scope(|scope| {
        for side in 0..4 {
            let place = &place;
            scope.spawn(move || {
                for at in 0..8 {
                    let file = PathBuf::from(format!("{side}/{at}"));
                    let made = made(at, &side.to_string());
                    let shelf = place.shelf();
                    shelf
                        .keep(&place.root(), &[file], Making::Now(made), &GO)
                        .unwrap();
                }
            });
        }
    });
    let (all, damaged) = place.shelf().all();
    assert_eq!((all.len(), damaged, place.contents()), (32, 0, 32));
    for version in &all {
        place.shelf().check(version, &GO).unwrap();
    }
}

/// The files of someone else are kept as those made here, once they are all
/// there and are what they say.
#[test]
fn files_made_elsewhere_are_kept_once_they_are_all_sound() {
    let (hers, mine) = (Place::new("theirs"), Place::new("received"));
    let files = [("dist/a", "one"), ("dist/b", "two"), ("dist/c", "one")];
    let version = hers.makes(5, "build", &files).version;
    let told = |files: &[Piece]| Version::told(files.to_vec(), made(5, "build"));
    let same = told(&version.files).unwrap();
    assert_eq!(same.id, version.id);
    let (shelf, theirs) = (mine.shelf(), hers.shelf());

    // One that is cut, or changed on the way, leaves nothing.
    let cut = shelf.receive(
        same.clone(),
        &mut |piece, to| match piece.path.as_str() {
            "dist/a" => to.write_all(b"one"),
            _ => Err(io::ErrorKind::ConnectionReset.into()),
        },
        &GO,
    );
    assert!(matches!(cut, Err(Trouble::Disk(_))), "{cut:?}");
    for wrong in ["on", "onee", "two"] {
        let other = shelf.receive(
            same.clone(),
            &mut |_, to| to.write_all(wrong.as_bytes()),
            &GO,
        );
        assert!(matches!(other, Err(Trouble::Altered(_))), "{other:?}");
    }
    assert!(mine.ids().is_empty());
    let coming = shelf.0.join("coming");
    assert_eq!(std::fs::read_dir(&coming).unwrap().count(), 0);

    // Each content comes once.
    let mut asked = Vec::new();
    let kept = shelf.receive(
        same.clone(),
        &mut |piece, to| {
            asked.push(piece.path.clone());
            io::copy(&mut theirs.opens(piece)?, to).map(|_| ())
        },
        &GO,
    );
    let kept = kept.unwrap();
    assert_eq!(asked, ["dist/a", "dist/b"]);
    assert!(kept.is_new && kept.version.held, "the person asked for it");
    shelf.check(&kept.version, &GO).unwrap();
    // It stays, even when a hundred others are made after.
    for at in 6..20 {
        mine.makes(at, "build", &[("dist/a", &at.to_string())]);
    }
    assert!(mine.ids().contains(&version.id));
    // Taken again, nothing comes, and it was not made one more time.
    let again = shelf.receive(same, &mut |_, _| panic!("it is there"), &GO);
    let again = again.unwrap();
    assert!(!again.is_new);
    assert_eq!(again.version.made.len(), 1);
}

#[test]
fn files_that_would_leave_their_folder_are_no_version() {
    let place = Place::new("unsound");
    let good = place.makes(1, "build", &[("dist/a", "one")]).version.files[0].clone();
    let told = |files: &[Piece]| Version::told(files.to_vec(), made(1, "build"));
    assert!(told(std::slice::from_ref(&good)).is_some());
    for path in ["../a", "/etc/a", "a/../../b", "C:\\a", "a\\b", "", "a//b"] {
        let path = path.to_owned();
        assert!(
            told(&[Piece {
                path,
                ..good.clone()
            }])
            .is_none()
        );
    }
    let print = "../../a".to_owned();
    assert!(
        told(&[Piece {
            print,
            ..good.clone()
        }])
        .is_none()
    );
    assert!(
        told(&[good.clone(), good.clone()]).is_none(),
        "twice the same"
    );
    let huge = |path: &str| Piece {
        path: path.into(),
        size: u64::MAX,
        ..good.clone()
    };
    assert!(told(&[huge("a"), huge("b")]).is_none());
    assert!(told(&[]).is_none());
}
