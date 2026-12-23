//! The releases of VYRON itself: which tag the notes of a version start
//! from, whether it is a preview, and its notes: the ones written by hand
//! under `## Unreleased` in CHANGELOG.md, else those written from the commits
//! between the two. `scripts/release.sh` puts them in CHANGELOG.md, where the
//! CI takes them for the GitHub release.

use crate::changelog::Web;
use std::cmp::Ordering;
use vyron_git::LogCommit;

/// A version number as tags write it: `v0.2.0`, `v1.0.0-beta.2`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Number {
    /// Major, minor and patch.
    pub core: [u64; 3],
    /// What follows the `-` of a preview (`beta.2`); empty for a stable one.
    pub pre: String,
}

impl Number {
    /// The number of a tag, its `v` optional; None for what is not
    /// `X.Y.Z` or `X.Y.Z-preview`.
    pub fn parse(tag: &str) -> Option<Number> {
        let t = tag.trim();
        let t = t.strip_prefix('v').unwrap_or(t);
        let (core, pre) = match t.split_once('-') {
            Some((c, p)) => (c, p),
            None => (t, ""),
        };
        let ok_pre = pre
            .split('.')
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric()));
        if t.contains('-') && !ok_pre {
            return None;
        }
        let mut parts = core.split('.');
        let mut n = [0u64; 3];
        for slot in &mut n {
            let p = parts.next()?;
            if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            *slot = p.parse().ok()?;
        }
        if parts.next().is_some() {
            return None;
        }
        Some(Number {
            core: n,
            pre: pre.to_owned(),
        })
    }

    /// Whether it is a preview (`-beta.1`, `-rc.2`…).
    pub fn is_preview(&self) -> bool {
        !self.pre.is_empty()
    }
}

/// Semantic Versioning order: a preview comes before its version, the
/// parts of previews compare as numbers when they are numbers.
impl Ord for Number {
    fn cmp(&self, other: &Number) -> Ordering {
        self.core
            .cmp(&other.core)
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    let mut a = self.pre.split('.');
                    let mut b = other.pre.split('.');
                    loop {
                        match (a.next(), b.next()) {
                            (None, None) => return Ordering::Equal,
                            (None, Some(_)) => return Ordering::Less,
                            (Some(_), None) => return Ordering::Greater,
                            (Some(x), Some(y)) => {
                                let o = match (x.parse::<u64>(), y.parse::<u64>()) {
                                    (Ok(x), Ok(y)) => x.cmp(&y),
                                    (Ok(_), Err(_)) => Ordering::Less,
                                    (Err(_), Ok(_)) => Ordering::Greater,
                                    (Err(_), Err(_)) => x.cmp(y),
                                };
                                if o != Ordering::Equal {
                                    return o;
                                }
                            }
                        }
                    }
                }
            })
    }
}

