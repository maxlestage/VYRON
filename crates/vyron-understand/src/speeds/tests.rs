//! What is told from chance, and what is not.

use super::*;
use std::time::Duration;

fn runs(state: &str, times: &[u64]) -> Vec<Taken> {
    let run = |time: &u64| Taken {
        command: "bench".into(),
        state: state.into(),
        time: time * 1000,
        ..Taken::default()
    };
    times.iter().map(run).collect()
}

fn compared(all: &[&[u64]]) -> Option<Compared> {
    let all = all.iter().enumerate();
    let all: Vec<Taken> = all
        .flat_map(|(n, times)| runs(&format!("c{n}:0"), times))
        .collect();
    compare(&states(&all, "bench"))
}

fn worse(found: Option<Compared>) -> Option<(usize, i64)> {
    match found {
        Some(Compared::Changed(all)) if all[0].is_worse() => Some((all[0].since, all[0].part())),
        _ => None,
    }
}

/// The numbers of a generator that always gives the same ones.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as f64 / (1u64 << 31) as f64
    }

    /// A time as a busy computer gives them: never far below the usual, now
    /// and then far above.
    fn time(&mut self, usual: f64) -> u64 {
        let late = if self.next() < 0.1 {
            self.next() * 0.8
        } else {
            0.0
        };
        (usual * (0.97 + self.next() * 0.08 + late)) as u64
    }
}

#[test]
fn a_slowdown_is_told_and_a_run_that_lasted_is_not() {
    let before: &[u64] = &[900, 100, 102, 101, 105, 103, 104, 101];
    // The first run of each state compiles: it says nothing.
    let slow = compared(&[before, &[2000, 130, 131, 133, 129, 135, 130, 400]]);
    assert_eq!(worse(slow), Some((0, 28)));
    let quick = compared(&[before, &[2000, 80, 81, 82, 83, 79, 81, 80]]);
    let Some(Compared::Changed(quick)) = quick else {
        panic!("{quick:?}");
    };
    assert!(!quick[0].is_worse() && quick[0].part() == -21);
    // One that lasted, all of them a little longer: no change.
    for now in [
        [9, 101, 102, 400, 100, 104, 300, 101],
        [9, 107, 108, 106, 109, 107, 107, 108],
    ] {
        assert_eq!(
            compared(&[before, &now]),
            Some(Compared::Alike(0)),
            "{now:?}"
        );
    }
    // Next to nothing, even if it is three times as much.
    let tiny = compared(&[&[1; 8], &[3; 8]]);
    assert_eq!(tiny, Some(Compared::Alike(0)));
}

#[test]
fn nothing_is_said_before_there_are_enough_runs() {
    let enough: &[u64] = &[100; 8];
    assert_eq!(compared(&[]), None);
    assert_eq!(compared(&[enough]), Some(Compared::Alone));
    assert_eq!(compared(&[enough, &[200]]), Some(Compared::TooFew(7)));
    assert_eq!(compared(&[enough, &[200; 7]]), Some(Compared::TooFew(1)));
    assert_eq!(compared(&[&[100; 3], enough]), Some(Compared::Alone));
    // What ran too little in between hides nothing.
    let three = compared(&[enough, &[100, 100], &[200; 8]]);
    assert_eq!(worse(three), Some((0, 100)));
    assert_eq!(State::default().missing(), NEEDED + 1);
}

#[test]
fn what_grows_a_little_each_time_is_told_until_it_is_said_to_be_meant() {
    let state = |n: usize| [100 + 6 * n as u64; 8];
    let all: Vec<Taken> = (0..4)
        .flat_map(|n| runs(&format!("c{n}:0"), &state(n)))
        .collect();
    let after = |n: usize| worse(compare(&states(&all[..n * 8], "bench")));
    assert_eq!([after(2), after(3)], [None, Some((0, 12))]);
    // Compared with the best, and not with the one before.
    assert_eq!(after(4), Some((0, 18)));
    let mut all = all;
    all.last_mut().unwrap().meant = true;
    let kept = states(&all, "bench");
    assert_eq!((kept.len(), compare(&kept)), (1, Some(Compared::Alone)));
    // It is compared from there.
    all.extend(runs("c4:0", &[150; 8]));
    assert_eq!(worse(compare(&states(&all, "bench"))), Some((0, 27)));
}

