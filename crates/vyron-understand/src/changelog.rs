//! Changelog Writer: the commits since the last tag sorted into the
//! sections of a changelog (added, fixed, changed…), the next version
//! worked out from them, and the Markdown written for the release.

use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;
use vyron_git::LogCommit;
use vyron_git::online::{Address, Kind};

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

/// The software of a site: each has its own way to write its pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    /// github.com, or a server that has its name.
    GitHub,
    /// GitLab, whose paths have `/-/`.
    GitLab,
    /// Gitea, Forgejo and Codeberg; and any site not known.
    Gitea,
    /// bitbucket.org.
    Bitbucket,
    /// Bitbucket Data Center, on a server.
    BitbucketServer,
    /// Azure DevOps.
    Azure,
}

impl Site {
    /// The software of the page of a project, that is at its path.
    fn of(page: &str) -> Site {
        let mut parts = page.split('/').skip(2);
        let host = without_port(parts.next().unwrap_or_default()).to_ascii_lowercase();
        match Kind::of_host(&host) {
            Some(Kind::GitHub) => return Site::GitHub,
            Some(Kind::GitLab) => return Site::GitLab,
            Some(Kind::Gitea) => return Site::Gitea,
            Some(Kind::Bitbucket) => return Site::Bitbucket,
            _ => {}
        }
        // A GitLab may be in a folder of its site: `example.com/gitlab/…`.
        // The name of the project itself says nothing of the site.
        let mut folders: Vec<&str> = parts.collect();
        folders.pop();
        if host.contains("gitlab") || folders.iter().any(|f| f.contains("gitlab")) {
            Site::GitLab
        } else if host.contains("bitbucket") {
            Site::Bitbucket
        } else if host.contains("github") {
            Site::GitHub
        } else {
            Site::Gitea
        }
    }
}

/// The host alone: `example.com:8443` → `example.com`.
fn without_port(host: &str) -> &str {
    host.split(':').next().unwrap_or(host)
}

/// The host of the pages, for one that only answers Git: the sites have
/// another name for SSH through the port 443, that networks leave open.
fn with_pages(host: &str) -> &str {
    match host {
        "ssh.github.com" => "github.com",
        "altssh.gitlab.com" => "gitlab.com",
        "altssh.bitbucket.org" => "bitbucket.org",
        _ => host,
    }
}

/// Where the project lives on the web, for links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Web {
    /// `https://github.com/owner/repo`.
    pub base: String,
    /// The software of the site.
    pub site: Site,
}

impl Web {
    /// The page of a remote: `git@github.com:o/r.git` →
    /// `https://github.com/o/r`.
    pub fn of(remote: &str) -> Option<Web> {
        if let Some(web) = Web::elsewhere(remote) {
            return Some(web);
        }
        let r = remote.trim().trim_end_matches('/').trim_end_matches(".git");
        let base = if let Some(rest) = r.strip_prefix("git@") {
            let (host, path) = rest.split_once(':')?;
            format!("https://{}/{path}", with_pages(host))
        } else if let Some(rest) = r.strip_prefix("ssh://") {
            let rest = rest.split_once('@').map_or(rest, |(_, h)| h);
            let (host, path) = rest.split_once('/')?;
            let host = host.split(':').next().unwrap_or(host);
            format!("https://{}/{path}", with_pages(host))
        } else if r.starts_with("https://") || r.starts_with("http://") {
            // Without the user a URL may carry.
            let (scheme, rest) = r.split_once("://")?;
            let rest = rest.split_once('@').map_or(rest, |(_, h)| h);
            format!("{scheme}://{rest}")
        } else {
            return None;
        };
        let site = Site::of(&base);
        Some(Web { base, site })
    }

