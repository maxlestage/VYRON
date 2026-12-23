//! Changelog Writer: the commits since the last tag sorted into the
//! sections of a changelog (added, fixed, changed…), the next version
//! worked out from them, and the Markdown written for the release.

use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;
use vyron_git::LogCommit;

/// A section of a changelog, in the order they are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    /// What breaks the code of those who use it.
    Breaking,
    /// New features.
    Added,
    /// Bugs fixed.
    Fixed,
    /// Faster.
    Performance,
    /// Changed.
    Changed,
    /// Taken out.
    Removed,
    /// Security.
    Security,
    /// Still there, but to be taken out.
    Deprecated,
    /// The documentation.
    Documentation,
    /// The dependencies.
    Dependencies,
    /// The rest: tests, CI, chores. Left out unless asked.
    Maintenance,
}

impl Section {
    /// Every section, in order.
    pub const ALL: [Section; 11] = [
        Section::Breaking,
        Section::Added,
        Section::Fixed,
        Section::Performance,
        Section::Changed,
        Section::Removed,
        Section::Security,
        Section::Deprecated,
        Section::Documentation,
        Section::Dependencies,
        Section::Maintenance,
    ];
}

/// A line of the changelog, from a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The commit.
    pub hash: String,
    /// Its short hash.
    pub short: String,
    /// Who wrote it.
    pub author: String,
    /// When, in seconds since 1970.
    pub at: i64,
    /// Its section.
    pub section: Section,
    /// Its scope, `feat(parser):` → `parser`.
    pub scope: Option<String>,
    /// What it says, its prefix taken off.
    pub text: String,
    /// The issues and pull requests it names (`#12`).
    pub refs: Vec<u32>,
    /// Whether it goes in the changelog.
    pub include: bool,
}

static CONVENTIONAL: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^([A-Za-z]+)(?:\(([^)]*)\))?(!)?:\s*(.+)$"));
static REF: LazyLock<Regex> = LazyLock::new(|| crate::pattern::fixed(r"#(\d{1,7})\b"));
static TRAILING_REF: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"\s*\((?:#\d+[,\s]*)+\)\s*$"));
static VERSION: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^([^\d]*)(\d+)\.(\d+)(?:\.(\d+))?"));

/// The section of a conventional commit type.
fn of_type(kind: &str, scope: Option<&str>, text: &str) -> Section {
    let deps = scope.is_some_and(|s| s.eq_ignore_ascii_case("deps"))
        || text.to_lowercase().starts_with("bump ");
    match kind.to_ascii_lowercase().as_str() {
        "feat" | "feature" | "add" => Section::Added,
        "fix" | "bugfix" | "hotfix" => Section::Fixed,
        "perf" => Section::Performance,
        "refactor" | "change" | "revert" => Section::Changed,
        "docs" | "doc" => Section::Documentation,
        "security" | "sec" => Section::Security,
        "deprecate" | "deprecated" => Section::Deprecated,
        "remove" | "removed" => Section::Removed,
        "deps" | "dependencies" => Section::Dependencies,
        "build" | "chore" | "ci" if deps => Section::Dependencies,
        _ => Section::Maintenance,
    }
}

/// The section of a commit that does not follow a convention, by its
/// first word (English, French or Spanish).
fn of_word(text: &str) -> Section {
    let first = text
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let lower = text.to_lowercase();
    match first.as_str() {
        "add" | "adds" | "added" | "new" | "implement" | "implements" | "introduce" | "create"
        | "ajoute" | "ajout" | "ajouté" | "nouveau" | "nouvelle" | "crée" | "añade" | "agrega"
        | "nuevo" | "nueva" => Section::Added,
        "fix" | "fixes" | "fixed" | "repair" | "resolve" | "resolves" | "corrige"
        | "correction" | "corrigé" | "répare" | "résout" | "arregla" | "corregido" => {
            Section::Fixed
        }
        "remove" | "removes" | "delete" | "drop" | "supprime" | "retire" | "elimina" | "quita" => {
            Section::Removed
        }
        "bump" | "upgrade" if lower.contains("from") || lower.contains("to ") => {
            Section::Dependencies
        }
        "bump" => Section::Dependencies,
        "optimize" | "optimise" | "speed" | "accélère" | "optimiza" => Section::Performance,
        "doc" | "docs" | "document" | "documente" | "readme" => Section::Documentation,
        "security" | "sécurité" | "seguridad" => Section::Security,
        "deprecate" | "déprécie" => Section::Deprecated,
        "test" | "tests" | "ci" | "chore" | "merge" | "wip" | "format" | "lint" => {
            Section::Maintenance
        }
        _ => Section::Changed,
    }
}