impl PartialOrd for Number {
    fn partial_cmp(&self, other: &Number) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The tag the notes of `tag` start from: the highest version below it.
/// A stable version starts from the stable one before it, so that what
/// its previews brought is told again; a preview from any tag before it.
/// Tags that are not versions are left aside; None for the first release.
pub fn previous(tags: &[String], tag: &str) -> Option<String> {
    let current = Number::parse(tag)?;
    tags.iter()
        .filter_map(|t| Number::parse(t).map(|n| (n, t)))
        .filter(|(n, _)| *n < current && (current.is_preview() || !n.is_preview()))
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .map(|(_, t)| t.clone())
}

/// The notes of a release: a heading, then the title of each commit
/// since `since`, the oldest first, each with a link to it, then a link
/// to every change between the two tags. The first release, without a
/// tag before it, says so and links to the history instead of listing it.
pub fn notes(
    tag: &str,
    date: &str,
    since: Option<&str>,
    commits: &[LogCommit],
    web: Option<&Web>,
) -> String {
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let preview = Number::parse(tag).is_some_and(|n| n.is_preview());
    let mut out = format!("## VYRON {version} - {date}\n\n");
    if preview {
        out.push_str("Préversion : à essayer avant la prochaine version stable.\n\n");
    }
    let Some(since) = since else {
        out.push_str(&format!(
            "Première version publiée, après {} modifications.\n",
            commits.len()
        ));
        if let Some(w) = web {
            out.push_str(&format!(
                "\nL'historique complet : {}/commits/{tag}\n",
                w.base
            ));
        }
        return out;
    };
    // The commit that sets the version (scripts/release.sh) tells nothing.
    let commits: Vec<&LogCommit> = commits
        .iter()
        .filter(|c| {
            !c.subject
                .trim()
                .strip_prefix("Version ")
                .is_some_and(|v| Number::parse(v).is_some())
        })
        .collect();
    if commits.is_empty() {
        out.push_str(&format!("Aucune modification depuis {since}.\n"));
        return out;
    }
    for c in commits.iter().rev() {
        let subject = c.subject.trim();
        match web {
            Some(w) => out.push_str(&format!(
                "- {subject} ([{}]({}))\n",
                c.short,
                w.commit(&c.hash)
            )),
            None => out.push_str(&format!("- {subject} ({})\n", c.short)),
        }
    }
    if let Some(w) = web {
        out.push_str(&format!(
            "\nToutes les modifications : {}/compare/{since}...{tag}\n",
            w.base
        ));
    }
    out
}

/// The notes of a release written by hand: a heading, the text, then the
/// address of every change since the version before it, if it is known. A
/// line `---` stands between them, after an empty one: without it, Markdown
/// would make a title of the end of the text.
pub fn written(
    tag: &str,
    date: &str,
    text: &str,
    since: Option<&str>,
    web: Option<&Web>,
) -> String {
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let mut out = format!("## VYRON {version} - {date}\n\n{}\n", text.trim());
    if let Some(w) = web {
        let all = match since {
            Some(since) => format!("{}/compare/{since}...{tag}", w.base),
            None => format!("{}/commits/{tag}", w.base),
        };
        out.push_str(&format!(
            "\n---\n\nToutes les modifications · All the changes · Todos los cambios : {all}\n"
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(list: &[&str]) -> Vec<String> {
        list.iter().map(|t| (*t).to_owned()).collect()
    }

    fn commit(n: u32, subject: &str) -> LogCommit {
        LogCommit {
            hash: format!("{n:040}"),
            short: format!("{n:07}"),
            author: "Nora Petit".into(),
            at: i64::from(n),
            subject: subject.into(),
            body: String::new(),
        }
    }

    #[test]
    fn reads_and_orders_version_numbers() {
        let n = |t| Number::parse(t).unwrap();
        assert_eq!(n("v0.2.0").core, [0, 2, 0]);
        assert_eq!(n("1.10.3").core, [1, 10, 3]);
        assert!(n("v1.0.0-beta.2").is_preview());
        assert!(!n("v1.0.0").is_preview());
        for bad in [
            "v1.0",
            "v1.0.0.1",
            "version",
            "v1.x.0",
            "v1.0.0-",
            "v1.0.0-a..b",
            "",
        ] {
            assert_eq!(Number::parse(bad), None, "{bad}");
        }
        // Semantic Versioning: every preview before its version.
        let mut list = [
            "v1.0.0",
            "v1.0.0-rc.1",
            "v1.0.0-beta.11",
            "v1.0.0-beta.2",
            "v1.0.0-alpha",
            "v0.9.12",
            "v0.10.0",
        ]
        .map(n);
        list.sort();
        let order: Vec<String> = list
            .iter()
            .map(|v| {
                let [a, b, c] = v.core;
                if v.pre.is_empty() {
                    format!("{a}.{b}.{c}")
                } else {
                    format!("{a}.{b}.{c}-{}", v.pre)
                }
            })
            .collect();
        assert_eq!(
            order,
            [
                "0.9.12",
                "0.10.0",
                "1.0.0-alpha",
                "1.0.0-beta.2",
                "1.0.0-beta.11",
                "1.0.0-rc.1",
                "1.0.0"
            ]
        );
    }

    #[test]
    fn finds_the_tag_the_notes_start_from() {
        let all = tags(&[
            "v0.3.0-beta.2",
            "nightly",
            "v0.3.0-beta.1",
            "v0.2.1",
            "v0.2.0",
            "v0.10.0-rc.1",
        ]);
        // A stable version starts after the stable one before it.
        assert_eq!(previous(&all, "v0.3.0").as_deref(), Some("v0.2.1"));
        // A preview, after the tag just before it, preview or not.
        assert_eq!(
            previous(&all, "v0.3.0-beta.3").as_deref(),
            Some("v0.3.0-beta.2")
        );
        assert_eq!(previous(&all, "v0.3.0-beta.1").as_deref(), Some("v0.2.1"));
        // The tag itself (already made) is not its own start, nor a higher one.
        assert_eq!(previous(&all, "v0.2.1").as_deref(), Some("v0.2.0"));
        // The first release.
        assert_eq!(previous(&all, "v0.2.0"), None);
        assert_eq!(previous(&[], "v0.1.0"), None);
        assert_eq!(previous(&all, "nightly"), None);
    }

    #[test]
    fn writes_the_notes_from_the_commits() {
        let web = Web::of("git@github.com:maxlestage/VYRON.git").unwrap();
        // The newest first, as git gives them.
        let commits = [
            commit(3, "Version 0.2.0"),
            commit(2, "Signaler un bug depuis VYRON "),
            commit(1, "Installateurs pour Linux"),
        ];
        let text = notes("v0.2.0", "2026-12-14", Some("v0.1.0"), &commits, Some(&web));
        assert_eq!(
            text,
            "## VYRON 0.2.0 - 2026-12-14\n\n\
             - Installateurs pour Linux ([0000001](https://github.com/maxlestage/VYRON/commit/0000000000000000000000000000000000000001))\n\
             - Signaler un bug depuis VYRON ([0000002](https://github.com/maxlestage/VYRON/commit/0000000000000000000000000000000000000002))\n\
             \nToutes les modifications : https://github.com/maxlestage/VYRON/compare/v0.1.0...v0.2.0\n"
        );
        // Without a remote: the short hashes alone.
        let text = notes("v0.2.0", "2026-12-14", Some("v0.1.0"), &commits[..2], None);
        assert!(
            text.ends_with("- Signaler un bug depuis VYRON (0000002)\n"),
            "{text}"
        );
        // A preview says so.
        let text = notes(
            "v0.3.0-beta.1",
            "2026-12-14",
            Some("v0.2.0"),
            &commits,
            None,
        );
        assert!(
            text.starts_with("## VYRON 0.3.0-beta.1 - 2026-12-14\n\nPréversion"),
            "{text}"
        );
        // Nothing new.
        let text = notes("v0.2.1", "2026-12-14", Some("v0.2.0"), &[], None);
        assert!(
            text.contains("Aucune modification depuis v0.2.0."),
            "{text}"
        );
        // The first release does not list the whole history.
        let text = notes("v0.1.0", "2026-12-14", None, &commits, Some(&web));
        assert_eq!(
            text,
            "## VYRON 0.1.0 - 2026-12-14\n\n\
             Première version publiée, après 3 modifications.\n\
             \nL'historique complet : https://github.com/maxlestage/VYRON/commits/v0.1.0\n"
        );
        // What scripts/release.sh does with it: on top of CHANGELOG.md.
        let log = crate::changelog::insert("", &text);
        assert!(log.starts_with("# Changelog\n\n## VYRON 0.1.0"), "{log}");
    }

    #[test]
    fn the_notes_written_by_hand_become_those_of_the_version() {
        use crate::changelog::{insert, section, unreleased, without_unreleased};
        let web = Web::of("git@github.com:maxlestage/VYRON.git").unwrap();
        let before = "# Changelog\n\n## Unreleased\n\n### Français\n\nPlus rapide.\n\n\
            ### English\n\nFaster.\n\n## VYRON 0.2.0 - 2026-12-01\n\n- Start\n";
        let text = unreleased(before).unwrap();
        let notes = written("v0.2.1", "2026-12-23", &text, Some("v0.2.0"), Some(&web));
        assert_eq!(
            notes,
            "## VYRON 0.2.1 - 2026-12-23\n\n\
             ### Français\n\nPlus rapide.\n\n### English\n\nFaster.\n\n---\n\n\
             Toutes les modifications · All the changes · Todos los cambios : \
             https://github.com/maxlestage/VYRON/compare/v0.2.0...v0.2.1\n"
        );
        // Dated, and no longer waiting; the older version has not moved.
        let after = insert(&without_unreleased(before), &notes);
        assert_eq!(
            after,
            format!("# Changelog\n\n{notes}\n## VYRON 0.2.0 - 2026-12-01\n\n- Start\n")
        );
        // What GitHub shows is what was read again in the file.
        assert_eq!(section(&after, "0.2.1"), Some(notes));

        // The first version: its whole history. No address: no line either.
        let first = written("v0.1.0", "2026-12-23", "A.", None, Some(&web));
        assert!(first.ends_with(" : https://github.com/maxlestage/VYRON/commits/v0.1.0\n"));
        assert_eq!(
            written("v0.1.0", "2026-12-23", "\nA.\n\n", None, None),
            "## VYRON 0.1.0 - 2026-12-23\n\nA.\n"
        );
        // A changelog that only had the notes to come.
        let only = "# Changelog\n\n## Unreleased\n\nA.\n";
        assert_eq!(
            insert(&without_unreleased(only), "## VYRON 0.1.0 - x\n\nA.\n"),
            "# Changelog\n\n## VYRON 0.1.0 - x\n\nA.\n"
        );
    }
}