    /// The page of a remote whose address for Git is not that of its page:
    /// Azure DevOps and Bitbucket Data Center.
    fn elsewhere(remote: &str) -> Option<Web> {
        let remote = remote.trim();
        let (scheme, whole) = match remote.split_once("://") {
            // Nothing is asked here: an address in clear is read as the
            // others are, and its page is in clear too.
            Some(("http", rest)) => ("http", format!("https://{rest}")),
            // On a server, Azure DevOps has the path of its page over SSH
            // too. The port of SSH is not that of the web.
            Some(("ssh", rest)) if rest.contains("/_git/") => {
                let (authority, path) = rest.split_once('/')?;
                let host = authority.rsplit('@').next().unwrap_or_default();
                ("https", format!("https://{}/{path}", without_port(host)))
            }
            Some(_) => ("https", remote.to_owned()),
            // `git@ssh.dev.azure.com:v3/…` is coded as a page is, and is read
            // as one when it is written in full.
            None => match remote.split_once(":v3/") {
                Some((host, path)) if !host.contains('/') => {
                    ("https", format!("ssh://{host}/v3/{path}"))
                }
                _ => ("https", remote.to_owned()),
            },
        };
        let mut address = Address::parse(&whole).ok()?;
        let host = without_port(address.host()).to_owned();
        let site = match Kind::of_host(&host) {
            Some(Kind::Azure) => Site::Azure,
            Some(Kind::BitbucketServer) => Site::BitbucketServer,
            Some(_) => return None,
            // The name of the software is only a part of the name.
            None if host.contains("gitlab") || host.contains("github") => return None,
            None if host.contains("bitbucket") => {
                address = Address::parse_as(&whole, Some(Kind::BitbucketServer)).ok()?;
                Site::BitbucketServer
            }
            // Nothing else has `/_git/`. The `/scm/` of Data Center may be a
            // group of GitLab, or the folder of a Gitea: it tells nothing.
            None if address.kind() == Kind::Azure => Site::Azure,
            None => return None,
        };
        let page = address.page()?;
        let (_, rest) = page.split_once("://")?;
        Some(Web {
            base: format!("{scheme}://{rest}"),
            site,
        })
    }

    /// The page of a commit.
    pub fn commit(&self, hash: &str) -> String {
        let commit = match self.site {
            Site::GitLab => "-/commit",
            Site::Bitbucket | Site::BitbucketServer => "commits",
            Site::GitHub | Site::Gitea | Site::Azure => "commit",
        };
        format!("{}/{commit}/{hash}", self.base)
    }

    /// The page of lines `first..=last` (from 1) of a file at a commit,
    /// the path relative to the root of the repository.
    ///
    /// The forms of Azure DevOps and of Bitbucket Data Center are in no
    /// documentation: they are those their own pages have.
    pub fn lines(&self, commit: &str, path: &str, first: usize, last: usize) -> String {
        let base = &self.base;
        let path: String = path
            .split(['/', '\\'])
            .filter(|p| !p.is_empty())
            .map(encode_segment)
            .collect::<Vec<_>>()
            .join("/");
        let range = |sep: &str, again: &str| {
            if first == last {
                format!("{first}")
            } else {
                format!("{first}{sep}{again}{last}")
            }
        };
        match self.site {
            Site::GitLab => format!("{base}/-/blob/{commit}/{path}#L{}", range("-", "")),
            Site::Bitbucket => format!("{base}/src/{commit}/{path}#lines-{}", range(":", "")),
            Site::GitHub => format!("{base}/blob/{commit}/{path}#L{}", range("-", "L")),
            Site::Gitea => format!("{base}/src/commit/{commit}/{path}#L{}", range("-", "L")),
            Site::BitbucketServer => {
                format!("{base}/browse/{path}?at={commit}#{}", range("-", ""))
            }
            // The path is a value here, its `/` coded too. The start of the
            // line after the last one is the end of the last one.
            Site::Azure => format!(
                "{base}?path=%2F{}&version=GC{commit}&line={first}&lineEnd={}\
                 &lineStartColumn=1&lineEndColumn=1&_a=contents",
                path.replace('/', "%2F"),
                last + 1
            ),
        }
    }