/// The first letter in capital, no full stop at the end.
fn tidy(text: &str) -> String {
    let t = text.trim().trim_end_matches('.');
    let mut c = t.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// A commit as a line of the changelog.
pub fn entry(c: &LogCommit) -> Entry {
    let refs: Vec<u32> = REF
        .captures_iter(&c.subject)
        .filter_map(|m| m[1].parse().ok())
        .collect();
    let subject = TRAILING_REF.replace(&c.subject, "").into_owned();
    let breaking_body = c.body.contains("BREAKING CHANGE") || c.body.contains("BREAKING-CHANGE");
    let (section, scope, text) = match CONVENTIONAL.captures(&subject) {
        Some(m) => {
            let scope = m
                .get(2)
                .map(|s| s.as_str().trim().to_owned())
                .filter(|s| !s.is_empty());
            let text = m[4].to_owned();
            let section = if m.get(3).is_some() || breaking_body {
                Section::Breaking
            } else {
                of_type(&m[1], scope.as_deref(), &text)
            };
            (section, scope, text)
        }
        None => {
            let section = if breaking_body {
                Section::Breaking
            } else {
                of_word(&subject)
            };
            (section, None, subject.clone())
        }
    };
    Entry {
        hash: c.hash.clone(),
        short: c.short.clone(),
        author: c.author.clone(),
        at: c.at,
        section,
        scope,
        text: tidy(&text),
        refs,
        include: section != Section::Maintenance,
    }
}

/// A version: `v1.4.2` → prefix `v`, 1, 4, 2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// What comes before the numbers.
    pub prefix: String,
    /// Major.
    pub major: u64,
    /// Minor.
    pub minor: u64,
    /// Patch.
    pub patch: u64,
}

impl Version {
    /// A version read from a tag.
    pub fn parse(tag: &str) -> Option<Version> {
        let c = VERSION.captures(tag.trim())?;
        Some(Version {
            prefix: c[1].to_owned(),
            major: c[2].parse().ok()?,
            minor: c[3].parse().ok()?,
            patch: c.get(4).map_or(Some(0), |p| p.as_str().parse().ok())?,
        })
    }

    /// The version after it, for these changes.
    pub fn next(&self, bump: Bump) -> Version {
        let mut v = self.clone();
        match bump {
            // Before 1.0, what breaks raises the minor.
            Bump::Major if v.major == 0 => {
                v.minor += 1;
                v.patch = 0;
            }
            Bump::Major => {
                v.major += 1;
                v.minor = 0;
                v.patch = 0;
            }
            Bump::Minor => {
                v.minor += 1;
                v.patch = 0;
            }
            Bump::Patch => v.patch += 1,
        }
        v
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}{}.{}.{}",
            self.prefix, self.major, self.minor, self.patch
        )
    }
}

/// What the changes call for (Semantic Versioning).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Bump {
    /// Fixes only.
    Patch,
    /// New features.
    Minor,
    /// Something breaks.
    Major,
}

/// What the entries kept call for.
pub fn bump(entries: &[Entry]) -> Bump {
    let kept = entries.iter().filter(|e| e.include);
    let mut b = Bump::Patch;
    for e in kept {
        match e.section {
            Section::Breaking => return Bump::Major,
            Section::Added => b = Bump::Minor,
            _ => {}
        }
    }
    b
}