#[test]
fn memory_is_compared_when_it_was_seen() {
    let with = |state: &str, memory: [u64; 8]| {
        let mut all = runs(state, &[100; 8]);
        let each = all.iter_mut().zip(memory);
        each.for_each(|(run, mb)| run.memory = mb << 20);
        all
    };
    let two = |now| {
        let all = [
            with("a:0", [90, 50, 51, 52, 50, 51, 50, 52]),
            with("b:0", now),
        ]
        .concat();
        compare(&states(&all, "bench"))
    };
    let more = two([1, 80, 81, 82, 80, 81, 80, 82]);
    let Some(Compared::Changed(more)) = more else {
        panic!("{more:?}");
    };
    assert_eq!((more[0].what, more[0].part()), (What::Memory, 59));
    // Too short to be seen most of the time: nothing is made up.
    assert_eq!(two([0, 0, 0, 80, 81, 0, 80, 0]), Some(Compared::Alike(0)));
}

/// Two thousand times the same command, with the noise of a computer that
/// does something else now and then: a word once in a thousand at the most. Slowed down by a fifth, it is nearly always found.
#[test]
fn ordinary_noise_raises_no_alarm() {
    let mut dice = Dice(7);
    let mut count = |slower: f64| {
        let mut eight = |usual: f64| -> Vec<u64> { (0..8).map(|_| dice.time(usual)).collect() };
        let twice = |_: &usize| {
            let (before, now) = (eight(1000.0), eight(1000.0 * slower));
            worse(compared(&[&before, &now])).is_some()
        };
        (0..2000).filter(twice).count()
    };
    let (same, slowed) = (count(1.0), count(1.2));
    assert!(same <= 2 && slowed > 1700, "{same} {slowed}");
}

#[test]
fn a_rank_is_as_rare_as_the_tables_say() {
    // The table of Mann and Whitney: 5 and 5, one chance in 252.
    let all = ways(5, 5);
    assert_eq!((all.len(), all.iter().sum::<f64>()), (26, 252.0));
    assert_eq!((all[25], all[24], all[23]), (1.0, 1.0, 2.0));
    assert_eq!(ways(10, 10).iter().sum::<f64>(), 184_756.0);
    assert!(above(&[1, 2, 3, 4, 5], &[6, 7, 8, 9, 10]));
    assert!(!above(&[1, 2, 3, 4, 7], &[5, 6, 8, 9, 6]));
    assert!(!above(&[5; 5], &[5; 5]));
}

#[test]
fn a_state_says_its_commit_and_whether_it_had_changes() {
    let none = format!("{:016x}", test_radar::fnv(&[]));
    let clean = format!("0123456789ab:{none}");
    let state = |state: &str| State {
        state: state.into(),
        ..State::default()
    };
    assert_eq!(state(&clean).commit(), "0123456");
    assert!(!state(&clean).changed());
    assert!(state("0123456789ab:00").changed() && state(&format!("{clean}:9")).changed());
    // What a command makes is no change of the code.
    assert!(same_code(&clean, &format!("{clean}:9")));
    assert!(!same_code(&clean, "0123456789ab:00"));
}

#[test]
fn runs_are_kept_without_their_secrets_and_a_strange_file_is_left_alone() {
    let dir = std::env::temp_dir().join(format!("vyron-speeds-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let history = History {
        file: dir.join("runs.jsonl"),
    };
    let summary = Summary {
        wall: Duration::from_millis(12),
        peak_memory: 5,
        ..Summary::default()
    };
    let key = format!(
        "AWS_SECRET_ACCESS_KEY={} make",
        "wJalrXUtnFEMI/K7MDENG/bPxRfiCYNORAPETIT12"
    );
    let run = Taken::new(&key, Some("a:0".into()), &summary);
    assert!(!run.command.contains("wJalr"), "{}", run.command);
    assert_eq!((run.time, run.memory), (12_000, 5));
    history.add(run.clone()).unwrap();
    assert_eq!(history.read().unwrap(), std::slice::from_ref(&run));
    // It is found by the command as it is typed.
    assert_eq!(states(&history.read().unwrap(), &key).len(), 1);
    history.meant("other", false).unwrap();
    assert!(!history.read().unwrap()[0].meant);
    history.meant(&key, false).unwrap();
    assert!(history.read().unwrap()[0].meant);
    // What ran in the container is apart.
    let there = Taken {
        contained: true,
        ..run.clone()
    };
    history.add(there).unwrap();
    history.meant(&key, true).unwrap();
    let kept = history.read().unwrap();
    assert!(kept.iter().all(|r| r.meant) && kept[1].contained);
    history.clear().unwrap();
    history.clear().unwrap();
    assert!(history.read().unwrap().is_empty());
    std::fs::write(&history.file, [0xff, 0xfe]).unwrap();
    assert!(history.add(run).is_err());
    assert_eq!(std::fs::read(&history.file).unwrap(), [0xff, 0xfe]);
    std::fs::remove_dir_all(&dir).unwrap();
}
