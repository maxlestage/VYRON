//! What the window asks the [one rule](vyron_platform_core::permission), for
//! its tools and for the agents of other programs. The questions, and the
//! memory of the answers, stay where they are shown.

use vyron_platform_core::permission::{Actor, Answer, Why, Wish, decide, refusal};

fn asks(wish: &Wish) -> bool {
    decide(Actor::Tool, wish, &[]) != Answer::Allowed
}

/// Whether a program may start where the person trusts the folder, or not.
pub(crate) fn may_run(trusted: bool) -> bool {
    !asks(&Wish::Run {
        trusted,
        late: false,
        at_risk: false,
        enclosed: false,
    })
}

/// Whether the person is asked before the text of a file goes to a model,
/// which is on this computer or not.
pub(crate) fn asks_to_send(private: bool, stays_here: bool) -> bool {
    asks(&Wish::Send {
        private,
        stays_here,
    })
}

/// Why the person is asked before a request goes, if they are: for what it
/// takes with it and that they did not agree to yet.
pub(crate) fn asks_on_network(system: bool, private: bool, outside: bool) -> Option<Why> {
    let wish = Wish::Network {
        system,
        private,
        outside,
    };
    match decide(Actor::Tool, &wish, &[]) {
        Answer::Allowed => None,
        Answer::Ask(why) | Answer::Refused(why) => Some(why),
    }
}

/// Whether an external agent may be given the text of a file.
pub(crate) fn may_give(private: bool) -> bool {
    let wish = Wish::Send {
        private,
        stays_here: false,
    };
    refusal(Actor::External, &wish).is_none()
}

/// Whether an extension may look at a file by itself, that the person opened
/// or saved: not where they do not trust the folder, nor one that keeps
/// secrets, as no program of another is given it.
pub(crate) fn may_look_alone(trusted: bool, private: bool) -> bool {
    may_run(trusted) && may_give(private)
}

#[cfg(test)]
#[path = "../../vyron-platform-core/tests/cases/mod.rs"]
mod cases;

#[cfg(test)]
mod tests {
    use super::*;

    /// The questions of the window are those of the table.
    #[test]
    fn the_window_answers_as_the_table_of_the_rule() {
        assert_eq!(cases::ACTORS[1..], [Actor::External, Actor::Tool]);
        let mut played = 0;
        for case in cases::CASES {
            let [_, external, tool] = case.answers;
            let allowed = match case.wish {
                Wish::Run {
                    trusted,
                    late: false,
                    ..
                } => may_run(trusted),
                Wish::Send {
                    private,
                    stays_here,
                } => {
                    let given = external == Answer::Allowed;
                    assert_eq!(may_give(private), given, "{}", case.name);
                    !asks_to_send(private, stays_here)
                }
                Wish::Network {
                    system,
                    private,
                    outside,
                } => {
                    let why = asks_on_network(system, private, outside);
                    assert_eq!(why.map_or(Answer::Allowed, Answer::Ask), tool);
                    why.is_none()
                }
                _ => continue,
            };
            assert_eq!(allowed, tool == Answer::Allowed, "{}", case.name);
            played += 1;
        }
        assert_eq!(played, 9);
    }
}