/// The next version after a tag; `0.1.0` without one.
pub fn next_version(tag: Option<&str>, entries: &[Entry]) -> String {
    match tag.and_then(Version::parse) {
        Some(v) => v.next(bump(entries)).to_string(),
        None => "0.1.0".to_owned(),
    }
}

/// Where the project lives on the web, for links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Web {
    /// `https://github.com/owner/repo`.
    pub base: String,
    /// Whether it is GitLab, whose paths have `/-/`.
    pub gitlab: bool,
}

impl Web {
    /// The page of a remote: `git@github.com:o/r.git` →
    /// `https://github.com/o/r`.
    pub fn of(remote: &str) -> Option<Web> {
        let r = remote.trim().trim_end_matches('/').trim_end_matches(".git");
        let base = if let Some(rest) = r.strip_prefix("git@") {
            let (host, path) = rest.split_once(':')?;
            format!("https://{host}/{path}")
        } else if let Some(rest) = r.strip_prefix("ssh://") {
            let rest = rest.split_once('@').map_or(rest, |(_, h)| h);
            let (host, path) = rest.split_once('/')?;
            let host = host.split(':').next().unwrap_or(host);
            format!("https://{host}/{path}")
        } else if r.starts_with("https://") || r.starts_with("http://") {
            // Without the user a URL may carry.
            let (scheme, rest) = r.split_once("://")?;
            let rest = rest.split_once('@').map_or(rest, |(_, h)| h);
            format!("{scheme}://{rest}")
        } else {
            return None;
        };
        let gitlab = base.contains("gitlab");
        Some(Web { base, gitlab })
    }

    /// The host of the page.
    fn host(&self) -> &str {
        self.base.split('/').nth(2).unwrap_or_default()
    }

    /// The page of a commit.
    pub fn commit(&self, hash: &str) -> String {
        if self.gitlab {
            format!("{}/-/commit/{hash}", self.base)
        } else if self.host() == "bitbucket.org" {
            format!("{}/commits/{hash}", self.base)
        } else {
            format!("{}/commit/{hash}", self.base)
        }
    }

    /// The page of lines `first..=last` (from 1) of a file at a commit,
    /// the path relative to the root of the repository.
    pub fn lines(&self, commit: &str, path: &str, first: usize, last: usize) -> String {
        let path: String = path
            .split(['/', '\\'])
            .filter(|p| !p.is_empty())
            .map(encode_segment)
            .collect::<Vec<_>>()
            .join("/");
        let host = self.host();
        let range = |sep: &str, again: &str| {
            if first == last {
                format!("{first}")
            } else {
                format!("{first}{sep}{again}{last}")
            }
        };
        if self.gitlab {
            format!("{}/-/blob/{commit}/{path}#L{}", self.base, range("-", ""))
        } else if host.contains("bitbucket") {
            format!("{}/src/{commit}/{path}#lines-{}", self.base, range(":", ""))
        } else if host.contains("github") {
            format!("{}/blob/{commit}/{path}#L{}", self.base, range("-", "L"))
        } else {
            // Gitea, Forgejo and Codeberg.
            format!(
                "{}/src/commit/{commit}/{path}#L{}",
                self.base,
                range("-", "L")
            )
        }
    }

    /// The page of an issue or a pull request.
    pub fn issue(&self, n: u32) -> String {
        if self.gitlab {
            format!("{}/-/issues/{n}", self.base)
        } else {
            format!("{}/issues/{n}", self.base)
        }
    }
}

/// A part of a path as it goes in an address: letters, digits and
/// `-._~` as they are, the rest in `%XX`.
fn encode_segment(part: &str) -> String {
    let mut out = String::with_capacity(part.len());
    for b in part.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// What the Markdown holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// The short hash of each commit.
    pub hashes: bool,
    /// The people who wrote the commits.
    pub authors: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            hashes: true,
            authors: true,
        }
    }
}