    /// The page of an issue or a pull request.
    pub fn issue(&self, n: u32) -> String {
        let base = &self.base;
        match self.site {
            Site::GitLab => format!("{base}/-/issues/{n}"),
            Site::GitHub | Site::Gitea | Site::Bitbucket => format!("{base}/issues/{n}"),
            // It has no issues of its own.
            Site::BitbucketServer => format!("{base}/pull-requests/{n}"),
            // The work items are those of the project around the repository.
            Site::Azure => {
                let project = base.rsplit_once("/_git/").map_or(&**base, |(p, _)| p);
                format!("{project}/_workitems/edit/{n}")
            }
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

/// Where the release `tag` is, as [`insert`] put it, or else under its number
/// as a person writes it: `## 1.2.0`, `## [1.2.0] - 2026-12-20`. A tag with a
/// name, `shop-1.2.0`, is not found by its number: it may be that of another.
fn of_release(changelog: &str, tag: &str) -> Option<(Range<usize>, usize)> {
    let heading = format!("## [{tag}]");
    let number = |text: &str| {
        let text = text.trim_start_matches('[');
        let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
        let more = |c: char| !matches!(c, '0'..='9' | 'a'..='z' | 'A'..='Z' | '.' | '-' | '+');
        let number = text.split(more).next().unwrap_or_default();
        let is_one = number.starts_with(|c: char| c.is_ascii_digit()) && number.contains('.');
        is_one.then(|| number.to_owned())
    };
    part(changelog, |line| line.starts_with(&heading)).or_else(|| {
        let wanted = number(tag)?;
        let is = |line: &str| line.strip_prefix("## ").and_then(number);
        part(changelog, |line| is(line).as_ref() == Some(&wanted))
    })
}

/// Whether the release `tag` has its heading, whatever is under it.
pub fn has_release(changelog: &str, tag: &str) -> bool {
    of_release(changelog, tag).is_some()
}

/// The notes of the release `tag`, without their heading. None when it is not
/// there, or says nothing.
pub fn release(changelog: &str, tag: &str) -> Option<String> {
    let (all, text) = of_release(changelog, tag)?;
    let text = changelog[text..all.end].trim();
    (!text.is_empty()).then(|| text.to_owned())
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
    fn links_to_azure_devops() {
        let page = "https://dev.azure.com/nora/Mes%20Cartes/_git/app";
        for remote in [
            "https://dev.azure.com/nora/Mes%20Cartes/_git/app",
            "https://nora@dev.azure.com/nora/Mes%20Cartes/_git/app",
            "git@ssh.dev.azure.com:v3/nora/Mes%20Cartes/app",
            "ssh://git@ssh.dev.azure.com:22/v3/nora/Mes%20Cartes/app",
            "nora@vs-ssh.visualstudio.com:v3/nora/Mes%20Cartes/app",
        ] {
            let web = Web::of(remote).unwrap();
            assert_eq!((web.base.as_str(), web.site), (page, Site::Azure));
        }
        let web = Web::of("git@ssh.dev.azure.com:v3/nora/Équipe/app").unwrap();
        let project = "https://dev.azure.com/nora/%C3%89quipe";
        assert_eq!(web.base, format!("{project}/_git/app"));
        assert_eq!(web.commit("abc"), format!("{project}/_git/app/commit/abc"));
        assert_eq!(web.issue(7), format!("{project}/_workitems/edit/7"));
        assert_eq!(
            web.lines("abc", "src/été 1.rs", 3, 7),
            format!(
                "{project}/_git/app?path=%2Fsrc%2F%C3%A9t%C3%A9%201.rs&version=GCabc\
                 &line=3&lineEnd=8&lineStartColumn=1&lineEndColumn=1&_a=contents"
            )
        );
        // The address from before dev.azure.com.
        let old = Web::of("https://nora.visualstudio.com/App/_git/app").unwrap();
        assert_eq!(
            old.commit("abc"),
            "https://nora.visualstudio.com/App/_git/app/commit/abc"
        );
        assert_eq!(
            old.issue(7),
            "https://nora.visualstudio.com/App/_workitems/edit/7"
        );
    }

    #[test]
    fn links_to_a_bitbucket_of_ones_own() {
        let page = "https://bitbucket.example.com/projects/APP/repos/maps";
        for remote in [
            "https://nora@bitbucket.example.com/scm/APP/maps.git",
            "ssh://git@bitbucket.example.com:7999/APP/maps.git",
            "git@bitbucket.example.com:APP/maps.git",
        ] {
            let web = Web::of(remote).unwrap();
            assert_eq!((web.base.as_str(), web.site), (page, Site::BitbucketServer));
        }
        let web = Web::of("ssh://git@bitbucket.example.com:7999/~nora/maps.git").unwrap();
        let page = "https://bitbucket.example.com/users/nora/repos/maps";
        assert_eq!(web.base, page);
        assert_eq!(web.commit("abc"), format!("{page}/commits/abc"));
        assert_eq!(web.issue(7), format!("{page}/pull-requests/7"));
        assert_eq!(
            web.lines("abc", "docs/été 1.md", 3, 7),
            format!("{page}/browse/docs/%C3%A9t%C3%A9%201.md?at=abc#3-7")
        );
        assert_eq!(
            web.lines("abc", "a.rs", 3, 3),
            format!("{page}/browse/a.rs?at=abc#3")
        );
        // The one of the site has issues, and pages of its own.
        let cloud = Web::of("ssh://git@bitbucket.org/nora/maps.git").unwrap();
        assert_eq!(cloud.site, Site::Bitbucket);
        assert_eq!(cloud.issue(7), "https://bitbucket.org/nora/maps/issues/7");
    }

    #[test]
    fn the_folders_of_a_server_do_not_change_its_software() {
        // `/scm/` is in the addresses of Bitbucket Data Center, and may be
        // anywhere else.
        for (remote, lines) in [
            (
                "https://gitlab-corp.example.com/scm/tools/app.git",
                "https://gitlab-corp.example.com/scm/tools/app/-/blob/abc/a.rs#L3-7",
            ),
            (
                "https://mygitlab.example.com/scm/tools/app.git",
                "https://mygitlab.example.com/scm/tools/app/-/blob/abc/a.rs#L3-7",
            ),
            (
                "https://example.com/scm/nora/app.git",
                "https://example.com/scm/nora/app/src/commit/abc/a.rs#L3-L7",
            ),
            // A GitLab in a folder of its site.
            (
                "https://example.com/gitlab/nora/app.git",
                "https://example.com/gitlab/nora/app/-/blob/abc/a.rs#L3-7",
            ),
            (
                "https://example.com/tools/gitlab/nora/app.git",
                "https://example.com/tools/gitlab/nora/app/-/blob/abc/a.rs#L3-7",
            ),
        ] {
            let web = Web::of(remote).unwrap();
            assert_eq!(web.lines("abc", "a.rs", 3, 7), lines);
        }
    }

    #[test]
    fn a_project_named_after_another_software_stays_on_its_site() {
        for (remote, commit) in [
            (
                "https://github.com/nora/gitlab-runner.git",
                "https://github.com/nora/gitlab-runner/commit/abc",
            ),
            (
                "https://github.com/gitlab-org/app.git",
                "https://github.com/gitlab-org/app/commit/abc",
            ),
            (
                "git@bitbucket.org:nora/gitlab-tools.git",
                "https://bitbucket.org/nora/gitlab-tools/commits/abc",
            ),
            (
                "https://codeberg.org/nora/gitlab-tools",
                "https://codeberg.org/nora/gitlab-tools/commit/abc",
            ),
            (
                "https://code.example.com:8443/nora/gitlab-tools.git",
                "https://code.example.com:8443/nora/gitlab-tools/commit/abc",
            ),
            (
                "https://gitlab.com/nora/github-tools.git",
                "https://gitlab.com/nora/github-tools/-/commit/abc",
            ),
        ] {
            assert_eq!(Web::of(remote).unwrap().commit("abc"), commit);
        }
    }

    #[test]
    fn a_server_in_clear_or_over_ssh_has_the_links_of_its_software() {
        for (remote, page, site) in [
            (
                "ssh://tfs.example.com:22/tfs/DefaultCollection/App/_git/app",
                "https://tfs.example.com/tfs/DefaultCollection/App/_git/app",
                Site::Azure,
            ),
            (
                "http://nora@tfs:8080/tfs/DefaultCollection/App/_git/app",
                "http://tfs:8080/tfs/DefaultCollection/App/_git/app",
                Site::Azure,
            ),
            (
                "ssh://nora@nora.visualstudio.com:22/App/_git/app",
                "https://nora.visualstudio.com/App/_git/app",
                Site::Azure,
            ),
            (
                "http://bitbucket.example.com:7990/scm/app/maps.git",
                "http://bitbucket.example.com:7990/projects/app/repos/maps",
                Site::BitbucketServer,
            ),
            (
                "ssh://git@bitbucket-corp.example.com:7999/app/maps.git",
                "https://bitbucket-corp.example.com/projects/app/repos/maps",
                Site::BitbucketServer,
            ),
            // The others in clear are as they were.
            (
                "http://git.example.com:3000/nora/app.git",
                "http://git.example.com:3000/nora/app",
                Site::Gitea,
            ),
        ] {
            let web = Web::of(remote).unwrap();
            assert_eq!((web.base.as_str(), web.site), (page, site));
        }
    }

    #[test]
    fn ssh_through_the_port_443_leads_to_the_site() {
        for (remote, page, site) in [
            (
                "ssh://git@altssh.bitbucket.org:443/nora/app.git",
                "https://bitbucket.org/nora/app",
                Site::Bitbucket,
            ),
            (
                "ssh://git@ssh.github.com:443/nora/app.git",
                "https://github.com/nora/app",
                Site::GitHub,
            ),
            (
                "ssh://git@altssh.gitlab.com:443/nora/app.git",
                "https://gitlab.com/nora/app",
                Site::GitLab,
            ),
        ] {
            let web = Web::of(remote).unwrap();
            assert_eq!((web.base.as_str(), web.site), (page, site));
        }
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

    /// Each project writes its headings its own way.
    #[test]
    fn a_release_is_found_as_people_write_it() {
        for heading in [
            "[v1.5.0] - 2026-12-29",
            "[1.5.0] - 2026-12-29",
            "1.5.0 (2026-12-29)",
            "v1.5.0",
            "[1.5.0](https://example.com/compare/v1.4.0...v1.5.0)",
        ] {
            let text = format!(
                "# Changelog\n\n## 1.5.0-rc.1\n\nEarly.\n\n## {heading}\n\n- Cards\n\n## [1.4.0]\n\n- Start\n"
            );
            assert_eq!(
                release(&text, "v1.5.0").as_deref(),
                Some("- Cards"),
                "{text}"
            );
            assert_eq!(release(&text, "v1.5.0-rc.1").as_deref(), Some("Early."));
            for other in ["v1.5", "v11.5.0", "v5.0", "shop-1.5.0", "latest"] {
                assert!(!has_release(&text, other), "{other}");
            }
        }
        // The name of the tag comes first.
        let two = "## 1.5.0\n\nBy hand.\n\n## [v1.5.0]\n\nHere.\n";
        assert_eq!(release(two, "v1.5.0").as_deref(), Some("Here."));
        // A heading alone is there, and says nothing.
        assert!(has_release("## 1.5.0\n", "v1.5.0"));
        assert_eq!(release("## 1.5.0\n", "v1.5.0"), None);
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
