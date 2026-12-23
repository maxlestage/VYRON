//! The history of a copy, brought when the person asks for it.

use super::back::closed;
use super::take::{State, look, sides, state, take, write};
use super::*;
use vyron_git::online::{History, How};

/// How many commits lead to `name`.
fn count(bench: &Bench, copy: &Copy, name: &str) -> String {
    by_hand(bench, copy, &["rev-list", "--count", name])
}

/// A host with five commits.
fn bench(name: &str) -> Bench {
    let bench = Bench::new(name, &[("a.txt", b"0\n"), ("b.txt", b"b\n")]);
    for n in 1..4 {
        let text = format!("{n}\n");
        bench
            .host
            .change("More", &[("a.txt", Some(text.as_bytes()))]);
    }
    bench
}

/// The branch made again online, from the commit before the last one.
fn redone(bench: &Bench) {
    bench.host.git(&["reset", "-q", "--hard", "HEAD~1"]);
    bench.host.write("a.txt", Some(b"redone\n"));
    bench.host.commit("Redone");
    bench.host.rewrite("main");
}

/// The host throws away what no branch leads to.
fn thrown_away(bench: &Bench) {
    let host = &bench.host;
    host.says(&["reflog", "expire", "--expire=now", "--all"]);
    host.says(&["gc", "-q", "--prune=now"]);
}

/// The copy as it was, but for the history: nothing of the work is there.
fn same(bench: &Bench, copy: &Copy, before: &State) {
    assert_eq!(state(bench, copy), *before);
    let left = by_hand(bench, copy, &["for-each-ref", "refs/vyron"]);
    assert_eq!(left.lines().count(), 1, "{left}");
}

fn bring(copy: &Copy) -> Result<History, Fault> {
    copy.bring_history(&Access::Own, &mut on)
}

#[test]
fn the_history_comes_whole() {
    let bench = bench("history");
    let copy = bench.open("main");
    write(&copy, "a.txt", b"mine\n");
    write(&copy, "new.txt", b"new\n");
    by_hand(&bench, &copy, &["add", "new.txt"]);
    by_hand(&bench, &copy, &["tag", "mine"]);
    bench.host.git(&["tag", "theirs"]);
    bench.host.send("theirs");
    let (before, work) = (state(&bench, &copy), copy.unpublished().unwrap());
    assert!(!copy.has_history().unwrap());
    assert_eq!(count(&bench, &copy, "HEAD"), "1");
    let mut steps = 0;
    let answer = copy.bring_history(&Access::Own, &mut |_| {
        steps += 1;
        true
    });
    assert_eq!(answer, Ok(History::Whole));
    assert!(steps > 0 && copy.has_history().unwrap());
    assert_eq!(count(&bench, &copy, "HEAD"), "5");
    assert_eq!(count(&bench, &copy, "refs/vyron/base"), "5");
    same(&bench, &copy, &before);
    // Past commits are no work of the person, nor is a tag of the host here.
    assert_eq!(copy.unpublished().unwrap(), work);
    assert_eq!(by_hand(&bench, &copy, &["tag"]), "mine");
    // Files of the past are here: nothing is asked of the network later.
    let old = by_hand(&bench, &copy, &["show", "HEAD~2:a.txt"]);
    assert_eq!(old, "1");
    // Once more: the host is not even asked.
    let answer = copy.bring_history(&Access::Own, &mut |_| panic!("asked"));
    assert_eq!(answer, Ok(History::Whole));
    let copy = Copy::resume(&closed(copy)).unwrap();
    assert!(copy.has_history().unwrap());
}

#[test]
fn the_history_of_a_branch_redone_or_gone() {
    // Redone, and the host still has the old commit.
    let one = bench("redone");
    let copy = one.open("main");
    let before = state(&one, &copy);
    redone(&one);
    assert_eq!(bring(&copy), Ok(History::Whole));
    assert_eq!(count(&one, &copy, "HEAD"), "5");
    same(&one, &copy, &before);

    // Redone, and thrown away.
    let two = bench("thrown");
    let mut copy = two.open("main");
    let before = state(&two, &copy);
    redone(&two);
    thrown_away(&two);
    assert_eq!(bring(&copy), Ok(History::Cut));
    assert!(!copy.has_history().unwrap());
    assert_eq!(count(&two, &copy, "HEAD"), "1");
    same(&two, &copy, &before);
    // Once brought up to date, it can be had.
    let incoming = look(&mut copy);
    assert_eq!(incoming.how, How::Rewritten);
    copy.take(incoming, &sides(), &mut on).unwrap();
    assert_eq!(bring(&copy), Ok(History::Whole));
    assert_eq!(count(&two, &copy, "HEAD"), "5");

    // Deleted: the commit is asked by its name.
    let three = bench("deleted");
    three.host.git(&["push", "-q", "../app.git", "main:other"]);
    let copy = three.open("other");
    let before = state(&three, &copy);
    three.host.says(&["update-ref", "-d", "refs/heads/other"]);
    assert_eq!(bring(&copy), Ok(History::Whole));
    assert_eq!(count(&three, &copy, "HEAD"), "5");
    same(&three, &copy, &before);
}

