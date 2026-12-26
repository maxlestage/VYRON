//! The one rule: its table, and what holds for every wish there is.

mod cases;

use cases::{ACTORS, CASES};
use vyron_platform_core::permission::{
    Actor, Answer, Backup, Lock, Place, Target, Why, Wish, decide, refusal,
};

const PLACES: [Place; 5] = [
    Place::Project,
    Place::Outside,
    Place::Git,
    Place::Copies,
    Place::Online,
];
const LOCKS: [Lock; 3] = [Lock::Free, Lock::Pattern, Lock::Disk];
const BACKUPS: [Backup; 4] = [Backup::Kept, Backup::None, Backup::Later, Backup::Reviewed];
const WHYS: [Why; 13] = [
    Why::NotTrusted,
    Why::NotWritten,
    Why::Outside,
    Why::Git,
    Why::Copies,
    Why::Online,
    Why::ReadOnly,
    Why::Private,
    Why::RunsCode,
    Why::NoCopy,
    Why::Command,
    Why::System,
    Why::Network,
];
const BOTH: [bool; 2] = [false, true];

/// Every wish there is.
fn wishes() -> Vec<Wish> {
    let mut all = Vec::new();
    for place in PLACES {
        for private in BOTH {
            all.push(Wish::Read { place, private });
            for lock in LOCKS {
                for runs_code in BOTH {
                    let target = Target {
                        place,
                        lock,
                        private,
                        runs_code,
                    };
                    for backup in BACKUPS {
                        all.push(Wish::Write(target, backup));
                        all.push(Wish::Delete(target, backup));
                    }
                }
            }
        }
    }
    for private in BOTH {
        all.push(Wish::Network { system: private });
        for stays_here in BOTH {
            all.push(Wish::Send {
                private,
                stays_here,
            });
        }
    }
    for trusted in BOTH {
        for late in BOTH {
            for at_risk in BOTH {
                all.push(Wish::Run {
                    trusted,
                    late,
                    at_risk,
                });
            }
        }
    }
    all
}

/// The same wishes with one more thing against them.
fn worse(wish: Wish) -> Vec<Wish> {
    let targets = |target: Target| {
        let mut all = vec![
            Target {
                private: true,
                ..target
            },
            Target {
                runs_code: true,
                ..target
            },
        ];
        if target.lock == Lock::Free {
            all.push(Target {
                lock: Lock::Pattern,
                ..target
            });
        }
        all.push(Target {
            lock: Lock::Disk,
            ..target
        });
        if target.place == Place::Project {
            all.extend(PLACES.map(|place| Target { place, ..target }));
        }
        all
    };
    match wish {
        Wish::Read { place, private } => {
            let mut all = vec![Wish::Read {
                place,
                private: true,
            }];
            if place == Place::Project {
                all.extend(PLACES.map(|place| Wish::Read { place, private }));
            }
            all
        }
        Wish::Write(target, backup) => {
            let mut all: Vec<_> = (targets(target).into_iter())
                .map(|target| Wish::Write(target, backup))
                .collect();
            all.push(Wish::Write(target, Backup::None));
            all
        }
        Wish::Delete(target, backup) => {
            let mut all: Vec<_> = (targets(target).into_iter())
                .map(|target| Wish::Delete(target, backup))
                .collect();
            all.push(Wish::Delete(target, Backup::None));
            all
        }
        Wish::Send {
            private,
            stays_here,
        } => vec![
            Wish::Send {
                private: true,
                stays_here,
            },
            Wish::Send {
                private,
                stays_here: false,
            },
        ],
        Wish::Network { .. } => vec![Wish::Network { system: true }],
        Wish::Run {
            trusted,
            late,
            at_risk,
        } => vec![
            Wish::Run {
                trusted: false,
                late,
                at_risk,
            },
            Wish::Run {
                trusted,
                late: true,
                at_risk,
            },
            Wish::Run {
                trusted,
                late,
                at_risk: true,
            },
        ],
    }
}

fn strictness(answer: Answer) -> u8 {
    match answer {
        Answer::Allowed => 0,
        Answer::Ask(_) => 1,
        Answer::Refused(_) => 2,
    }
}

#[test]
fn each_case_has_its_answer() {
    assert_eq!(ACTORS, Actor::ALL);
    let wrong: Vec<_> = (CASES.iter())
        .flat_map(|case| ACTORS.into_iter().zip(case.answers).map(move |a| (case, a)))
        .filter(|(case, (who, answer))| decide(*who, &case.wish, &[]) != *answer)
        .map(|(case, (who, _))| (case.name, who, decide(who, &case.wish, &[])))
        .collect();
    assert_eq!(wrong, []);
}

/// Whatever the person agreed to, before or now.
#[test]
fn a_yes_never_lifts_a_refusal() {
    for wish in wishes() {
        for who in Actor::ALL {
            let answer = decide(who, &wish, &WHYS);
            match refusal(who, &wish) {
                Some(why) => assert_eq!(answer, Answer::Refused(why), "{who:?} {wish:?}"),
                None => assert_eq!(answer, Answer::Allowed, "{who:?} {wish:?}"),
            }
        }
    }
}

/// A yes to one question is not a yes to the next one.
#[test]
fn each_question_needs_its_own_yes() {
    for wish in wishes() {
        for who in Actor::ALL {
            let mut agreed = Vec::new();
            while let Answer::Ask(why) = decide(who, &wish, &agreed) {
                assert!(!agreed.contains(&why), "{who:?} {wish:?}: asked twice");
                let others: Vec<_> = WHYS.into_iter().filter(|w| *w != why).collect();
                assert_eq!(decide(who, &wish, &others), Answer::Ask(why));
                agreed.push(why);
            }
        }
    }
}

#[test]
fn a_worse_fact_never_gives_a_looser_answer() {
    for wish in wishes() {
        for who in Actor::ALL {
            let answer = decide(who, &wish, &[]);
            for worse in worse(wish) {
                let then = decide(who, &worse, &[]);
                assert!(
                    strictness(then) >= strictness(answer),
                    "{who:?} {wish:?}: {answer:?}, but {worse:?}: {then:?}"
                );
            }
        }
    }
}

#[test]
fn nothing_runs_without_trust() {
    for wish in wishes() {
        if let Wish::Run { trusted: false, .. } = wish {
            for who in Actor::ALL {
                let answer = decide(who, &wish, &WHYS);
                assert_eq!(answer, Answer::Refused(Why::NotTrusted));
            }
        }
    }
}
