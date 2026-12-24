//! Large files kept apart (Git LFS): one that was downloaded never seems
//! changed for that, never goes into Git, and is never lost for what others
//! did. The contents are given by the tests: no server has them.

use super::back::{closed, put_back_cut, taken_back};
use super::bring::{bring, file, folder};
use super::parts::{blocked, light, refused};
use super::take::{
    aside, clashes, copy_folder, copy_gone, cut_everywhere, look, sides, state, take,
};
use super::take::{read, write};
use super::*;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::time::{Duration, SystemTime};
use vyron_git::online::{ClashKind, FileKind, Halfway, Pointer, Side, Unpublished};

const RULE: (&str, &[u8]) = (".gitattributes", b"*.bin filter=lfs -text\n");

/// The bytes of a large file, that are like no other.
fn content(seed: u8, len: usize) -> Vec<u8> {
    let mut n = u32::from(seed) + 1;
    let next = || {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (n >> 24) as u8
    };
    std::iter::repeat_with(next).take(len).collect()
}

/// Above 1 MB: Git must have no such object.
fn film(seed: u8) -> Vec<u8> {
    content(seed, 1_500_000)
}

fn pointer(content: &[u8]) -> Pointer {
    let sum = Sha256::digest(content);
    let sum: String = sum.iter().map(|b| format!("{b:02x}")).collect();
    Pointer::new(&sum, content.len() as u64).unwrap()
}

fn text(content: &[u8]) -> Vec<u8> {
    pointer(content).text().into_bytes()
}

fn put(copy: &mut Copy, path: &str, content: &[u8]) {
    let mut from = content;
    copy.put_large(Path::new(path), &mut from, &mut on).unwrap();
}

fn bytes(copy: &Copy, path: &str) -> Vec<u8> {
    std::fs::read(copy.folder().join(path)).unwrap()
}

fn kind(copy: &Copy, path: &str) -> FileKind {
    copy.large_files().unwrap().kind(Path::new(path))
}

fn unchanged(copy: &Copy) {
    assert_eq!(blocked(copy), []);
}

/// Git, as the person runs it, sees nothing either.
fn clean(bench: &Bench, copy: &Copy) {
    unchanged(copy);
    assert_eq!(by_hand(bench, copy, &["status", "--short"]), "");
}

/// Git has no large object, and nothing of a download or of a taking in is
/// left beside it.
fn tidy(bench: &Bench, copy: &Copy) {
    let args = ["--batch-all-objects", "--batch-check=%(objectsize)"];
    let sizes = by_hand(bench, copy, &[&["cat-file"][..], &args].concat());
    let largest = sizes.lines().map(|n| n.parse::<u64>().unwrap()).max();
    assert!(largest.unwrap() < 1_000_000, "{largest:?}");
    let own = copy.dir().join("vyron-git/vyron-large");
    let left = if own.exists() {
        files_of(&own)
    } else {
        Vec::new()
    };
    assert_eq!(left, Vec::<PathBuf>::new());
}

/// As if it was written now.
fn touch(copy: &Copy, path: &str) {
    dated(copy, path, SystemTime::now());
}

fn dated(copy: &Copy, path: &str, date: SystemTime) {
    let mut open = std::fs::File::options();
    let file = open.write(true).open(copy.folder().join(path)).unwrap();
    file.set_modified(date).unwrap();
}

fn film_bench(name: &str) -> Bench {
    let one = text(&film(1));
    Bench::new(name, &[RULE, ("film.bin", &one), ("a.txt", b"a\n")])
}

#[test]
fn a_file_that_was_downloaded_does_not_seem_changed() {
    let bench = film_bench("large");
    let mut copy = bench.open("main");
    let one = film(1);
    assert_eq!(kind(&copy, "film.bin"), FileKind::Pointer(pointer(&one)));
    assert_eq!(kind(&copy, "a.txt"), FileKind::Ordinary);
    assert_eq!(kind(&copy, "nowhere"), FileKind::Ordinary);
    assert_eq!(
        copy.large_file(Path::new("film.bin")).unwrap(),
        pointer(&one)
    );
    let mut told = Vec::new();
    let mut from = &one[..];
    copy.put_large(Path::new("film.bin"), &mut from, &mut |p| {
        assert_eq!(p.step, Step::Receiving);
        told.push(p.percent.unwrap());
        true
    })
    .unwrap();
    assert!(told.is_sorted() && told[0] == 0 && told.ends_with(&[100]));
    assert_eq!(bytes(&copy, "film.bin"), one);
    assert_eq!(kind(&copy, "film.bin"), FileKind::Full);
    // Git first: VYRON would mark it again.
    assert_eq!(by_hand(&bench, &copy, &["status", "--short"]), "");
    clean(&bench, &copy);

    touch(&copy, "film.bin");
    unchanged(&copy);

    // One byte, and the size is the same.
    let mut mine = one.clone();
    mine[700_000] ^= 1;
    write(&copy, "film.bin", &mine);
    let lfs = |path: &str| [(path.to_owned(), Some(Why::Lfs))];
    assert_eq!(blocked(&copy), lfs("film.bin"));
    assert_eq!(kind(&copy, "film.bin"), FileKind::Full);
    assert_eq!(refused(&copy), Fault::Blocked("film.bin".into(), Why::Lfs));
    write(&copy, "film.bin", &one);
    unchanged(&copy);

    // The project has the rule no more: its content is the same.
    write(&copy, ".gitattributes", b"");
    touch(&copy, "film.bin");
    let rule = (".gitattributes".to_owned(), None);
    assert_eq!(blocked(&copy), std::slice::from_ref(&rule));
    write(&copy, "film.bin", &mine);
    let both = [rule, ("film.bin".to_owned(), Some(Why::Lfs))];
    assert_eq!(blocked(&copy), both);
    write(&copy, "film.bin", &one);

    // It does not leave with the others.
    let sent = done(publish(&mut copy, "Rules", new("rules"), &Access::Own));
    let host = &bench.host;
    let there = host.says(&["show", &format!("{}:film.bin", sent.commit)]) + "\n";
    assert_eq!(there.into_bytes(), text(&one));
    unchanged(&copy);
    tidy(&bench, &copy);
}

