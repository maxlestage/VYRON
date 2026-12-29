//! The one rule: its table, and what holds for every wish there is.

mod cases;

use cases::{ACTORS, CASES};
use vyron_platform_core::permission::{
    Actor, Answer, Autonomy, Backup, Kind, Lock, Place, Specialty, Target, Why, Wish, decide,
    decide_at, refusal,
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
const WHYS: [Why; 15] = [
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
    Why::Advice,
    Why::NotGiven,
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
        for system in BOTH {
            for outside in BOTH {
                all.push(Wish::Network {
                    system,
                    private,
                    outside,
                });
            }
        }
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
                for enclosed in BOTH {
                    all.push(Wish::Run {
                        trusted,
                        late,
                        at_risk,
                        enclosed,
                    });
                }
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
        Wish::Network {
            system,
            private,
            outside,
        } => vec![
            Wish::Network {
                system: true,
                private,
                outside,
            },
            Wish::Network {
                system,
                private: true,
                outside,
            },
            Wish::Network {
                system,
                private,
                outside: true,
            },
        ],
        Wish::Run {
            trusted,
            late,
            at_risk,
            enclosed,
        } => vec![
            Wish::Run {
                trusted: false,
                late,
                at_risk,
                enclosed,
            },
            Wish::Run {
                trusted,
                late: true,
                at_risk,
                enclosed,
            },
            Wish::Run {
                trusted,
                late,
                at_risk: true,
                enclosed,
            },
            Wish::Run {
                trusted,
                late,
                at_risk,
                enclosed: false,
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

/// Whatever was agreed to: at each level, an agent is told what the rule
/// says, or no. Going up a level gives nothing the rule does not; the last one
/// is read below.
#[test]
fn a_level_only_takes_away() {
    for wish in wishes() {
        for level in [Autonomy::Advise, Autonomy::Propose, Autonomy::Act] {
            for given in BOTH {
                for agreed in [&[][..], &[Why::Command], &[Why::RunsCode], &WHYS] {
                    let alone = decide(Actor::Agent, &wish, agreed);
                    let answer = decide_at(level, given, Actor::Agent, &wish, agreed);
                    let is_refused = matches!(answer, Answer::Refused(_));
                    assert!(answer == alone || is_refused, "{level:?} {wish:?}");
                    if let Some(why) = refusal(Actor::Agent, &wish) {
                        assert_eq!(answer, Answer::Refused(why), "{level:?} {wish:?}");
                    }
                }
            }
        }
        // The highest, with the whole project, is the rule itself.
        let top = decide_at(Autonomy::Act, true, Actor::Agent, &wish, &[]);
        assert_eq!(top, decide(Actor::Agent, &wish, &[]), "{wish:?}");
    }
}

/// The last level answers one question in the place of the person, and one
/// only: whether a program starts behind the wall, in a copy, without the
/// network. All the rest is asked or refused as at the level before.
#[test]
fn the_last_level_answers_one_question() {
    let mut answered = 0;
    for wish in wishes() {
        for given in BOTH {
            for agreed in [&[][..], &[Why::Command], &[Why::NoCopy], &WHYS] {
                let at = |level| decide_at(level, given, Actor::Agent, &wish, agreed);
                let (before, alone) = (at(Autonomy::Act), at(Autonomy::Alone));
                if alone == before {
                    continue;
                }
                answered += 1;
                assert_eq!(before, Answer::Ask(Why::Command), "{wish:?}");
                let Wish::Run {
                    trusted: true,
                    late: false,
                    enclosed: true,
                    at_risk,
                } = wish
                else {
                    panic!("{wish:?}: {before:?}, then {alone:?}");
                };
                let left = match at_risk && !agreed.contains(&Why::NoCopy) {
                    true => Answer::Ask(Why::NoCopy),
                    false => Answer::Allowed,
                };
                assert_eq!(alone, left, "{wish:?}");
            }
        }
    }
    assert!(answered > 0);
}

/// As a level, what an agent is there for gives nothing: it only refuses.
#[test]
fn an_agent_keeps_to_its_work() {
    for wish in wishes() {
        let changes = matches!(wish, Wish::Write(..) | Wish::Delete(..));
        let runs = matches!(wish, Wish::Run { .. });
        for of_it in BOTH {
            // Of the kind of one agent only: what the others may write gives
            // it nothing.
            let test = Kind {
                test: of_it,
                document: !of_it,
                release: !of_it,
            };
            let document = Kind {
                test: !of_it,
                document: of_it,
                release: !of_it,
            };
            let release = Kind {
                test: !of_it,
                document: !of_it,
                release: of_it,
            };
            let kept = |who: Specialty| who.held_back(test, &wish);
            for free in [
                Specialty::General,
                Specialty::Developer,
                Specialty::Debug,
                Specialty::Performance,
            ] {
                assert_eq!(kept(free), None);
            }
            let advice = (changes || runs).then_some(Why::Advice);
            for reads in [Specialty::Architect, Specialty::Review, Specialty::Security] {
                assert_eq!(kept(reads), advice, "{reads:?} {wish:?}");
            }
            let none = (changes && !of_it).then_some(Why::NotATest);
            assert_eq!(kept(Specialty::Tests), none, "{wish:?}");
            for (writes, file, why) in [
                (Specialty::Documentation, document, Why::NotADocument),
                (Specialty::Release, release, Why::NotOfARelease),
            ] {
                let none = (changes && !of_it).then_some(why);
                // No command at all: that is how a version is published.
                let none = none.or(runs.then_some(Why::NotWritten));
                assert_eq!(writes.held_back(file, &wish), none, "{writes:?} {wish:?}");
            }
        }
    }
    for each in Specialty::ALL {
        assert_eq!(Specialty::from_id(each.id()), Some(each));
        let all = Kind {
            test: true,
            document: true,
            release: true,
        };
        let held = |wish: &Wish| each.held_back(all, wish).is_some();
        let held = wishes().iter().any(held);
        assert_eq!(held, each.most() != Autonomy::Alone, "{each:?}");
    }
}

/// What each level is for, whatever the person agreed to.
#[test]
fn each_level_keeps_its_promise() {
    for wish in wishes() {
        let at = |level, given| decide_at(level, given, Actor::Agent, &wish, &WHYS);
        let (changes, written) = match wish {
            Wish::Write(_, copy) | Wish::Delete(_, copy) => (true, copy != Backup::Reviewed),
            _ => (false, false),
        };
        let runs = matches!(wish, Wish::Run { .. });
        for given in BOTH {
            if changes || runs {
                let answer = at(Autonomy::Advise, given);
                assert!(matches!(answer, Answer::Refused(_)), "{wish:?}");
            }
            if written || runs {
                let answer = at(Autonomy::Propose, given);
                assert!(matches!(answer, Answer::Refused(_)), "{wish:?}");
            }
        }
        for level in Autonomy::ALL {
            if changes {
                let answer = at(level, false);
                assert!(matches!(answer, Answer::Refused(_)), "{level:?} {wish:?}");
            }
        }
    }
}
