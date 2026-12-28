//! The versions a project accepts, as each language writes them: `>=22 <25`
//! for npm, `>=3.10,<4` for Python, `1.85` for a channel of Rust.
//!
//! What is not understood gives nothing, never a guess: VYRON then says
//! nothing of the version.

use std::cmp::Ordering;

/// The numbers of a version, one to three of them: `22` is not `22.0.0`.
type Numbers = Vec<u64>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Is {
    AtLeast,
    Above,
    AtMost,
    Below,
    /// Starts with these numbers.
    Like,
    NotLike,
}

/// The versions accepted: all of one of these lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Range(Vec<Vec<(Is, Numbers)>>);

/// The numbers a version starts with: `v22.1.0`, `1.98.0-nightly`, `3.13.0rc1`.
pub(super) fn numbers(text: &str) -> Option<Numbers> {
    let text = text.trim();
    let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
    let end = text.find(|c: char| !c.is_ascii_digit() && c != '.');
    let numbers = text[..end.unwrap_or(text.len())].trim_end_matches('.');
    let read: Option<Numbers> = numbers.split('.').map(|n| n.parse().ok()).collect();
    read.filter(|read| read.len() <= 4)
}

/// Compares two versions, the numbers left out being 0.
fn order(a: &[u64], b: &[u64]) -> Ordering {
    let at = |list: &[u64], i: usize| list.get(i).copied().unwrap_or(0);
    (0..a.len().max(b.len()))
        .map(|i| at(a, i).cmp(&at(b, i)))
        .find(|o| o.is_ne())
        .unwrap_or(Ordering::Equal)
}

/// The first version that is not like the `keep` first numbers any more.
fn next(from: &[u64], keep: usize) -> Numbers {
    let mut next: Numbers = from.iter().copied().take(keep).collect();
    if let Some(last) = next.last_mut() {
        *last += 1;
    }
    next
}

impl Range {
    /// The versions that start with the two first numbers of this one:
    /// `3.12.4` takes any 3.12.
    pub(super) fn like(text: &str) -> Option<Range> {
        let mut n = whole(text)?;
        n.truncate(2);
        Some(Range(vec![vec![(Is::Like, n)]]))
    }

    /// This version, or a newer one with the same first number.
    pub(super) fn same_first(text: &str) -> Option<Range> {
        let n = whole(text)?;
        let after = next(&n, 1);
        Some(Range(vec![vec![(Is::AtLeast, n), (Is::Below, after)]]))
    }

    /// This version or a newer one.
    pub(super) fn at_least(text: &str) -> Option<Range> {
        numbers(text).map(|n| Range(vec![vec![(Is::AtLeast, n)]]))
    }

    /// One of several.
    pub(super) fn any(ranges: Vec<Range>) -> Option<Range> {
        let all: Vec<_> = ranges.into_iter().flat_map(|range| range.0).collect();
        (!all.is_empty()).then_some(Range(all))
    }