#[test]
fn a_file_git_was_told_to_add_is_not_published_as_a_large_one() {
    let one = content(1, 5000);
    let bench = Bench::new("large-add", &[RULE, ("film.bin", &text(&one))]);
    let mut copy = bench.open("main");
    put(&mut copy, "film.bin", &one);
    by_hand(&bench, &copy, &["add", "--renormalize", "film.bin"]);
    unchanged(&copy);
    write(&copy, "new.txt", b"new\n");
    let sent = done(publish(&mut copy, "New", Target::Current, &Access::Own));
    let host = &bench.host;
    let changed = host.says(&["show", "--format=", "--name-only", &sent.commit]);
    assert_eq!(changed, "new.txt");
    unchanged(&copy);
    assert_eq!(bytes(&copy, "film.bin"), one);
}

/// One that fails after some bytes, with words that must not be told.
struct Broken<'a>(&'a [u8]);

impl Read for Broken<'_> {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        match self.0.read(to)? {
            0 => Err(std::io::Error::new(
                std::io::ErrorKind::ConnectionReset,
                "https://files.example.com/x?sig=SIGNED",
            )),
            n => Ok(n),
        }
    }
}

/// One that does something once all is read.
struct Then<'a, F: FnMut()>(&'a [u8], F);

impl<F: FnMut()> Read for Then<'_, F> {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        let read = self.0.read(to)?;
        if read == 0 {
            (self.1)();
        }
        Ok(read)
    }
}

#[test]
fn only_the_content_of_the_project_takes_the_place() {
    let one = content(1, 600_000);
    let program = format!(
        "version https://git-lfs.github.com/spec/v1\n\
         ext-0-foo sha256:{0}\noid sha256:{0}\nsize 5\n",
        pointer(b"small").oid()
    );
    let bench = Bench::new(
        "large-wrong",
        &[
            RULE,
            ("film.bin", &text(&one)),
            ("program.bin", program.as_bytes()),
            ("a.txt", b"a\n"),
        ],
    );
    let mut copy = bench.open("main");
    let film = Path::new("film.bin");
    let is_as_before = |copy: &Copy| {
        assert_eq!(bytes(copy, "film.bin"), text(&one));
        clean(&bench, copy);
        tidy(&bench, copy);
    };
    let longer = [&one[..], b"x"].concat();
    for wrong in [&longer[..], &one[1..], &content(2, one.len()), b""] {
        let mut from = wrong;
        let answer = copy.put_large(film, &mut from, &mut on);
        assert_eq!(answer, Err(Fault::Wrong));
        is_as_before(&copy);
    }
    // One without an end is not read to its end.
    let answer = copy.put_large(film, &mut std::io::repeat(7), &mut on);
    assert_eq!(answer, Err(Fault::Wrong));
    let answer = copy.put_large(film, &mut Broken(&one[..300_000]), &mut on);
    let fault = answer.unwrap_err();
    assert!(matches!(fault, Fault::Network(_)), "{fault:?}");
    let said = format!("{fault:?} {fault}");
    assert!(!said.contains("example.com") && !said.contains("SIGNED"));
    is_as_before(&copy);
    for parts in 0..3 {
        let mut left = parts;
        let answer = copy.put_large(film, &mut &one[..], &mut |_| {
            left -= 1;
            left >= 0
        });
        assert_eq!(answer, Err(Fault::Cancelled));
        is_as_before(&copy);
    }

    for (path, wanted) in [
        ("program.bin", Fault::NeedsProgram),
        ("a.txt", Fault::ChangedMeanwhile("a.txt".into())),
        ("nowhere.bin", Fault::ChangedMeanwhile("nowhere.bin".into())),
        ("../film.bin", Fault::ChangedMeanwhile("../film.bin".into())),
    ] {
        let answer = copy.put_large(Path::new(path), &mut &b"small"[..], &mut on);
        assert_eq!(answer, Err(wanted), "{path}");
    }
    let FileKind::Pointer(needs) = kind(&copy, "program.bin") else {
        panic!("not a pointer");
    };
    assert!(needs.needs_program() && needs.size() == 5);
    is_as_before(&copy);

    // Written during the download: that stays.
    let place = copy.folder().join("film.bin");
    let mut from = Then(&one, || std::fs::write(&place, "mine\n").unwrap());
    let answer = copy.put_large(film, &mut from, &mut on);
    assert_eq!(answer, Err(Fault::ChangedMeanwhile("film.bin".into())));
    assert_eq!(read(&copy, "film.bin"), "mine\n");
    assert_eq!(blocked(&copy), [("film.bin".into(), Some(Why::Lfs))]);
    // A text of the person that only looks like a pointer is no large file.
    write(&copy, "film.bin", &text(b"mine"));
    let answer = copy.put_large(film, &mut &b"mine"[..], &mut on);
    assert_eq!(answer, Err(Fault::ChangedMeanwhile("film.bin".into())));
    write(&copy, "film.bin", &text(&one));
    put(&mut copy, "film.bin", &one);
    clean(&bench, &copy);
}