/// The Markdown of a release: `## [version] - date`, then a part per
/// section with what it holds, then who took part. `heading` names the
/// sections, `contributors` the last part.
pub fn markdown(
    version: &str,
    date: &str,
    entries: &[Entry],
    web: Option<&Web>,
    options: Options,
    heading: impl Fn(Section) -> String,
    contributors: &str,
) -> String {
    let mut out = format!("## [{version}] - {date}\n");
    for section in Section::ALL {
        let lines: Vec<&Entry> = entries
            .iter()
            .filter(|e| e.include && e.section == section)
            .collect();
        if lines.is_empty() {
            continue;
        }
        out.push_str(&format!("\n### {}\n\n", heading(section)));
        for e in lines {
            out.push_str("- ");
            if let Some(scope) = &e.scope {
                out.push_str(&format!("**{scope}:** "));
            }
            out.push_str(&e.text);
            for n in &e.refs {
                match web {
                    Some(w) => out.push_str(&format!(" ([#{n}]({}))", w.issue(*n))),
                    None => out.push_str(&format!(" (#{n})")),
                }
            }
            if options.hashes {
                match web {
                    Some(w) => out.push_str(&format!(" ([{}]({}))", e.short, w.commit(&e.hash))),
                    None => out.push_str(&format!(" ({})", e.short)),
                }
            }
            out.push('\n');
        }
    }
    if options.authors {
        let mut names: Vec<&str> = entries
            .iter()
            .filter(|e| e.include)
            .map(|e| e.author.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        if !names.is_empty() {
            out.push_str(&format!("\n### {contributors}\n\n{}\n", names.join(", ")));
        }
    }
    out
}

/// A changelog with a release put on top of the others: before the first
/// `## ` heading, or after the title; a new changelog when there is none.
pub fn insert(changelog: &str, release: &str) -> String {
    let release = release.trim_end();
    if changelog.trim().is_empty() {
        return format!("# Changelog\n\n{release}\n");
    }
    let mut offset = 0;
    for line in changelog.split_inclusive('\n') {
        // An `Unreleased` part stays on top.
        if line.starts_with("## ") && !is_unreleased(line) {
            return format!(
                "{}{release}\n\n{}",
                &changelog[..offset],
                &changelog[offset..]
            );
        }
        offset += line.len();
    }
    let mut out = changelog.trim_end().to_owned();
    out.push_str("\n\n");
    out.push_str(release);
    out.push('\n');
    out
}

/// Whether a line is the heading of what is not released yet:
/// `## Unreleased`, `## [Unreleased]`.
fn is_unreleased(line: &str) -> bool {
    line.starts_with("## ") && line.to_lowercase().contains("unreleased")
}

/// Where the first part whose heading `wanted` accepts is, its heading
/// included, up to the next `## ` heading; then where its text starts.
fn part(changelog: &str, wanted: impl Fn(&str) -> bool) -> Option<(Range<usize>, usize)> {
    let mut found: Option<(usize, usize)> = None;
    let mut offset = 0;
    for line in changelog.split_inclusive('\n') {
        if line.starts_with("## ") {
            if let Some((start, text)) = found {
                return Some((start..offset, text));
            }
            if wanted(line) {
                found = Some((offset, offset + line.len()));
            }
        }
        offset += line.len();
    }
    found.map(|(start, text)| (start..offset, text))
}

/// The text under `## Unreleased`, without its heading: the notes of the
/// next version, written by hand. None when there is no such part, or
/// nothing in it.
pub fn unreleased(changelog: &str) -> Option<String> {
    let (all, text) = part(changelog, is_unreleased)?;
    let text = changelog[text..all.end].trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The part of a version of VYRON, from its heading `## VYRON X.Y.Z - ` to
/// the next one: the notes of its page on GitHub. None when the version is
/// not there, or says nothing under its heading.
pub fn section(changelog: &str, version: &str) -> Option<String> {
    let heading = format!("## VYRON {version} - ");
    let (all, text) = part(changelog, |line| line.starts_with(&heading))?;
    let said = !changelog[text..all.end].trim().is_empty();
    said.then(|| format!("{}\n", changelog[all].trim_end()))
}

/// The changelog without its `## Unreleased` part: what it said is now
/// said of a version.
pub fn without_unreleased(changelog: &str) -> String {
    match part(changelog, is_unreleased) {
        Some((all, _)) => format!("{}{}", &changelog[..all.start], &changelog[all.end..]),
        None => changelog.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(subject: &str, body: &str) -> LogCommit {
        LogCommit {
            hash: "0123456789abcdef".into(),
            short: "0123456".into(),
            author: "Nora Petit".into(),
            at: 0,
            subject: subject.into(),
            body: body.into(),
        }
    }

    #[test]
    fn sorts_commits_into_sections() {
        let e = entry(&commit("feat(parser): read nested tables (#42)", ""));
        assert_eq!(e.section, Section::Added);
        assert_eq!(e.scope.as_deref(), Some("parser"));
        assert_eq!(e.text, "Read nested tables");
        assert_eq!(e.refs, [42]);
        assert_eq!(
            entry(&commit("fix: crash on empty file.", "")).section,
            Section::Fixed
        );
        assert_eq!(
            entry(&commit("feat!: drop the old API", "")).section,
            Section::Breaking
        );
        assert_eq!(
            entry(&commit(
                "refactor: new config",
                "BREAKING CHANGE: keys renamed"
            ))
            .section,
            Section::Breaking
        );
        assert_eq!(
            entry(&commit("chore(deps): bump serde", "")).section,
            Section::Dependencies
        );
        let ci = entry(&commit("ci: cache the builds", ""));
        assert_eq!(ci.section, Section::Maintenance);
        assert!(!ci.include);
        assert_eq!(
            entry(&commit("Add the dark theme", "")).section,
            Section::Added
        );
        assert_eq!(
            entry(&commit("Corrige le calcul de la TVA", "")).section,
            Section::Fixed
        );
        assert_eq!(
            entry(&commit("Supprime l'ancien export", "")).section,
            Section::Removed
        );
        assert_eq!(
            entry(&commit("Bump regex from 1.11 to 1.12", "")).section,
            Section::Dependencies
        );
        assert_eq!(
            entry(&commit("Unicode Guard : les caractères", "")).section,
            Section::Changed
        );
    }

    #[test]
    fn works_out_the_next_version() {
        let added = vec![entry(&commit("feat: x", ""))];
        let fixed = vec![entry(&commit("fix: x", ""))];
        let broke = vec![entry(&commit("feat!: x", ""))];
        assert_eq!(next_version(Some("v1.4.2"), &added), "v1.5.0");
        assert_eq!(next_version(Some("v1.4.2"), &fixed), "v1.4.3");
        assert_eq!(next_version(Some("v1.4.2"), &broke), "v2.0.0");
        assert_eq!(next_version(Some("0.3.1"), &broke), "0.4.0");
        assert_eq!(next_version(Some("release-2.1"), &fixed), "release-2.1.1");
        assert_eq!(next_version(None, &added), "0.1.0");
        assert_eq!(Version::parse("nightly"), None);
    }

    #[test]
    fn links_to_the_forge() {
        let gh = Web::of("git@github.com:owner/app.git").unwrap();
        assert_eq!(gh.base, "https://github.com/owner/app");
        assert_eq!(gh.commit("abc"), "https://github.com/owner/app/commit/abc");
        assert_eq!(gh.issue(7), "https://github.com/owner/app/issues/7");
        let gl = Web::of("https://user@gitlab.com/group/app.git").unwrap();
        assert_eq!(gl.base, "https://gitlab.com/group/app");
        assert_eq!(gl.issue(7), "https://gitlab.com/group/app/-/issues/7");
        let ssh = Web::of("ssh://git@codeberg.org:22/me/app").unwrap();
        assert_eq!(ssh.base, "https://codeberg.org/me/app");
        assert_eq!(Web::of("/srv/git/app"), None);
    }

    #[test]
    fn links_to_lines_on_each_forge() {
        let gh = Web::of("git@github.com:owner/app.git").unwrap();
        assert_eq!(
            gh.lines("abc", "src/main.rs", 12, 12),
            "https://github.com/owner/app/blob/abc/src/main.rs#L12"
        );
        assert_eq!(
            gh.lines("abc", "docs/Nora Petit é.md", 3, 7),
            "https://github.com/owner/app/blob/abc/docs/Nora%20Petit%20%C3%A9.md#L3-L7"
        );
        let gl = Web::of("https://gitlab.com/group/app.git").unwrap();
        assert_eq!(
            gl.lines("abc", "a.rs", 3, 7),
            "https://gitlab.com/group/app/-/blob/abc/a.rs#L3-7"
        );
        let bb = Web::of("git@bitbucket.org:team/app.git").unwrap();
        assert_eq!(
            bb.lines("abc", "a.rs", 3, 7),
            "https://bitbucket.org/team/app/src/abc/a.rs#lines-3:7"
        );
        assert_eq!(
            bb.commit("abc"),
            "https://bitbucket.org/team/app/commits/abc"
        );
        let cb = Web::of("https://codeberg.org/me/app").unwrap();
        assert_eq!(
            cb.lines("abc", "a.rs", 3, 7),
            "https://codeberg.org/me/app/src/commit/abc/a.rs#L3-L7"
        );
    }

    #[test]
    fn writes_and_inserts_the_release() {
        let mut entries = vec![
            entry(&commit("feat(ui): dark theme (#3)", "")),
            entry(&commit("fix: crash on start", "")),
            entry(&commit("test: more cases", "")),
        ];
        entries[1].author = "Ana Ruiz".into();
        let web = Web::of("git@github.com:o/r.git");
        let md = markdown(
            "v1.1.0",
            "2026-12-06",
            &entries,
            web.as_ref(),
            Options::default(),
            |s| format!("{s:?}"),
            "Contributors",
        );
        assert_eq!(
            md,
            "## [v1.1.0] - 2026-12-06\n\n### Added\n\n- **ui:** Dark theme ([#3](https://github.com/o/r/issues/3)) ([0123456](https://github.com/o/r/commit/0123456789abcdef))\n\n### Fixed\n\n- Crash on start ([0123456](https://github.com/o/r/commit/0123456789abcdef))\n\n### Contributors\n\nAna Ruiz, Nora Petit\n"
        );
        let plain = markdown(
            "1.0.0",
            "2026-12-06",
            &entries[1..2],
            None,
            Options {
                hashes: false,
                authors: false,
            },
            |s| format!("{s:?}"),
            "",
        );
        assert_eq!(
            plain,
            "## [1.0.0] - 2026-12-06\n\n### Fixed\n\n- Crash on start\n"
        );
        assert_eq!(insert("", &plain), format!("# Changelog\n\n{plain}"));
        let old = "# Changelog\n\nAll changes.\n\n## [Unreleased]\n\n## [0.9.0] - 2026-01-01\n\n- Start\n";
        let new = insert(old, &plain);
        assert!(new.starts_with("# Changelog\n\nAll changes.\n\n## [Unreleased]\n\n## [1.0.0]"));
        assert!(new.ends_with("- Crash on start\n\n## [0.9.0] - 2026-01-01\n\n- Start\n"));
        assert_eq!(insert("# Changes\n", "## [1]"), "# Changes\n\n## [1]\n");
    }

    /// A changelog with what is not released yet, a preview and the version
    /// before it.
    const VERSIONS: &str = "# Changelog\n\n## Unreleased\n\n### English\n\nFaster.\n\n\
        ## VYRON 0.2.0-beta.1 - 2026-12-20\n\nA preview.\n\n\
        ## VYRON 0.1.0 - 2026-12-01\n\n- Start\n";

    #[test]
    fn the_part_of_a_version_is_found() {
        assert_eq!(
            section(VERSIONS, "0.2.0-beta.1").as_deref(),
            Some("## VYRON 0.2.0-beta.1 - 2026-12-20\n\nA preview.\n")
        );
        // The last one goes to the end.
        assert_eq!(
            section(VERSIONS, "0.1.0").as_deref(),
            Some("## VYRON 0.1.0 - 2026-12-01\n\n- Start\n")
        );
        // Neither the preview of the version, nor a longer number.
        for other in ["0.2.0", "0.2", "0.1", "10.1.0", "Unreleased"] {
            assert_eq!(section(VERSIONS, other), None, "{other}");
        }
        // A heading alone says nothing of a version.
        let empty = "## VYRON 0.2.0 - 2026-12-20\n\n## VYRON 0.1.0 - 2026-12-01\n\n- Start\n";
        assert_eq!(section(empty, "0.2.0"), None);
    }

    #[test]
    fn what_is_not_released_yet_is_read_and_taken_out() {
        assert_eq!(
            unreleased(VERSIONS).as_deref(),
            Some("### English\n\nFaster.")
        );
        let without = without_unreleased(VERSIONS);
        assert_eq!(
            without,
            VERSIONS.replace("## Unreleased\n\n### English\n\nFaster.\n\n", "")
        );
        assert_eq!(unreleased(&without), None);
        assert_eq!(without_unreleased(&without), without);
        // A part without a text, as other changelogs keep it: nothing to say.
        assert_eq!(unreleased("## [Unreleased]\n\n## [1.0.0]\n\n- A\n"), None);
        assert_eq!(unreleased(""), None);
    }

    /// The notes the next version will have, if they are written.
    #[test]
    fn the_next_notes_are_in_three_languages() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../CHANGELOG.md");
        let text = std::fs::read_to_string(file).unwrap();
        let Some(next) = unreleased(&text) else {
            return;
        };
        // The window of the updates shows one language only, from its heading
        // to the next one or to the line that closes the notes.
        assert!(!next.lines().any(|l| l.trim() == "---"), "{next}");
        for locale in vyron_core::Locale::ALL {
            let heading = format!("### {}", locale.native_name());
            let mut lines = next.lines().skip_while(|l| l.trim_end() != heading);
            assert!(lines.next().is_some(), "{heading} is missing");
            let mut said = lines.take_while(|l| !l.starts_with("### "));
            assert!(said.any(|l| !l.trim().is_empty()), "{heading} is empty");
        }
        // As many points in each: a warning is not forgotten in one of them.
        let points: Vec<usize> = next
            .split("\n### ")
            .map(|part| part.lines().filter(|l| l.starts_with("- ")).count())
            .collect();
        assert_eq!(points.len(), vyron_core::Locale::ALL.len(), "{points:?}");
        assert!(points.windows(2).all(|p| p[0] == p[1]), "{points:?}");
        // The pages they lead to, each in its own language.
        let folders = [
            (vyron_core::Locale::Fr, "docs/guides/fr/"),
            (vyron_core::Locale::En, "docs/guides/en/"),
            (vyron_core::Locale::Es, "docs/guides/es/"),
        ];
        for (locale, folder) in folders {
            let heading = format!("### {}\n", locale.native_name());
            let part = next.split_once(&heading).map_or("", |(_, after)| after);
            let part = part.split("\n### ").next().unwrap_or_default();
            for page in part.split("/blob/master/").skip(1) {
                let page = page.split_whitespace().next().unwrap_or_default();
                assert!(page.starts_with(folder), "{heading}{page}");
                let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
                assert!(std::path::Path::new(root).join(page).is_file(), "{page}");
            }
        }
    }
}