    /// As npm reads it: `^22.1 || >=24`, `20.x`, `18 - 20`.
    pub(super) fn of_npm(text: &str) -> Option<Range> {
        let lists = text.split("||").map(|list| {
            if let Some((from, to)) = list.split_once(" - ") {
                let to = whole(to)?;
                let last = match to.len() {
                    3 => (Is::AtMost, to),
                    len => (Is::Below, next(&to, len)),
                };
                return Some(vec![(Is::AtLeast, whole(from)?), last]);
            }
            // `>= 18` is written with a space too.
            let mut words = Vec::new();
            let mut sign = String::new();
            for word in list.split_whitespace() {
                sign += word;
                if word.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '*') {
                    words.push(std::mem::take(&mut sign));
                }
            }
            if !sign.is_empty() {
                return None;
            }
            let mut all = Vec::new();
            for word in words {
                all.extend(of_npm(&word)?);
            }
            Some(all)
        });
        lists.collect::<Option<Vec<_>>>().map(Range)
    }

    /// As Python reads it, `>=3.10,<4`, `~=3.11`, `==3.12.*`, and as Poetry
    /// does: `^3.10`.
    pub(super) fn of_python(text: &str) -> Option<Range> {
        let lists = text.split("||").map(|list| {
            let mut all = Vec::new();
            for word in list.split(',') {
                all.extend(of_python(word.trim())?);
            }
            Some(all)
        });
        lists.collect::<Option<Vec<_>>>().map(Range)
    }

    /// Whether this version is one of them; nothing when it is not one.
    pub fn holds(&self, version: &str) -> Option<bool> {
        let version = numbers(version)?;
        let good = |(is, numbers): &(Is, Numbers)| {
            let order = order(&version, numbers);
            match is {
                Is::AtLeast => order.is_ge(),
                Is::Above => order.is_gt(),
                Is::AtMost => order.is_le(),
                Is::Below => order.is_lt(),
                Is::Like => version.starts_with(numbers),
                Is::NotLike => !version.starts_with(numbers),
            }
        };
        Some(self.0.iter().any(|all| all.iter().all(good)))
    }

    /// The version it starts from, when it asks for nothing else.
    pub(super) fn least(&self) -> Option<String> {
        match self.0.as_slice() {
            [all] => match all.as_slice() {
                [(Is::AtLeast, least)] => Some(written(least)),
                _ => None,
            },
            _ => None,
        }
    }

    /// The version to bring for it: the first numbers it says, but for those
    /// it only refuses.
    pub(super) fn wanted(&self) -> Option<String> {
        let mut all = self.0.iter().rev().flatten();
        let (_, numbers) = all.find(|(is, _)| matches!(is, Is::AtLeast | Is::Like))?;
        Some(written(numbers))
    }
}

fn written(numbers: &[u64]) -> String {
    let numbers: Vec<String> = numbers.iter().map(u64::to_string).collect();
    numbers.join(".")
}

/// The numbers of a text that holds nothing else.
fn whole(text: &str) -> Option<Numbers> {
    let text = text.trim();
    let plain = text.strip_prefix('v').unwrap_or(text);
    let only = plain.chars().all(|c| c.is_ascii_digit() || c == '.');
    if only { numbers(plain) } else { None }
}

/// The numbers before a `.x` or a `.*`, and whether there was one.
fn open(text: &str) -> (&str, bool) {
    let cut = text.find(['x', 'X', '*']);
    let plain = cut.map_or(text, |at| text[..at].trim_end_matches('.'));
    (plain, cut.is_some())
}

/// One word of a range of npm.
fn of_npm(word: &str) -> Option<Vec<(Is, Numbers)>> {
    let version = word.trim_start_matches(['^', '~', '>', '<', '=']);
    let sign = &word[..word.len() - version.len()];
    let (plain, any) = open(version);
    if plain.is_empty() && any {
        return Some(Vec::new());
    }
    let n = whole(plain)?;
    Some(match sign {
        "^" => vec![(Is::AtLeast, n.clone()), (Is::Below, breaking(&n))],
        "~" => vec![(Is::AtLeast, n.clone()), (Is::Below, next(&n, 2))],
        ">=" => vec![(Is::AtLeast, n)],
        // Not `18.4`: it is a version 18.
        ">" if n.len() < 3 => vec![(Is::AtLeast, next(&n, 3))],
        ">" => vec![(Is::Above, n)],
        "<" => vec![(Is::Below, n)],
        "<=" if n.len() < 3 => vec![(Is::Below, next(&n, 3))],
        "<=" => vec![(Is::AtMost, n)],
        "" | "=" => vec![(Is::Like, n)],
        _ => return None,
    })
}

/// The first version that may not do what `n` does.
fn breaking(n: &[u64]) -> Numbers {
    let first = n.iter().position(|n| *n != 0).unwrap_or(n.len() - 1);
    next(n, first + 1)
}