#[test]
fn a_large_file_that_was_moved_or_copied_here_can_still_come() {
    let bench = film_bench("large-moved-here");
    let mut copy = bench.open("main");
    let one = film(1);
    let folder = copy.folder();
    std::fs::create_dir(folder.join("films")).unwrap();
    std::fs::copy(folder.join("film.bin"), folder.join("films/copy.bin")).unwrap();
    std::fs::rename(folder.join("film.bin"), folder.join("films/one.bin")).unwrap();
    for path in ["films/one.bin", "films/copy.bin"] {
        assert_eq!(copy.large_file(Path::new(path)), Ok(pointer(&one)));
        put(&mut copy, path, &one);
        assert_eq!(bytes(&copy, path), one, "{path}");
    }
    tidy(&bench, &copy);
    // Put back, it is as it was.
    std::fs::remove_file(folder.join("films/copy.bin")).unwrap();
    std::fs::rename(folder.join("films/one.bin"), folder.join("film.bin")).unwrap();
    clean(&bench, &copy);

    // One the project has nowhere is still a text of the person.
    write(&copy, "mine.bin", &text(b"mine"));
    let answer = copy.large_file(Path::new("mine.bin"));
    assert_eq!(answer, Err(Fault::ChangedMeanwhile("mine.bin".into())));
}

#[test]
fn a_large_file_that_leaves_its_place_meanwhile_is_told_as_changed() {
    let one = content(1, 5000);
    let bench = Bench::new("large-leaves", &[RULE, ("film.bin", &text(&one))]);
    let mut copy = bench.open("main");
    let place = copy.folder().join("film.bin");
    let moved = copy.folder().join("moved.bin");
    let mut from = Then(&one, || {
        let _ = std::fs::rename(&place, &moved);
    });
    let answer = copy.put_large(Path::new("film.bin"), &mut from, &mut on);
    assert_eq!(answer, Err(Fault::ChangedMeanwhile("film.bin".into())));
    assert!(!place.exists());
    assert_eq!(std::fs::read(&moved).unwrap(), text(&one));
    tidy(&bench, &copy);
}

