//! The words of the health of a project: the steps to do, for the person.

use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_understand::health::Kind;

/// The title of a step about `count` things, and what to do.
pub fn words(kind: Kind, count: usize, t: &Strings) -> (String, &'static str) {
    let n = count.to_string();
    let (title, advice) = match kind {
        Kind::Secrets => (t.ph_secrets, t.ph_secrets_do),
        Kind::Vulnerable => (t.ph_vulnerable, t.ph_vulnerable_do),
        Kind::Failing => (t.ph_failing, t.ph_failing_do),
        Kind::Lost => (t.ph_lost, t.ph_lost_do),
        Kind::Flaky => (t.ph_flaky, t.ph_flaky_do),
        Kind::MaybeSecrets => (t.ph_maybe, t.ph_maybe_do),
        Kind::Islands => (t.ph_islands, t.ph_islands_do),
        Kind::Hot => (t.ph_hot, t.ph_hot_do),
        Kind::Behind => (t.ph_behind, t.ph_behind_do),
        Kind::Unchecked => (t.ph_unchecked, t.ph_unchecked_do),
        Kind::Untested => (t.ph_untested, t.ph_untested_do),
    };
    (fill(title, &[&n]), advice)
}