#[test]
fn a_branch_gone_with_its_commits_is_told() {
    let bench = bench("nothing-left");
    bench.host.git(&["switch", "-q", "-c", "side"]);
    bench.host.write("a.txt", Some(b"side\n"));
    bench.host.commit("Side");
    bench.host.send("side");
    let copy = bench.open("side");
    bench.host.says(&["update-ref", "-d", "refs/heads/side"]);
    thrown_away(&bench);
    let before = state(&bench, &copy);
    assert_eq!(bring(&copy), Ok(History::Cut));
    same(&bench, &copy, &before);
}

#[test]
fn a_history_stopped_or_failed_changes_nothing() {
    if !can_serve() {
        return;
    }
    let bench = bench("history-fails");
    // Nothing makes it smaller: half of the answer already holds files.
    let mut seed = 7u64;
    let noise: Vec<u8> = std::iter::repeat_with(|| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 32) as u32
    })
    .take(200_000)
    .flat_map(u32::to_le_bytes)
    .collect();
    bench.host.change("Large", &[("large.bin", Some(&noise))]);
    bench.host.change("Small", &[("large.bin", None)]);
    let (server, address, access) = served(&bench.host);
    let copy = Copy::open(&bench.place.0, &address, "main", &access, &mut on).unwrap();
    ready(&copy);
    let before = state(&bench, &copy);
    let git = copy.dir().join("vyron-git");
    let nothing_left = |copy: &Copy| {
        assert!(!copy.has_history().unwrap());
        assert!(!git.join("shallow.lock").exists());
        let pack = files_of(&git.join("objects/pack"));
        let half = |p: &PathBuf| p.file_name().unwrap().to_string_lossy().starts_with("tmp_");
        assert!(!pack.iter().any(half), "{pack:?}");
        same(&bench, copy, &before);
    };
    // Stopped at once, then in the middle.
    let answer = copy.bring_history(&access, &mut |_| false);
    assert_eq!(answer, Err(Fault::Cancelled));
    nothing_left(&copy);
    server.set(Mood::Stalls);
    let start = std::time::Instant::now();
    // Git does not tell that it receives so few files: the time does.
    let given = server.given();
    let answer = copy.bring_history(&access, &mut |_| {
        server.given() < given + 500_000 || start.elapsed().as_secs() < 2
    });
    assert_eq!(answer, Err(Fault::Cancelled));
    nothing_left(&copy);
    // No answer; then a host that wants to know who asks.
    server.set(Mood::Down);
    let answer = copy.bring_history(&access, &mut on);
    assert!(matches!(answer, Err(Fault::Network(_))), "{answer:?}");
    nothing_left(&copy);
    server.set(Mood::Good);
    let other = Access::token(&address, None, Secret::new("not-this-one").unwrap()).unwrap();
    let answer = copy.bring_history(&other, &mut on);
    assert_eq!(answer, Err(Fault::SignIn));
    nothing_left(&copy);
    // Another Git at work in it is left alone, but for one that is dead.
    std::fs::write(git.join("shallow.lock"), "").unwrap();
    let answer = copy.bring_history(&access, &mut on);
    assert!(matches!(answer, Err(Fault::Used(_))), "{answer:?}");
    assert!(git.join("shallow.lock").exists());
    let copy = Copy::resume(&closed(copy)).unwrap();
    nothing_left(&copy);
    assert_eq!(copy.bring_history(&access, &mut on), Ok(History::Whole));
    assert_eq!(count(&bench, &copy, "HEAD"), "7");
    no_token_in(copy.dir());
}

#[test]
fn bringing_in_after_the_history_keeps_it() {
    let bench = bench("history-stays");
    let mut copy = bench.open("main");
    // An old commit, kept aside, has lost its past for ever.
    write(&copy, "b.txt", b"mine\n");
    redone(&bench);
    thrown_away(&bench);
    take(&mut copy);
    assert_eq!(bring(&copy), Ok(History::Whole));
    let shallow = ["rev-parse", "--is-shallow-repository"];
    assert_eq!(by_hand(&bench, &copy, &shallow), "true");
    assert_eq!(count(&bench, &copy, "HEAD"), "5");
    for (n, wanted) in [(1, "6"), (2, "7")] {
        let text = format!("later {n}\n");
        bench
            .host
            .change("Later", &[("a.txt", Some(text.as_bytes()))]);
        let incoming = look(&mut copy);
        assert_eq!(incoming.how, How::Follows);
        assert_eq!(incoming.commits.len(), 1);
        copy.take(incoming, &sides(), &mut on).unwrap();
        assert!(copy.has_history().unwrap());
        assert_eq!(count(&bench, &copy, "HEAD"), wanted);
    }
    assert_eq!(names(&copy.changed().unwrap()), [Path::new("b.txt")]);
}

#[test]
fn publishing_with_the_history_works() {
    let bench = bench("history-publish");
    let mut copy = bench.open("main");
    assert_eq!(bring(&copy), Ok(History::Whole));
    write(&copy, "b.txt", b"one\n");
    done(publish(&mut copy, "One", Target::Current, &Access::Own));
    write(&copy, "b.txt", b"two\n");
    done(publish(&mut copy, "Two", new("fix"), &Access::Own));
    assert_eq!(bench.host.says(&["rev-list", "--count", "main"]), "6");
    assert_eq!(bench.host.says(&["rev-list", "--count", "fix"]), "7");
    assert!(copy.has_history().unwrap());
    assert_eq!(count(&bench, &copy, "HEAD"), "7");
    removed(copy).unwrap();
}