#[cfg(unix)]
#[test]
fn a_program_that_is_large_keeps_its_rights() {
    use std::os::unix::fs::PermissionsExt;
    let one = content(1, 5000);
    let bench = Bench::new("large-runs", &[RULE, ("tool.bin", &text(&one))]);
    let host = &bench.host;
    host.git(&["update-index", "--chmod=+x", "tool.bin"]);
    host.git(&["commit", "-q", "-m", "It runs"]);
    host.git(&["reset", "-q", "--hard"]);
    host.send("main");
    let mut copy = bench.open("main");
    put(&mut copy, "tool.bin", &one);
    let place = copy.folder().join("tool.bin");
    let mode = || std::fs::metadata(&place).unwrap().permissions().mode();
    assert_eq!(mode() & 0o100, 0o100);
    clean(&bench, &copy);
    // The right alone is a change, and only the text could leave.
    std::fs::set_permissions(&place, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(blocked(&copy), [("tool.bin".into(), Some(Why::Lfs))]);
    tidy(&bench, &copy);
}

#[test]
fn a_download_cut_at_any_step_leaves_one_or_the_other() {
    let one = content(1, 5000);
    let bench = Bench::new("large-cut", &[RULE, ("film.bin", &text(&one))]);
    let first = closed(bench.open("main"));
    let (mut before, mut after) = (0, 0);
    for n in 1.. {
        let dir = bench.place.0.join(format!("cut-{n}"));
        copy_folder(&first, &dir);
        let mut copy = Copy::resume(&dir).unwrap();
        copy.cut_after(n);
        let answer = copy.put_large(Path::new("film.bin"), &mut &one[..], &mut on);
        drop(copy);
        let mut copy = Copy::resume(&dir).unwrap();
        clean(&bench, &copy);
        tidy(&bench, &copy);
        let now = bytes(&copy, "film.bin");
        if answer.is_ok() {
            assert_eq!(now, one);
            break;
        }
        if now == one {
            after += 1;
        } else {
            assert_eq!(now, text(&one), "cut at {n}");
            put(&mut copy, "film.bin", &one);
            clean(&bench, &copy);
            before += 1;
        }
        copy_gone(copy);
    }
    assert!(before >= 1 && after >= 2, "{before} then {after}");
}

#[test]
fn what_others_changed_leaves_a_large_file_that_did_not_move() {
    let bench = film_bench("large-same");
    let host = &bench.host;
    let mut copy = bench.open("main");
    put(&mut copy, "film.bin", &film(1));
    write(&copy, "mine.txt", b"mine\n");
    host.change("Theirs", &[("a.txt", Some(b"theirs\n"))]);
    let taken = take(&mut copy);
    assert_eq!(taken.files, [Path::new("a.txt")]);
    assert_eq!((&taken.clashes[..], taken.to_download.len()), (&[][..], 0));
    assert_eq!(bytes(&copy, "film.bin"), film(1));
    assert_eq!(
        by_hand(&bench, &copy, &["status", "--short"]),
        "?? mine.txt"
    );
    copy.put_back().unwrap();
    assert_eq!(read(&copy, "a.txt"), "a\n");
    assert_eq!(bytes(&copy, "film.bin"), film(1));
    copy.put_back().unwrap();
    assert_eq!(blocked(&copy), [("mine.txt".into(), None)]);
    tidy(&bench, &copy);

    // The one the person changed is theirs, and stops nothing.
    let mine = film(9);
    write(&copy, "film.bin", &mine);
    host.change("Again", &[("a.txt", Some(b"again\n"))]);
    let taken = take(&mut copy);
    assert_eq!(taken.files, [Path::new("a.txt")]);
    assert_eq!((&taken.clashes[..], &taken.left), (&[][..], &None));
    assert_eq!(bytes(&copy, "film.bin"), mine);
    let both = [
        ("film.bin".to_owned(), Some(Why::Lfs)),
        ("mine.txt".to_owned(), None),
    ];
    assert_eq!(blocked(&copy), both);
    copy.put_back().unwrap();
    assert_eq!(bytes(&copy, "film.bin"), mine);
    assert_eq!(read(&copy, "a.txt"), "theirs\n");
    tidy(&bench, &copy);
}

#[test]
fn a_new_version_is_to_be_downloaded() {
    let bench = film_bench("large-moved");
    let host = &bench.host;
    let mut copy = bench.open("main");
    put(&mut copy, "film.bin", &film(1));
    let two = film(2);
    host.change(
        "Another film",
        &[
            ("film.bin", Some(&text(&two))),
            ("other.bin", Some(&text(&film(3)))),
        ],
    );
    let taken = take(&mut copy);
    // The other was never here: nothing is missing.
    assert_eq!(taken.to_download, [Path::new("film.bin")]);
    assert_eq!((&taken.clashes[..], &taken.left), (&[][..], &None));
    assert_eq!(kind(&copy, "film.bin"), FileKind::Pointer(pointer(&two)));
    clean(&bench, &copy);
    // The old content is let go of: the host has it.
    tidy(&bench, &copy);
    put(&mut copy, "film.bin", &two);
    clean(&bench, &copy);

    // Undone, the old one is to be downloaded again.
    copy.put_back().unwrap();
    assert_eq!(
        kind(&copy, "film.bin"),
        FileKind::Pointer(pointer(&film(1)))
    );
    assert_eq!(kind(&copy, "other.bin"), FileKind::Ordinary);
    clean(&bench, &copy);
    tidy(&bench, &copy);
}

#[test]
fn a_large_file_changed_here_and_online_stops_all() {
    let bench = film_bench("large-both");
    let host = &bench.host;
    let mut copy = bench.open("main");
    put(&mut copy, "film.bin", &film(1));
    let mine = film(9);
    write(&copy, "film.bin", &mine);
    let before = state(&bench, &copy);
    let both = Err(Fault::Both("film.bin".into()));
    host.change(
        "Theirs",
        &[
            ("film.bin", Some(&text(&film(2)))),
            ("a.txt", Some(b"theirs\n")),
        ],
    );
    let incoming = look(&mut copy);
    let answer = copy.take(incoming, &sides(), &mut on);
    assert_eq!(answer.map(|_| ()), both);
    assert_eq!(copy.halfway(), None);
    assert_eq!(state(&bench, &copy), before);
    // Deleted online is the same: nobody else has it.
    host.change("Gone", &[("film.bin", None)]);
    let incoming = look(&mut copy);
    let answer = copy.take(incoming, &sides(), &mut on);
    assert_eq!(answer.map(|_| ()), Err(Fault::Both("film.bin".into())));
    assert_eq!(bytes(&copy, "film.bin"), mine);
    tidy(&bench, &copy);
}

#[test]
fn a_new_large_file_of_the_person_stays_where_it_is() {
    let bench = film_bench("large-new");
    let host = &bench.host;
    let mut copy = bench.open("main");
    let mine = film(9);
    write(&copy, "mine.bin", &mine);
    let lfs = [("mine.bin".to_owned(), Some(Why::Lfs))];
    assert_eq!(blocked(&copy), lfs);
    host.change("Theirs", &[("a.txt", Some(b"theirs\n"))]);
    let taken = take(&mut copy);
    assert_eq!((&taken.clashes[..], &taken.left), (&[][..], &None));
    copy.put_back().unwrap();
    copy.put_back().unwrap();
    assert_eq!(
        (bytes(&copy, "mine.bin"), blocked(&copy)),
        (mine.clone(), lfs.into())
    );
    // Another one arrives there.
    host.change("The same name", &[("mine.bin", Some(&text(&film(2))))]);
    let incoming = look(&mut copy);
    let answer = copy.take(incoming, &sides(), &mut on);
    assert_eq!(answer.map(|_| ()), Err(Fault::Both("mine.bin".into())));
    assert_eq!(bytes(&copy, "mine.bin"), mine);
    tidy(&bench, &copy);
}

#[test]
fn a_large_file_that_changed_its_name_online_keeps_its_content() {
    let bench = film_bench("large-renamed");
    let host = &bench.host;
    let mut copy = bench.open("main");
    put(&mut copy, "film.bin", &film(1));
    let one = text(&film(1));
    host.change(
        "In a folder",
        &[("film.bin", None), ("films/one.bin", Some(&one))],
    );
    let taken = take(&mut copy);
    assert_eq!(taken.to_download, Vec::<PathBuf>::new());
    assert_eq!(kind(&copy, "films/one.bin"), FileKind::Full);
    assert_eq!(bytes(&copy, "films/one.bin"), film(1));
    assert!(!copy.folder().join("film.bin").exists());
    clean(&bench, &copy);
    copy.put_back().unwrap();
    assert_eq!(bytes(&copy, "film.bin"), film(1));
    assert!(!copy.folder().join("films").exists());
    clean(&bench, &copy);
    tidy(&bench, &copy);
}

/// Files that are here in full: one moves, one changes its name, one is
/// deleted, one stays; and one of the person.
fn moved_bench(name: &str) -> (Bench, PathBuf) {
    let texts = [1, 2, 3, 4].map(|n| text(&content(n, 5000)));
    let bench = Bench::new(
        name,
        &[
            RULE,
            ("moved.bin", &texts[0]),
            ("named.bin", &texts[1]),
            ("gone.bin", &texts[2]),
            ("same.bin", &texts[3]),
            ("a.txt", b"a\n"),
        ],
    );
    let mut copy = bench.open("main");
    for (n, path) in ["moved.bin", "named.bin", "gone.bin", "same.bin"]
        .into_iter()
        .enumerate()
    {
        put(&mut copy, path, &content(n as u8 + 1, 5000));
    }
    write(&copy, "mine.txt", b"mine\n");
    bench.host.change(
        "All sorts",
        &[
            ("moved.bin", Some(&text(&content(5, 7000)))),
            ("named.bin", None),
            ("new/name.bin", Some(&texts[1])),
            ("gone.bin", None),
            ("a.txt", Some(b"theirs\n")),
        ],
    );
    (bench, closed(copy))
}

#[test]
fn a_taking_in_with_large_files_cut_at_any_step_ends_the_same() {
    let (bench, first) = moved_bench("large-cuts");
    cut_everywhere(&bench, &first, None, |copy, taken| {
        assert_eq!(taken.to_download, [Path::new("moved.bin")]);
        assert_eq!(bytes(copy, "new/name.bin"), content(2, 5000));
        assert_eq!(bytes(copy, "same.bin"), content(4, 5000));
        assert_eq!(bytes(copy, "moved.bin"), text(&content(5, 7000)));
        assert_eq!(blocked(copy), [("mine.txt".into(), None)]);
        tidy(&bench, copy);
    });
}

#[test]
fn a_taking_in_with_large_files_is_taken_back_from_any_step() {
    let (bench, first) = moved_bench("large-back");
    // The contents that left their place come back too.
    taken_back(&bench, &first, None);
}

#[test]
fn a_putting_back_with_large_files_cut_at_any_step_ends_the_same() {
    let (bench, first) = moved_bench("large-put");
    let mut copy = Copy::resume(&first).unwrap();
    take(&mut copy);
    copy.put_back().unwrap();
    let before = state(&bench, &copy);
    copy.put_back().unwrap();
    let after = state(&bench, &copy);
    let first = closed(copy);
    put_back_cut(&bench, &first, &after, &before);
}

#[test]
fn a_conflict_over_a_large_file_is_settled_without_losing_one() {
    let bench = film_bench("large-clash");
    let host = &bench.host;
    let mut copy = bench.open("main");
    put(&mut copy, "film.bin", &film(1));
    std::fs::remove_file(copy.folder().join("film.bin")).unwrap();
    host.change("Another", &[("film.bin", Some(&text(&film(2))))]);
    let taken = take(&mut copy);
    assert_eq!(clashes(&taken), [("film.bin", ClashKind::DeletedHere)]);
    // Something else is there now, that is only here.
    write(&copy, "film.bin", &film(9));
    let film_at = Path::new("film.bin");
    let both = Err(Fault::Both("film.bin".into()));
    assert_eq!(copy.choose(film_at, Side::Online), both);
    assert_eq!(copy.choose(film_at, Side::Mine), both);
    assert_eq!(bytes(&copy, "film.bin"), film(9));
    // The one that others had is not.
    write(&copy, "film.bin", &film(1));
    copy.choose(film_at, Side::Online).unwrap();
    assert_eq!(
        kind(&copy, "film.bin"),
        FileKind::Pointer(pointer(&film(2)))
    );
    clean(&bench, &copy);
    tidy(&bench, &copy);
}

#[test]
fn a_light_copy_has_large_files_too() {
    let (one, two) = (film(1), film(2));
    let bench = Bench::new(
        "large-light",
        &[
            RULE,
            ("app/a.txt", b"a\n"),
            ("app/film.bin", &text(&one)),
            ("docs/b.txt", b"b\n"),
            ("docs/film.bin", &text(&two)),
        ],
    );
    let mut copy = light(&bench, &["app"]);
    put(&mut copy, "app/film.bin", &one);
    clean(&bench, &copy);
    // One that is only online is neither here nor a pointer here.
    assert_eq!(kind(&copy, "docs/film.bin"), FileKind::Ordinary);
    let away = copy.put_large(Path::new("docs/film.bin"), &mut &two[..], &mut on);
    let gone = Err(Fault::ChangedMeanwhile("docs/film.bin".into()));
    assert_eq!(away, gone);

    bring(&mut copy, &[folder("docs"), file("README.md")]);
    put(&mut copy, "docs/film.bin", &two);
    clean(&bench, &copy);
    bench.host.change(
        "Theirs",
        &[
            ("app/a.txt", Some(b"theirs\n")),
            ("docs/film.bin", Some(&text(&film(3)))),
        ],
    );
    let taken = take(&mut copy);
    assert_eq!(taken.to_download, [Path::new("docs").join("film.bin")]);
    assert_eq!(bytes(&copy, "app/film.bin"), one);
    clean(&bench, &copy);
    copy = Copy::resume(&closed(copy)).unwrap();
    clean(&bench, &copy);
    tidy(&bench, &copy);
}

#[test]
fn a_large_file_that_vyron_did_not_put_stays_out_of_git() {
    let one = film(1);
    let bench = Bench::new(
        "large-unseen",
        &[RULE, ("app/a.txt", b"a\n"), ("docs/film.bin", &text(&one))],
    );
    let copy = light(&bench, &["app"]);
    // A program of the person wrote it, and the project was never asked what
    // it has there: it stays, out of Git.
    write(&copy, "docs/film.bin", &one);
    let mut copy = Copy::resume(&closed(copy)).unwrap();
    let unseen = [("docs/film.bin".to_owned(), Some(Why::Unseen))];
    assert_eq!(blocked(&copy), unseen);
    let host = &bench.host;
    host.change("Theirs", &[("app/a.txt", Some(b"theirs\n"))]);
    take(&mut copy);
    assert_eq!(bytes(&copy, "docs/film.bin"), one);
    assert_eq!(blocked(&copy), unseen);
    tidy(&bench, &copy);

    // It is what was asked for after: then it is known.
    std::fs::remove_file(copy.folder().join("docs/film.bin")).unwrap();
    bring(&mut copy, &[folder("docs")]);
    write(&copy, "docs/film.bin", &one);
    unchanged(&copy);
    // Git reads again what is as recent as its index: not for long.
    dated(
        &copy,
        "docs/film.bin",
        SystemTime::now() - Duration::from_secs(5),
    );
    clean(&bench, &copy);
    write(&copy, "docs/film.bin", &film(9));
    assert_eq!(blocked(&copy), [("docs/film.bin".into(), Some(Why::Lfs))]);
    tidy(&bench, &copy);
}

#[test]
fn a_copy_leaves_with_its_large_files_only_when_they_are_online() {
    let bench = film_bench("large-leave");
    let mut copy = bench.open("main");
    put(&mut copy, "film.bin", &film(1));
    // The marks of the index are lost: it is known all the same.
    touch(&copy, "film.bin");
    let dir = closed(copy);
    let index = dir.join("vyron-git/index");
    let before = std::fs::read(&index).unwrap();
    let copy = Copy::peek(&dir).unwrap();
    assert_eq!(copy.all_unpublished().unwrap(), Unpublished::default());
    assert_eq!(kind(&copy, "film.bin"), FileKind::Full);
    drop(copy);
    assert_eq!(std::fs::read(&index).unwrap(), before);

    let copy = Copy::resume(&dir).unwrap();
    // Git is told to not look at it.
    let hide = |copy: &Copy, how: &str| {
        by_hand(&bench, copy, &["update-index", how, "film.bin"]);
    };
    hide(&copy, "--assume-unchanged");
    assert_eq!(copy.all_unpublished().unwrap(), Unpublished::default());
    write(&copy, "film.bin", &film(9));
    let work = copy.all_unpublished().unwrap();
    assert_eq!(work.hidden, [Path::new("film.bin")]);
    hide(&copy, "--no-assume-unchanged");
    let work = copy.all_unpublished().unwrap();
    assert_eq!(work.files, [Path::new("film.bin")]);
    assert_eq!(removed(copy), Err(Fault::Unpublished));
    let copy = Copy::resume(&dir).unwrap();
    write(&copy, "film.bin", &film(1));
    tidy(&bench, &copy);
    removed(copy).unwrap();
    assert!(!dir.exists());
}

#[test]
fn a_download_waits_for_what_is_half_done() {
    let (bench, first) = moved_bench("large-half");
    let mut n = 6;
    let mut copy = loop {
        let dir = bench.place.0.join(format!("half-{n}"));
        copy_folder(&first, &dir);
        let mut copy = Copy::resume(&dir).unwrap();
        let incoming = look(&mut copy);
        copy.cut_after(n);
        let answer = copy.take(incoming, &sides(), &mut on);
        copy.cut_after(0);
        assert!(answer.is_err());
        if copy.halfway().is_some() {
            break copy;
        }
        n += 1;
    };
    let unfinished = Fault::Halfway(Halfway::Unfinished);
    let answer = copy.put_large(Path::new("moved.bin"), &mut &b""[..], &mut on);
    assert_eq!(answer, Err(unfinished));
}

/// The date of a file that is put does not make Git read it at each command.
#[test]
fn a_large_file_is_older_than_the_index_that_has_it() {
    let bench = film_bench("large-date");
    let mut copy = bench.open("main");
    put(&mut copy, "film.bin", &film(1));
    let date = std::fs::metadata(copy.folder().join("film.bin")).unwrap();
    let age = date.modified().unwrap().elapsed().unwrap();
    assert!(age > Duration::from_secs(5) && age < Duration::from_secs(3600));
    let differs = by_hand(&bench, &copy, &["diff-files", "--name-only"]);
    assert_eq!(differs, "");
}

/// Two files that are here in full, and that Git knows as unchanged.
fn two_films(name: &str) -> (Bench, Copy) {
    let (one, two) = (text(&content(1, 5000)), text(&content(2, 5000)));
    let bench = Bench::new(
        name,
        &[
            RULE,
            ("film.bin", &one),
            ("other.bin", &two),
            ("a.txt", b"a\n"),
        ],
    );
    let mut copy = bench.open("main");
    put(&mut copy, "film.bin", &content(1, 5000));
    put(&mut copy, "other.bin", &content(2, 5000));
    (bench, copy)
}

/// The person saves another film, once the bytes of the old one were read. Its
/// date is some seconds before that of the index, as if the others had taken
/// long to read: Git reads again what is of the same second.
fn save_meanwhile(moment: u32, dir: &Path) {
    if moment == 10 {
        let place = dir.join("app/film.bin");
        std::fs::write(&place, "the new film\n").unwrap();
        let mut open = std::fs::File::options();
        let file = open.write(true).open(place).unwrap();
        let date = SystemTime::now() - Duration::from_secs(5);
        file.set_modified(date).unwrap();
    }
}

#[test]
fn a_change_saved_while_git_is_told_of_large_files_is_seen() {
    let (bench, mut copy) = two_films("large-late");
    // Their dates changed: they are read again, then marked.
    for path in ["film.bin", "other.bin"] {
        dated(&copy, path, SystemTime::now() - Duration::from_secs(60));
    }
    let differs = |copy: &Copy| by_hand(&bench, copy, &["diff-files", "--name-only"]);
    assert_eq!(differs(&copy), "film.bin\nother.bin");
    copy.at_each_moment(save_meanwhile);
    copy.changed().unwrap();
    assert_eq!(read(&copy, "film.bin"), "the new film\n");
    // The other one did not move.
    assert_eq!(differs(&copy), "film.bin");
    let film = [("film.bin".to_owned(), Some(Why::Lfs))];
    assert_eq!(blocked(&copy), film);
    let dir = closed(copy);
    let copy = Copy::resume(&dir).unwrap();
    assert_eq!(blocked(&copy), film);
    let work = copy.all_unpublished().unwrap();
    assert_eq!(work.files, [Path::new("film.bin")]);
    assert_eq!(removed(copy), Err(Fault::Unpublished));
    assert!(dir.join("app/film.bin").is_file());
}

#[test]
fn a_change_saved_at_the_end_of_a_taking_in_is_seen() {
    let (bench, mut copy) = two_films("large-late-take");
    clean(&bench, &copy);
    let theirs: (&str, Option<&[u8]>) = ("a.txt", Some(b"theirs\n"));
    bench.host.change("Theirs", &[theirs]);
    let incoming = look(&mut copy);
    copy.at_each_moment(save_meanwhile);
    copy.take(incoming, &sides(), &mut on).unwrap();
    assert_eq!(read(&copy, "film.bin"), "the new film\n");
    assert_eq!(read(&copy, "a.txt"), "theirs\n");
    let differs = by_hand(&bench, &copy, &["diff-files", "--name-only"]);
    assert_eq!(differs, "film.bin");
    let film = [("film.bin".to_owned(), Some(Why::Lfs))];
    assert_eq!(blocked(&copy), film);
    let copy = Copy::resume(&closed(copy)).unwrap();
    assert_eq!(blocked(&copy), film);
    assert_eq!(removed(copy), Err(Fault::Unpublished));
}

/// The size Git knows of a file: 0 when it has to read it.
fn known_size(bench: &Bench, copy: &Copy, path: &str) -> u64 {
    let said = by_hand(bench, copy, &["ls-files", "--debug", "--", path]);
    let words: Vec<&str> = said.split_whitespace().collect();
    let at = words.iter().position(|word| *word == "size:").unwrap();
    words[at + 1].parse().unwrap()
}

#[test]
fn a_large_file_of_the_person_is_not_read_whole_at_each_look() {
    let bench = film_bench("large-look");
    let host = &bench.host;
    let mut copy = bench.open("main");
    put(&mut copy, "film.bin", &film(1));
    let mine = film(9);
    write(&copy, "film.bin", &mine);
    let lfs = [("film.bin".to_owned(), Some(Why::Lfs))];
    host.change("Theirs", &[("a.txt", Some(b"theirs\n"))]);
    take(&mut copy);
    let is_told = |copy: &Copy| {
        assert_ne!(known_size(&bench, copy, "film.bin"), 0);
        assert_eq!(blocked(copy), lfs);
        assert_eq!(by_hand(&bench, copy, &["status", "--short"]), " M film.bin");
        assert_eq!(bytes(copy, "film.bin"), mine);
    };
    is_told(&copy);
    copy.put_back().unwrap();
    is_told(&copy);
    copy.put_back().unwrap();
    is_told(&copy);
    // As the project has it again, it is so for Git too.
    write(&copy, "film.bin", &film(1));
    let date = SystemTime::now() - Duration::from_secs(60);
    dated(&copy, "film.bin", date);
    clean(&bench, &copy);
    tidy(&bench, &copy);
}

const PICTURE_APART: (&str, &[u8]) = (".gitattributes", b"picture.bin filter=lfs -text\n");

/// A picture that others keep apart from now on, with a new content, and a
/// film that they do not any more; and a file of the person.
fn swapped_bench(name: &str) -> (Bench, PathBuf) {
    let rule: (&str, &[u8]) = (".gitattributes", b"film.bin filter=lfs -text\n");
    let picture = content(1, 5000);
    let bench = Bench::new(
        name,
        &[
            rule,
            ("picture.bin", &picture),
            ("film.bin", &text(&content(2, 5000))),
            ("a.txt", b"a\n"),
        ],
    );
    let mut copy = bench.open("main");
    put(&mut copy, "film.bin", &content(2, 5000));
    write(&copy, "mine.txt", b"mine\n");
    let (rule, new) = PICTURE_APART;
    bench.host.change(
        "Kept apart",
        &[
            (rule, Some(new)),
            ("picture.bin", Some(&text(&content(3, 6000)))),
            ("film.bin", Some(&content(4, 6000))),
            ("a.txt", Some(b"theirs\n")),
        ],
    );
    (bench, closed(copy))
}

fn is_swapped(bench: &Bench, copy: &Copy) {
    let new = pointer(&content(3, 6000));
    assert_eq!(kind(copy, "picture.bin"), FileKind::Pointer(new));
    assert_eq!(kind(copy, "film.bin"), FileKind::Ordinary);
    assert_eq!(bytes(copy, "film.bin"), content(4, 6000));
    assert_eq!(blocked(copy), [("mine.txt".into(), None)]);
    tidy(bench, copy);
}

#[test]
fn a_file_that_others_keep_apart_from_now_on_follows_them() {
    let (bench, first) = swapped_bench("large-swap");
    let mut copy = Copy::resume(&first).unwrap();
    let taken = take(&mut copy);
    let files = [".gitattributes", "a.txt", "film.bin", "picture.bin"];
    let files = files.map(PathBuf::from);
    let mut told = taken.files.clone();
    told.sort();
    assert_eq!(told, files);
    assert_eq!(taken.clashes, []);
    // The picture was here, and only its small text is.
    assert_eq!(taken.to_download, [Path::new("picture.bin")]);
    is_swapped(&bench, &copy);

    copy.put_back().unwrap();
    assert_eq!(bytes(&copy, "picture.bin"), content(1, 5000));
    let old = pointer(&content(2, 5000));
    assert_eq!(kind(&copy, "film.bin"), FileKind::Pointer(old));
    assert_eq!(blocked(&copy), [("mine.txt".into(), None)]);
    copy.put_back().unwrap();
    is_swapped(&bench, &copy);

    put(&mut copy, "picture.bin", &content(3, 6000));
    let again = [
        ("picture.bin", &text(&content(5, 7000))[..]),
        ("film.bin", &content(6, 7000)[..]),
    ];
    let again = again.map(|(path, content)| (path, Some(content)));
    bench.host.change("Again", &again);
    let taken = take(&mut copy);
    assert_eq!(taken.to_download, [Path::new("picture.bin")]);
    assert_eq!(bytes(&copy, "film.bin"), content(6, 7000));
    assert_eq!(blocked(&copy), [("mine.txt".into(), None)]);
}

#[test]
fn a_file_that_others_keep_apart_follows_them_from_any_step() {
    let (bench, first) = swapped_bench("large-swap-cuts");
    cut_everywhere(&bench, &first, None, |copy, taken| {
        assert_eq!(taken.to_download, [Path::new("picture.bin")]);
        is_swapped(&bench, copy);
    });
    taken_back(&bench, &first, None);
    let mut copy = Copy::resume(&first).unwrap();
    take(&mut copy);
    let after = state(&bench, &copy);
    let other = bench.place.0.join("other");
    let first = closed(copy);
    copy_folder(&first, &other);
    let mut copy = Copy::resume(&other).unwrap();
    copy.put_back().unwrap();
    let before = state(&bench, &copy);
    copy_gone(copy);
    put_back_cut(&bench, &first, &after, &before);
}

#[test]
fn a_file_changed_here_and_kept_apart_online_is_settled_either_way() {
    let picture = content(1, 5000);
    for (n, (old, mine)) in [
        (&picture[..], &content(2, 5200)[..]),
        (b"one line\nnext\n", b"my line\nnext\n"),
    ]
    .into_iter()
    .enumerate()
    {
        let bench = Bench::new(
            &format!("large-apart-{n}"),
            &[("picture.bin", old), ("a.txt", b"a\n")],
        );
        let host = &bench.host;
        let theirs = content(3, 6000);
        let first = closed(bench.open("main"));
        let (rule, apart) = PICTURE_APART;
        host.change(
            "Kept apart",
            &[(rule, Some(apart)), ("picture.bin", Some(&text(&theirs)))],
        );
        let at = Path::new("picture.bin");
        let settle = |name: &str| {
            let dir = bench.place.0.join(name);
            copy_folder(&first, &dir);
            let mut copy = Copy::resume(&dir).unwrap();
            write(&copy, "picture.bin", mine);
            let taken = take(&mut copy);
            assert_eq!(clashes(&taken), [("picture.bin", ClashKind::Whole)]);
            copy
        };
        let publishes = |copy: &mut Copy, name: &str| {
            write(copy, "a.txt", b"mine\n");
            let sent = copy.review(&["a.txt".into()], &[], "Mine", new(name));
            assert!(sent.is_ok(), "{:?}", sent.err());
        };

        // The undoing is there while nothing was chosen.
        let mut copy = settle("undone");
        copy.put_back().unwrap();
        assert_eq!(bytes(&copy, "picture.bin"), mine);
        assert_eq!(blocked(&copy), [("picture.bin".into(), None)]);

        // Its own version stays, and cannot leave as any other file.
        let mut copy = settle("mine");
        copy.choose(at, Side::Mine).unwrap();
        assert_eq!(bytes(&copy, "picture.bin"), mine);
        assert_eq!(copy.clashes().unwrap(), []);
        assert_eq!(blocked(&copy), [("picture.bin".into(), Some(Why::Lfs))]);
        assert_ne!(known_size(&bench, &copy, "picture.bin"), 0);
        publishes(&mut copy, "one");
        copy.put_back().unwrap();
        assert_eq!(bytes(&copy, "picture.bin"), mine);
        copy.put_back().unwrap();
        assert_eq!(bytes(&copy, "picture.bin"), mine);
        assert_eq!(copy.clashes().unwrap(), []);

        // The one online comes. What the person wrote since is aside too.
        let mut copy = settle("online");
        write(&copy, "picture.bin", b"since\n");
        copy.choose(at, Side::Online).unwrap();
        assert_eq!(
            kind(&copy, "picture.bin"),
            FileKind::Pointer(pointer(&theirs))
        );
        assert_eq!(aside(&bench, &copy, "1", "picture.bin"), mine);
        assert_eq!(aside(&bench, &copy, "2", "picture.bin"), b"since\n");
        clean(&bench, &copy);
        put(&mut copy, "picture.bin", &theirs);
        clean(&bench, &copy);
        publishes(&mut copy, "two");
        tidy(&bench, &copy);
    }
}

/// Two files with the same content, and others that rename both.
fn twins_bench(name: &str) -> (Bench, PathBuf) {
    let twin = content(1, 5000);
    let same = text(&twin);
    let bench = Bench::new(
        name,
        &[
            RULE,
            ("x/a.bin", &same),
            ("x/b.bin", &same),
            ("x/c.bin", &same),
            ("moved.bin", &same),
        ],
    );
    let mut copy = bench.open("main");
    for path in ["x/a.bin", "x/b.bin", "moved.bin"] {
        put(&mut copy, path, &twin);
    }
    write(&copy, "mine.txt", b"mine\n");
    bench.host.change(
        "Another folder",
        &[
            ("x/a.bin", None),
            ("x/b.bin", None),
            ("y/a.bin", Some(&same)),
            ("y/b.bin", Some(&same)),
            ("moved.bin", Some(&text(&content(2, 5000)))),
        ],
    );
    (bench, closed(copy))
}

#[test]
fn files_with_one_content_that_change_their_names_keep_it_all() {
    let (bench, first) = twins_bench("large-twins");
    let twin = content(1, 5000);
    let is_whole = |copy: &Copy| {
        assert_eq!(bytes(copy, "y/a.bin"), twin);
        assert_eq!(bytes(copy, "y/b.bin"), twin);
        // It was not here, and still is not.
        let not_here = FileKind::Pointer(pointer(&twin));
        assert_eq!(kind(copy, "x/c.bin"), not_here);
        assert_eq!(blocked(copy), [("mine.txt".into(), None)]);
        tidy(&bench, copy);
    };
    cut_everywhere(&bench, &first, None, |copy, taken| {
        // Its old content went to the others: it has a new one all the same.
        assert_eq!(taken.to_download, [Path::new("moved.bin")]);
        is_whole(copy);
    });
    taken_back(&bench, &first, None);
    let mut copy = Copy::resume(&first).unwrap();
    take(&mut copy);
    // They are not two names of one file.
    let place = copy.folder().join("y/a.bin");
    let mut open = std::fs::File::options();
    let mut file = open.append(true).open(place).unwrap();
    std::io::Write::write_all(&mut file, b"more").unwrap();
    drop(file);
    assert_eq!(bytes(&copy, "y/b.bin"), twin);
    assert_eq!(
        blocked(&copy),
        [
            ("mine.txt".to_owned(), None),
            ("y/a.bin".to_owned(), Some(Why::Lfs)),
        ]
    );
}