/// One word of a range of Python.
fn of_python(word: &str) -> Option<Vec<(Is, Numbers)>> {
    let version = word.trim_start_matches(['^', '~', '>', '<', '=', '!']);
    let sign = &word[..word.len() - version.len()];
    let (plain, any) = open(version.trim());
    if plain.is_empty() && any && sign.is_empty() {
        return Some(Vec::new());
    }
    let n = whole(plain)?;
    Some(match sign {
        "^" => vec![(Is::AtLeast, n.clone()), (Is::Below, breaking(&n))],
        "~" => vec![(Is::AtLeast, n.clone()), (Is::Below, next(&n, 2))],
        // All but the last number is kept.
        "~=" if n.len() > 1 => {
            let last = next(&n, n.len() - 1);
            vec![(Is::AtLeast, n), (Is::Below, last)]
        }
        ">=" => vec![(Is::AtLeast, n)],
        ">" => vec![(Is::Above, n)],
        "<" => vec![(Is::Below, n)],
        "<=" => vec![(Is::AtMost, n)],
        "!=" => vec![(Is::NotLike, n)],
        "" | "==" | "===" => vec![(Is::Like, n)],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ranges_of_npm() {
        for (range, good, bad) in [
            (">=18", &["18.0.0", "v24.1.0"][..], &["16.20.2"][..]),
            (
                ">= 18.12 < 21",
                &["18.12.0", "20.9.1"],
                &["18.11.9", "21.0.0"],
            ),
            (
                "^20.9.0 || >=22",
                &["20.10.0", "22.0.0", "24.0.0"],
                &["20.8.0", "21.1.0"],
            ),
            ("20.x", &["20.0.0", "20.19.5"], &["21.0.0", "18.0.0"]),
            ("20", &["20.1.0"], &["22.1.0"]),
            ("~20.9.1", &["20.9.9"], &["20.10.0", "20.9.0"]),
            ("18 - 20", &["18.0.0", "20.19.0"], &["21.0.0"]),
            (">18", &["19.0.0"], &["18.20.0"]),
            ("<=18", &["18.20.0"], &["19.0.0"]),
            ("^0.10", &["0.10.4"], &["0.11.0"]),
            ("*", &["1.0.0"], &[]),
        ] {
            let read = Range::of_npm(range).unwrap_or_else(|| panic!("{range}"));
            for version in good {
                assert_eq!(read.holds(version), Some(true), "{range}: {version}");
            }
            for version in bad {
                assert_eq!(read.holds(version), Some(false), "{range}: {version}");
            }
        }
        for unknown in ["lts/*", "latest", ">=", "node", "22 beta", "=>18"] {
            assert_eq!(Range::of_npm(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn the_ranges_of_python() {
        for (range, good, bad) in [
            (">=3.10", &["3.10.0", "3.14.1"][..], &["3.9.18"][..]),
            (">=3.10, <4", &["3.13.1"], &["4.0.0", "3.8.1"]),
            ("~=3.11", &["3.11.0", "3.13.0"], &["4.0.0", "3.10.9"]),
            ("~=3.11.2", &["3.11.9"], &["3.12.0", "3.11.1"]),
            ("==3.12.*", &["3.12.7"], &["3.13.0"]),
            (">=3.9,!=3.11.*", &["3.10.1", "3.12.0"], &["3.11.4"]),
            // Here, 3.12.1 is above 3.12.
            (">3.12", &["3.12.1"], &["3.12.0"]),
            ("^3.10", &["3.12.0"], &["4.0.0", "3.9.0"]),
            ("3.10.*", &["3.10.2"], &["3.11.0"]),
        ] {
            let read = Range::of_python(range).unwrap_or_else(|| panic!("{range}"));
            for version in good {
                assert_eq!(read.holds(version), Some(true), "{range}: {version}");
            }
            for version in bad {
                assert_eq!(read.holds(version), Some(false), "{range}: {version}");
            }
        }
        assert_eq!(Range::of_python("three"), None);
        assert_eq!(Range::of_python(">=3.10,"), None);
    }

    #[test]
    fn a_version_to_bring() {
        let wanted = |range: Option<Range>| range.unwrap().wanted();
        assert_eq!(
            wanted(Range::of_npm("^20.9 || >=22")).as_deref(),
            Some("22")
        );
        assert_eq!(
            wanted(Range::of_python(">=3.10,<4")).as_deref(),
            Some("3.10")
        );
        assert_eq!(
            wanted(Range::same_first("20.9.1")).as_deref(),
            Some("20.9.1")
        );
        assert_eq!(wanted(Range::of_npm("<21")), None);
        assert_eq!(numbers("3.13.0rc1"), Some(vec![3, 13, 0]));
        assert_eq!(numbers("rustc"), None);
    }
}
