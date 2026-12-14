//! The links of Markdown checked as you write, without a language server:
//! a file that is not there, a title the document does not have. They are
//! put with the problems, underlined in the text.

use crate::document::Document;
use crate::markdown::{Block, Placed, parse, slug};
use crate::workbench::Workbench;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::collections::{HashMap, HashSet};
use std::ops::Range as Span;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::{Language, Strings};
use vyron_filesystem::project::Job;
use vyron_lsp::Value;
use vyron_lsp::proto::{Diagnostic, Encoding, Location, Position, Range, Severity};

/// Past this, a file is not checked.
const MAX_CHECKED: usize = 2_000_000;
/// Past this, another Markdown file is not read to find its titles.
const MAX_READ: u64 = 4_000_000;
/// The files on the disk change too: everything is checked again after this.
const AGAIN: Duration = Duration::from_secs(4);

/// What the links of the open documents were last seen as.
#[derive(Default)]
pub(crate) struct LinkCheck {
    /// The version of each document checked last, and when.
    checked: HashMap<u64, (u64, Instant)>,
    /// The files whose problems were found here, not by a server.
    owned: HashSet<PathBuf>,
    /// The fixes offered for the link at the caret, in the palette.
    fixes: Vec<Fix>,
    /// The Markdown files of the project being brought up to date after
    /// a rename, on threads of their own.
    following: Vec<Following>,
}

/// The links of the files on the disk following a file renamed or moved.
struct Following {
    job: Job<OnDisk>,
    /// The files looked at so far.
    looked: Arc<AtomicUsize>,
    /// What the open documents had changed already: links, documents.
    open: (usize, usize),
}

/// What the files on the disk changed.
#[derive(Default)]
struct OnDisk {
    /// The links changed.
    links: usize,
    /// The files written.
    files: usize,
    /// The files that could not be written, and why.
    failed: Vec<String>,
}

/// Past this, the project is not looked at further for Markdown files.
const MOST_LOOKED: usize = 500_000;

impl LinkCheck {
    /// Whether the links of files on the disk are being brought up to date.
    pub(crate) fn following(&self) -> bool {
        !self.following.is_empty()
    }

    /// The files looked at so far by the updates running.
    pub(crate) fn looked(&self) -> usize {
        self.following
            .iter()
            .map(|f| f.looked.load(Ordering::Relaxed))
            .sum()
    }
}

/// Every Markdown file of `base`, but in the folders of `skip` and those
/// hidden, of builds or of packages; counted in `looked`, stopped by
/// `cancel`.
fn all_markdown_files(
    base: &Path,
    skip: &[PathBuf],
    looked: &AtomicUsize,
    cancel: &AtomicBool,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut queue = std::collections::VecDeque::from([base.to_path_buf()]);
    while let Some(dir) = queue.pop_front() {
        if cancel.load(Ordering::Relaxed) || looked.load(Ordering::Relaxed) >= MOST_LOOKED {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name == "target" || name == "node_modules" {
                continue;
            }
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if !skip.contains(&path) {
                    queue.push_back(path);
                }
                continue;
            }
            looked.fetch_add(1, Ordering::Relaxed);
            let lower = name.to_lowercase();
            if lower.ends_with(".md") || lower.ends_with(".markdown") {
                out.push(path);
            }
        }
    }
    out
}

/// Brings the links of the Markdown files of `scope` on the disk up to
/// date after `from` became `to`, but those of `open` (their documents
/// are, in the editor).
fn follow_on_disk(
    scope: &Path,
    open: &HashSet<PathBuf>,
    (from, to): (&Path, &Path),
    looked: &AtomicUsize,
    cancel: &AtomicBool,
) -> OnDisk {
    const MOST: u64 = 2_000_000;
    // The folders Git leaves out whole: built, downloaded, not written.
    let skip = vyron_git::Repo::discover(scope)
        .map(|r| r.ignored_folders(scope))
        .unwrap_or_default();
    let mut done = OnDisk::default();
    for file in all_markdown_files(scope, &skip, looked, cancel) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if open.contains(&file) {
            continue;
        }
        // Where it was before: elsewhere if it moved with the rest.
        let before = vyron_filesystem::ops::moved(&file, to, from).unwrap_or(file.clone());
        let (Some(old_dir), Some(new_dir)) = (before.parent(), file.parent()) else {
            continue;
        };
        let small = std::fs::metadata(&file).is_ok_and(|m| m.len() <= MOST);
        let Some(text) = small.then(|| std::fs::read_to_string(&file).ok()).flatten() else {
            continue;
        };
        let edits = follow_move(&text, old_dir, new_dir, from, to);
        if edits.is_empty() {
            continue;
        }
        let mut chars: Vec<char> = text.chars().collect();
        for (range, new) in edits.iter().rev() {
            chars.splice(range.clone(), new.chars());
        }
        let new: String = chars.into_iter().collect();
        match std::fs::write(&file, new) {
            Ok(()) => {
                done.links += edits.len();
                done.files += 1;
            }
            Err(e) => done.failed.push(format!("{}: {e}", file.display())),
        }
    }
    done
}

/// The actions of the palette are those of this, not of a server.
pub(crate) const LOCAL: usize = usize::MAX;

/// A fix of a broken link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fix {
    /// Another address in place of the one there: where it is, in chars.
    Replace(Span<usize>, String),
    /// Makes the file that is not there.
    Create(PathBuf),
}

/// What is wrong with a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Broken {
    /// The file it leads to is not there.
    NoFile(String),
    /// This document has no title with this anchor.
    NoTitle(String),
    /// The other document has no title with this anchor: anchor, file.
    NoTitleIn(String, String),
}

/// A broken link: where it leads, in chars, and what is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrokenLink {
    /// The start of its address, in chars.
    pub start: usize,
    /// Its end.
    pub end: usize,
    /// What is wrong.
    pub broken: Broken,
}

/// The longest passage shown when the pointer rests on a link, in lines.
const SECTION: usize = 14;

/// A title of a Markdown text: its anchor as GitHub makes it, the line
/// where it is, from 0, and its level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    /// Its anchor.
    pub anchor: String,
    /// Its line, from 0.
    pub line: usize,
    /// From 1 to 6.
    pub level: u8,
}

/// The titles of a Markdown text, with their lines.
pub fn headings(text: &str) -> Vec<Heading> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM;
    let mut found: Vec<(String, usize, u8)> = Vec::new();
    let mut current: Option<(String, usize, u8)> = None;
    let mut notes = 0usize;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(Tag::FootnoteDefinition(_)) => notes += 1,
            Event::End(TagEnd::FootnoteDefinition) => notes = notes.saturating_sub(1),
            Event::Start(Tag::Heading { level, .. }) if notes == 0 => {
                let line = text[..range.start].matches('\n').count();
                current = Some((String::new(), line, level as u8));
            }
            Event::Text(s) | Event::Code(s) => {
                if let Some(c) = &mut current {
                    c.0.push_str(&s);
                }
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some(c) = current.take() {
                    found.push(c);
                }
            }
            _ => {}
        }
    }
    // The anchors are those of the preview, matched in order.
    let mut out = Vec::new();
    let mut from = 0;
    for (anchor, title) in titles(&parse(text)) {
        if let Some(i) = found[from..]
            .iter()
            .position(|f| f.0.trim() == title.trim())
        {
            let (_, line, level) = found[from + i];
            out.push(Heading {
                anchor,
                line,
                level,
            });
            from += i + 1;
        }
    }
    out
}

/// The passage a title starts, up to the next title as high: at most
/// `SECTION` lines.
pub fn section(text: &str, line: usize) -> Option<String> {
    let all = headings(text);
    let at = all.iter().position(|h| h.line == line)?;
    let level = all[at].level;
    let end = all[at + 1..]
        .iter()
        .find(|h| h.level <= level)
        .map_or(usize::MAX, |h| h.line);
    let lines: Vec<&str> = text
        .split('\n')
        .skip(line)
        .take(end.saturating_sub(line).min(SECTION))
        .collect();
    let mut out = lines.join("\n");
    out.truncate(out.trim_end().len());
    Some(out)
}

/// The line of `#L12` (and `#L12-L20`, `#L12C3`), as GitHub writes them.
fn github_line(anchor: &str) -> Option<usize> {
    let digits: String = anchor
        .strip_prefix('L')?
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits
        .parse::<usize>()
        .ok()
        .filter(|n| *n > 0)
        .map(|n| n - 1)
}

/// Where a link of Markdown leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Followed {
    /// The file, none for the document itself.
    pub path: Option<PathBuf>,
    /// The line, from 0: the title the anchor names, or the top.
    pub line: usize,
    /// The passage of the title, when the anchor names one.
    pub section: Option<String>,
}

/// Where the Markdown link at a byte of a text leads, and the bytes it
/// covers: a link `[text](address)` or `[text][name]`, the address of a
/// definition `[name]: address`, a note `[^1]`. None for a web address,
/// a file that is not there, a title this text does not have.
pub fn follow_at(text: &str, at: usize, base: Option<&Path>) -> Option<(Span<usize>, Followed)> {
    if text.len() > MAX_CHECKED {
        return None;
    }
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM;
    let mut link: Option<(Span<usize>, String)> = None;
    let mut note: Option<(Span<usize>, String)> = None;
    let mut notes: HashMap<String, usize> = HashMap::new();
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. })
                if range.start <= at && at < range.end =>
            {
                link = Some((range, dest_url.trim().to_owned()));
            }
            Event::FootnoteReference(label) if range.start <= at && at < range.end => {
                note = Some((range, label.to_string()));
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                let line = text[..range.start].matches('\n').count();
                notes.entry(label.to_string()).or_insert(line);
            }
            _ => {}
        }
    }
    if let Some((range, label)) = note {
        let line = *notes.get(&label)?;
        let followed = Followed {
            path: None,
            line,
            section: None,
        };
        return Some((range, followed));
    }
    if link.is_none() {
        link = addresses(text)
            .into_iter()
            .filter(|(start, url)| *start <= at && at <= start + url.len())
            .map(|(start, url)| (start..start + url.len(), url))
            .next_back();
    }
    let (range, url) = link.filter(|(_, u)| !u.is_empty() && !elsewhere(u))?;
    Some((range, resolve(text, &url, base)?))
}

/// Where an address written in a Markdown text leads, from the folder of
/// that text: none for a web address, a file that is not there, a title
/// the text does not have.
pub fn resolve(text: &str, url: &str, base: Option<&Path>) -> Option<Followed> {
    if url.is_empty() || elsewhere(url) {
        return None;
    }
    let (file, anchor) = url.split_once('#').unwrap_or((url, ""));
    let file = file.split('?').next().unwrap_or(file);
    let anchor = decode(anchor);
    let (path, source) = if file.is_empty() {
        (None, Some(text.to_owned()))
    } else {
        let path = base?.join(decode(file));
        if !path.is_file() {
            return None;
        }
        let markdown = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"));
        let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_READ);
        let source = (markdown && small && !anchor.is_empty())
            .then(|| std::fs::read_to_string(&path).ok())
            .flatten();
        (Some(path), source)
    };
    let mut followed = Followed {
        path,
        line: 0,
        section: None,
    };
    if let Some(n) = github_line(&anchor).filter(|_| source.is_none() || file.is_empty()) {
        followed.line = n;
    } else if !anchor.is_empty()
        && let Some(source) = &source
    {
        let lower = anchor.to_lowercase();
        let found = headings(source)
            .into_iter()
            .find(|h| h.anchor == anchor || h.anchor == lower);
        match found {
            Some(h) => {
                followed.line = h.line;
                followed.section = section(source, h.line);
            }
            // A title this document does not have leads nowhere.
            None if file.is_empty() => return None,
            None => {}
        }
    } else if file.is_empty() {
        return None;
    }
    Some(followed)
}

/// The links of a Markdown text, written in the file `from`, that lead to
/// the file `to` (to its title `anchor`, when one is given): the line and
/// the column of each, from 0, in chars.
pub fn links_to(text: &str, from: &Path, to: &Path, anchor: Option<&str>) -> Vec<(usize, usize)> {
    let same = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| plain_path(p));
    let dir = from.parent().unwrap_or(Path::new(""));
    let to = same(to);
    let mut out = Vec::new();
    for (at, url) in addresses(text) {
        if elsewhere(&url) {
            continue;
        }
        let (file, written) = url.split_once('#').unwrap_or((url.as_str(), ""));
        let file = file.split('?').next().unwrap_or(file);
        // A document does not use itself by its own anchors, as a file.
        if file.is_empty() && anchor.is_none() {
            continue;
        }
        let path = if file.is_empty() {
            from.to_path_buf()
        } else {
            dir.join(decode(file))
        };
        if same(&path) != to {
            continue;
        }
        if let Some(anchor) = anchor {
            let written = decode(written);
            if written != anchor && written.to_lowercase() != anchor {
                continue;
            }
        }
        let line = text[..at].matches('\n').count();
        let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
        out.push((line, text[start..at].chars().count()));
    }
    out
}

/// Where the text of a title is on its line, in chars: after the `#` of
/// a title `## Text ##`, or the whole line of one underlined with `===`.
pub fn title_span(line: &str) -> Option<Span<usize>> {
    let chars: Vec<char> = line.trim_end_matches(['\n', '\r']).chars().collect();
    let indent = chars.iter().take_while(|c| **c == ' ').count();
    let mut end = chars.len();
    while end > indent && chars[end - 1].is_whitespace() {
        end -= 1;
    }
    if chars.get(indent) != Some(&'#') {
        return (end > indent).then_some(indent..end);
    }
    let hashes = chars[indent..].iter().take_while(|c| **c == '#').count();
    let mut start = indent + hashes;
    while start < end && chars[start].is_whitespace() {
        start += 1;
    }
    // A closing `##`, after a space.
    let closing = chars[start..end]
        .iter()
        .rev()
        .take_while(|c| **c == '#')
        .count();
    if closing > 0 && end - closing > start && chars[end - closing - 1].is_whitespace() {
        end -= closing;
        while end > start && chars[end - 1].is_whitespace() {
            end -= 1;
        }
    }
    Some(start..end)
}

/// The edits that write again the anchors of the links of a Markdown text,
/// written in the file `from`, that lead to the titles of the file `to`
/// whose anchors changed: `renamed` gives the new anchor of each old one.
pub fn rename_anchors(
    text: &str,
    from: &Path,
    to: &Path,
    renamed: &HashMap<String, String>,
) -> Vec<(Span<usize>, String)> {
    let same = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| plain_path(p));
    let dir = from.parent().unwrap_or(Path::new(""));
    let to = same(to);
    let mut edits = Vec::new();
    for (at, url) in addresses(text) {
        if elsewhere(&url) {
            continue;
        }
        let Some((file, written)) = url.split_once('#') else {
            continue;
        };
        let file = file.split('?').next().unwrap_or(file);
        let path = if file.is_empty() {
            from.to_path_buf()
        } else {
            dir.join(decode(file))
        };
        if same(&path) != to {
            continue;
        }
        let old = decode(written);
        let Some(new) = renamed
            .get(&old)
            .or_else(|| renamed.get(&old.to_lowercase()))
        else {
            continue;
        };
        let hash = at + file.len() + url[file.len()..].find('#').unwrap_or(0) + 1;
        let start = text[..hash].chars().count();
        edits.push((start..start + written.chars().count(), new.clone()));
    }
    edits.sort_by_key(|(r, _)| r.start);
    edits.dedup_by_key(|(r, _)| r.start);
    edits
}

/// The anchors of the titles of a text that change when it becomes
/// another with its titles on the same lines: old → new.
pub fn renamed_anchors(before: &str, after: &str) -> HashMap<String, String> {
    let after: HashMap<usize, String> = headings(after)
        .into_iter()
        .map(|h| (h.line, h.anchor))
        .collect();
    headings(before)
        .into_iter()
        .filter_map(|h| {
            let new = after.get(&h.line)?;
            (*new != h.anchor).then(|| (h.anchor, new.clone()))
        })
        .collect()
}

/// The anchors of a document: those of its titles as GitHub makes them
/// (`-1`, `-2` after a repeated one), and the `id` and `name` of its HTML.
pub fn anchors(text: &str, blocks: &[Placed]) -> HashSet<String> {
    let mut out: HashSet<String> = titles(blocks).into_iter().map(|(a, _)| a).collect();
    for attr in ["id=\"", "name=\"", "id='", "name='"] {
        let close = &attr[attr.len() - 1..];
        for (i, _) in text.match_indices(attr) {
            let rest = &text[i + attr.len()..];
            if let Some(end) = rest.find(close) {
                out.insert(rest[..end].to_owned());
            }
        }
    }
    out
}

/// The titles of a document in their order, each with its anchor as
/// GitHub makes it (`-1`, `-2` after a repeated one) and its text.
pub fn titles(blocks: &[Placed]) -> Vec<(String, String)> {
    fn walk(blocks: &[Block], seen: &mut HashMap<String, usize>, out: &mut Vec<(String, String)>) {
        for b in blocks {
            match b {
                Block::Heading { text, .. } => {
                    let base = slug(text);
                    let n = seen.entry(base.clone()).or_insert(0);
                    let anchor = if *n == 0 {
                        base.clone()
                    } else {
                        format!("{base}-{n}")
                    };
                    *n += 1;
                    out.push((anchor, crate::markdown::plain(text)));
                }
                Block::Quote { blocks, .. } => walk(blocks, seen, out),
                Block::List { items, .. } => {
                    for item in items {
                        walk(&item.blocks, seen, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut seen = HashMap::new();
    let mut out = Vec::new();
    let top: Vec<Block> = blocks.iter().map(|p| p.block.clone()).collect();
    walk(&top, &mut seen, &mut out);
    out
}

/// The anchor being typed in a Markdown link before the caret, from the
/// text of the line before it: `[x](#pl` gives (``, `pl`),
/// `[x](docs/guide.md#ins` gives (`docs/guide.md`, `ins`).
pub fn typed_anchor(before: &str) -> Option<(&str, &str)> {
    let at = before.rfind("](")? + 2;
    let rest = &before[at..];
    if rest.contains([')', ' ', '\t']) {
        return None;
    }
    let (file, anchor) = rest.split_once('#')?;
    (!anchor.contains('#') && !elsewhere(file)).then_some((file, anchor))
}

/// The titles a link from a document of the folder `base` may lead to:
/// those of `text` itself for `#`, else those of the Markdown file named.
pub fn titles_for(text: &str, base: Option<&Path>, file: &str) -> Option<Vec<(String, String)>> {
    if file.is_empty() {
        return Some(titles(&parse(text)));
    }
    let path = base?.join(decode(file.split('?').next().unwrap_or(file)));
    let markdown = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"));
    let small = std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MAX_READ);
    if !markdown || !small {
        return None;
    }
    let other = std::fs::read_to_string(&path).ok()?;
    Some(titles(&parse(&other)))
}

/// Whether an address leads off the disk: a web page, an e-mail…
fn elsewhere(url: &str) -> bool {
    // A scheme of one letter is a drive of Windows: `C:/notes.md`.
    let scheme = url.split_once(':').is_some_and(|(s, _)| {
        s.len() > 1
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    scheme || url.starts_with("//") || url.starts_with('/')
}

/// Decodes the `%20` and the like of a path.
fn decode(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
            && let Ok(b) = u8::from_str_radix(&path[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| path.to_owned())
}

/// The broken links of a document whose folder is `base`; the titles of
/// the other Markdown files are read from the disk.
pub fn broken_links(text: &str, base: &Path) -> Vec<BrokenLink> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM;
    let mut own: Option<HashSet<String>> = None;
    let mut others: HashMap<PathBuf, Option<HashSet<String>>> = HashMap::new();
    let mut out = Vec::new();
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        let url = match event {
            Event::Start(Tag::Link { dest_url, .. })
            | Event::Start(Tag::Image { dest_url, .. }) => dest_url.into_string(),
            _ => continue,
        };
        let url = url.trim().to_owned();
        if url.is_empty() || elsewhere(&url) {
            continue;
        }
        let (file, anchor) = match url.split_once('#') {
            Some((f, a)) => (f, Some(a)),
            None => (url.as_str(), None),
        };
        let file = file.split('?').next().unwrap_or(file);
        let broken = if file.is_empty() {
            let Some(anchor) = anchor.filter(|a| !a.is_empty()) else {
                continue;
            };
            let own = own.get_or_insert_with(|| anchors(text, &parse(text)));
            let anchor = decode(anchor);
            (!own.contains(&anchor) && !own.contains(&anchor.to_lowercase()))
                .then_some(Broken::NoTitle(anchor))
        } else {
            let name = decode(file);
            let path = base.join(&name);
            if !path.exists() {
                Some(Broken::NoFile(name))
            } else if let Some(anchor) = anchor.filter(|a| !a.is_empty())
                && path.extension().is_some_and(|e| {
                    e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown")
                })
            {
                let titles = others.entry(path.clone()).or_insert_with(|| {
                    let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_READ);
                    let other = small
                        .then(|| std::fs::read_to_string(&path).ok())
                        .flatten()?;
                    Some(anchors(&other, &parse(&other)))
                });
                let anchor = decode(anchor);
                match titles {
                    Some(t) if !t.contains(&anchor) && !t.contains(&anchor.to_lowercase()) => {
                        Some(Broken::NoTitleIn(anchor, name))
                    }
                    _ => None,
                }
            } else {
                None
            }
        };
        let Some(broken) = broken else {
            continue;
        };
        // The address itself, inside `[text](address)`; else the whole link.
        let source = &text[range.clone()];
        let (start, end) = match source.rfind(url.as_str()) {
            Some(i) => (range.start + i, range.start + i + url.len()),
            None => (range.start, range.end),
        };
        out.push(BrokenLink {
            start: text[..start].chars().count(),
            end: text[..end].chars().count(),
            broken,
        });
    }
    out
}

/// How many letters to change to go from one word to the other.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let next = (last + usize::from(ca != cb))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            last = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// The three candidates closest to what was wanted, closest first; those
/// too far are left out.
fn closest<'a>(wanted: &str, candidates: impl Iterator<Item = &'a str>) -> Vec<String> {
    let wanted = wanted.to_lowercase();
    let room = (wanted.chars().count() / 2).max(2);
    let mut scored: Vec<(usize, String)> = candidates
        .filter_map(|c| {
            let lower = c.to_lowercase();
            let d = distance(&wanted, &lower);
            let near = d <= room
                || (!wanted.is_empty() && (lower.contains(&wanted) || wanted.contains(&lower)));
            near.then(|| (d, c.to_owned()))
        })
        .collect();
    scored.sort();
    scored.dedup_by(|a, b| a.1 == b.1);
    scored.into_iter().take(3).map(|(_, c)| c).collect()
}

/// The files under a folder, as paths from it written with `/`; the
/// hidden folders and those of builds are not looked into.
fn files_under(base: &Path) -> Vec<String> {
    const MOST: usize = 4000;
    let mut out = Vec::new();
    let mut stack = vec![(base.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name == "target" || name == "node_modules" {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                if depth < 8 {
                    stack.push((path, depth + 1));
                }
            } else if let Ok(rel) = path.strip_prefix(base) {
                let parts: Vec<String> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                out.push(parts.join("/"));
                if out.len() >= MOST {
                    return out;
                }
            }
        }
    }
    out.sort();
    out
}

/// The fixes of a broken link of a document whose folder is `base`: the
/// closest titles or files, and for a missing page, making it.
pub fn fixes(text: &str, base: &Path, link: &BrokenLink) -> Vec<Fix> {
    let range = link.start..link.end;
    let url: String = text
        .chars()
        .skip(link.start)
        .take(link.end - link.start)
        .collect();
    let titles = |anchors: &HashSet<String>, wanted: &str| -> Vec<String> {
        let mut sorted: Vec<&str> = anchors.iter().map(String::as_str).collect();
        sorted.sort();
        closest(wanted, sorted.into_iter())
    };
    match &link.broken {
        Broken::NoTitle(anchor) => titles(&anchors(text, &parse(text)), anchor)
            .into_iter()
            .map(|a| Fix::Replace(range.clone(), format!("#{a}")))
            .collect(),
        Broken::NoTitleIn(anchor, file) => {
            let Some(other) = std::fs::read_to_string(base.join(file)).ok() else {
                return Vec::new();
            };
            let page = url.split('#').next().unwrap_or_default();
            titles(&anchors(&other, &parse(&other)), anchor)
                .into_iter()
                .map(|a| Fix::Replace(range.clone(), format!("{page}#{a}")))
                .collect()
        }
        Broken::NoFile(file) => {
            let anchor = url
                .find('#')
                .map(|i| url[i..].to_owned())
                .unwrap_or_default();
            let files = files_under(base);
            let name = |p: &str| p.rsplit('/').next().unwrap_or(p).to_owned();
            let wanted = name(file);
            // Close by its name; the whole path breaks ties.
            let mut found = closest(
                &wanted,
                files.iter().map(|f| f.rsplit('/').next().unwrap_or(f)),
            );
            let mut paths: Vec<String> = Vec::new();
            for n in found.drain(..) {
                let mut same: Vec<&String> = files.iter().filter(|f| name(f) == n).collect();
                same.sort_by_key(|f| distance(file, f));
                paths.extend(same.into_iter().take(2).cloned());
            }
            paths.truncate(3);
            let mut out: Vec<Fix> = paths
                .into_iter()
                .map(|p| Fix::Replace(range.clone(), format!("{}{anchor}", p.replace(' ', "%20"))))
                .collect();
            let page = Path::new(file).extension().is_some_and(|e| {
                ["md", "markdown", "txt"]
                    .iter()
                    .any(|x| e.eq_ignore_ascii_case(x))
            });
            if page {
                out.push(Fix::Create(base.join(file)));
            }
            out
        }
    }
}

/// A path made plain, `.` and `..` worked out without the disk.
fn plain_path(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The way from a folder to a path, written with `/`.
fn relative(dir: &Path, to: &Path) -> String {
    let dir: Vec<_> = dir.components().collect();
    let to: Vec<_> = to.components().collect();
    let common = dir.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = vec!["..".to_owned(); dir.len() - common];
    parts.extend(
        to[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    parts.join("/")
}

/// The addresses of a Markdown text that may lead to files, where they are
/// in bytes: those of links and pictures, and of definitions `[name]: …`.
fn addresses(text: &str) -> Vec<(usize, String)> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM;
    let mut out = Vec::new();
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        if let Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) = event {
            let url = dest_url.trim();
            // Written in the link itself, not by a name defined elsewhere.
            if !url.is_empty()
                && let Some(i) = text[range.clone()].rfind(url)
            {
                out.push((range.start + i, url.to_owned()));
            }
        }
    }
    let code = {
        let lines: Vec<&str> = text.split('\n').collect();
        code_lines_of(&lines)
    };
    let mut at = 0;
    for (n, line) in text.split('\n').enumerate() {
        let start = at;
        at += line.len() + 1;
        if code[n] {
            continue;
        }
        let t = line.trim_start();
        let indent = line.len() - t.len();
        if indent > 3 || !t.starts_with('[') || t.starts_with("[^") {
            continue;
        }
        let Some(close) = t.find("]:") else {
            continue;
        };
        let rest = &t[close + 2..];
        let url_at = rest.len() - rest.trim_start().len();
        let url = rest.split_whitespace().next().unwrap_or("");
        let url = url.trim_start_matches('<').trim_end_matches('>');
        if url.is_empty() {
            continue;
        }
        let off = rest.trim_start().find(url).unwrap_or(0);
        out.push((start + indent + close + 2 + url_at + off, url.to_owned()));
    }
    out
}

/// Which lines are inside a fenced block of code.
fn code_lines_of(lines: &[&str]) -> Vec<bool> {
    let mut fence: Option<&str> = None;
    lines
        .iter()
        .map(|line| {
            let t = line.trim_start();
            if let Some(f) = fence {
                if t.starts_with(f) {
                    fence = None;
                }
                return true;
            }
            for f in ["```", "~~~"] {
                if t.starts_with(f) {
                    fence = Some(f);
                    return true;
                }
            }
            false
        })
        .collect()
}

/// The changes to the addresses of a Markdown document once `from` was
/// moved to `to`: the document was in `old_dir`, it is now in `new_dir`
/// (the same, unless it moved too). Ranges in chars.
pub fn follow_move(
    text: &str,
    old_dir: &Path,
    new_dir: &Path,
    from: &Path,
    to: &Path,
) -> Vec<(Span<usize>, String)> {
    let (old_dir, new_dir) = (plain_path(old_dir), plain_path(new_dir));
    let (from, to) = (plain_path(from), plain_path(to));
    let mut edits = Vec::new();
    for (at, url) in addresses(text) {
        if elsewhere(&url) {
            continue;
        }
        let file = url.split(['#', '?']).next().unwrap_or_default();
        if file.is_empty() {
            continue;
        }
        let target = plain_path(&old_dir.join(decode(file)));
        let moved = vyron_filesystem::ops::moved(&target, &from, &to);
        if moved.is_none() && old_dir == new_dir {
            continue;
        }
        let target = moved.unwrap_or(target);
        let mut new = relative(&new_dir, &target);
        let angle = text[..at].ends_with('<');
        if !angle && (file.contains("%20") || new.contains(' ')) {
            new = new.replace(' ', "%20");
        }
        if file.starts_with("./") && !new.starts_with("..") {
            new = format!("./{new}");
        }
        if new == file {
            continue;
        }
        let start = text[..at].chars().count();
        edits.push((start..start + file.chars().count(), new));
    }
    edits.sort_by_key(|(r, _)| r.start);
    edits.dedup_by_key(|(r, _)| r.start);
    edits
}

/// The Markdown files under a folder; the hidden folders and those of
/// builds are not looked into.
fn markdown_files(base: &Path) -> Vec<PathBuf> {
    files_under(base)
        .into_iter()
        .filter(|f| {
            let f = f.to_lowercase();
            f.ends_with(".md") || f.ends_with(".markdown")
        })
        .map(|f| base.join(f))
        .collect()
}

/// What is wrong, for people.
pub(crate) fn message(t: &Strings, broken: &Broken) -> String {
    match broken {
        Broken::NoFile(file) => fill(t.md_link_no_file, &[file]),
        Broken::NoTitle(anchor) => fill(t.md_link_no_title, &[anchor]),
        Broken::NoTitleIn(anchor, file) => fill(t.md_link_no_title_in, &[anchor, file]),
    }
}

/// A broken link as the editor shows the problems of the servers.
fn diagnostic(doc: &Document, t: &Strings, link: &BrokenLink) -> Diagnostic {
    let enc = Encoding::default();
    let len = doc.buffer.rope().len_chars();
    let end = link.end.max(link.start + 1).min(len);
    Diagnostic {
        range: Range {
            start: crate::lsp::to_lsp(doc, link.start.min(len), enc),
            end: crate::lsp::to_lsp(doc, end, enc),
        },
        severity: Severity::Warning,
        message: message(t, &link.broken),
        source: Some("Markdown".to_owned()),
        code: None,
        raw: Value::Null,
    }
}

impl Workbench {
    /// The text of the Markdown title on the line of the caret, when no
    /// server serves the document: what F2 renames.
    pub(crate) fn markdown_title_at_caret(&self) -> Option<String> {
        let doc = &self.docs[self.active?];
        if doc.language != Language::Markdown
            || doc.path.as_ref().is_some_and(|p| self.lsp.serves(p, false))
        {
            return None;
        }
        let rope = doc.buffer.rope();
        let line = rope.char_to_line(doc.buffer.selection().head);
        headings(&doc.buffer.text())
            .iter()
            .find(|h| h.line == line)?;
        let text = rope.line(line).to_string();
        let span = title_span(&text)?;
        Some(text.chars().skip(span.start).take(span.len()).collect())
    }

    /// Renames the Markdown title on the line of a character, and writes
    /// again the links of the project that lead to the titles whose anchors
    /// change; false when there is no such title there.
    pub(crate) fn markdown_rename_title(&mut self, name: &str, doc_id: u64, at: usize) -> bool {
        let Some(index) = self.docs.iter().position(|d| d.id == doc_id) else {
            return false;
        };
        let doc = &self.docs[index];
        if doc.language != Language::Markdown
            || doc.path.as_ref().is_some_and(|p| self.lsp.serves(p, false))
        {
            return false;
        }
        let rope = doc.buffer.rope();
        let line = rope.char_to_line(at.min(rope.len_chars()));
        let before = doc.buffer.text();
        if !headings(&before).iter().any(|h| h.line == line) {
            return false;
        }
        let name = name.trim();
        let line_text = rope.line(line).to_string();
        let Some(span) = title_span(&line_text) else {
            return false;
        };
        if name.is_empty() {
            return true;
        }
        let start = rope.line_to_char(line);
        let title = start + span.start..start + span.end;
        self.docs[index]
            .buffer
            .apply_edits(&[(title, name.to_owned())]);
        let after = self.docs[index].buffer.text();
        let renamed = renamed_anchors(&before, &after);
        let this = self.docs[index]
            .path
            .clone()
            .unwrap_or_else(|| PathBuf::from("untitled.md"));
        let mut files = vec![this.clone()];
        if self.docs[index].path.is_some()
            && let Some(scope) = self.root().or_else(|| this.parent().map(Path::to_path_buf))
        {
            files.extend(markdown_files(&scope).into_iter().filter(|f| *f != this));
            for d in &self.docs {
                if let Some(p) = &d.path
                    && d.language == Language::Markdown
                    && !files.contains(p)
                {
                    files.push(p.clone());
                }
            }
        }
        let mut changes = 0;
        let mut changed = 0;
        for file in files {
            if renamed.is_empty() {
                break;
            }
            let open = if file == this {
                Some(index)
            } else {
                self.docs.iter().position(|d| d.is_file(&file))
            };
            let text = match open {
                Some(i) => self.docs[i].buffer.text(),
                None => {
                    let small = std::fs::metadata(&file).is_ok_and(|m| m.len() <= MAX_READ);
                    match small.then(|| std::fs::read_to_string(&file).ok()).flatten() {
                        Some(text) => text,
                        None => continue,
                    }
                }
            };
            let edits = rename_anchors(&text, &file, &this, &renamed);
            if edits.is_empty() {
                continue;
            }
            changes += edits.len();
            changed += 1;
            match open {
                Some(i) => self.docs[i].buffer.apply_edits(&edits),
                None => {
                    let mut chars: Vec<char> = text.chars().collect();
                    for (range, new) in edits.iter().rev() {
                        chars.splice(range.clone(), new.chars());
                    }
                    let new: String = chars.into_iter().collect();
                    if let Err(e) = std::fs::write(&file, new) {
                        self.say(Level::Error, format!("{}: {e}", file.display()));
                    }
                }
            }
        }
        self.md_links.checked.clear();
        let t = self.strings();
        self.say(Level::Info, fill(t.md_title_renamed, &[&changes, &changed]));
        true
    }

    /// Lists the links of the project's Markdown files that lead to the
    /// title on the line of the caret, or else to the document itself;
    /// false when a server serves it (its own answer, then).
    pub(crate) fn markdown_references(&mut self) -> bool {
        let Some(index) = self.active else {
            return false;
        };
        let doc = &self.docs[index];
        let Some(path) = doc.path.clone() else {
            return false;
        };
        if doc.language != Language::Markdown || self.lsp.serves(&path, false) {
            return false;
        }
        let rope = doc.buffer.rope();
        let line = rope.char_to_line(doc.buffer.selection().head);
        let text = doc.buffer.text();
        let heading = headings(&text).into_iter().find(|h| h.line == line);
        let name = match &heading {
            Some(_) => rope
                .line(line)
                .trim()
                .trim_start_matches('#')
                .trim()
                .to_owned(),
            None => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        };
        let anchor = heading.map(|h| h.anchor);
        let base = match &self.tree {
            Some(tree) if path.starts_with(tree.root()) => tree.root().to_path_buf(),
            _ => path.parent().map(Path::to_path_buf).unwrap_or_default(),
        };
        let mut files = markdown_files(&base);
        if !files.iter().any(|f| f == &path) {
            files.push(path.clone());
        }
        let mut found = Vec::new();
        for file in files {
            let text = match self.docs.iter().find(|d| d.is_file(&file)) {
                Some(d) => d.buffer.text(),
                None => {
                    let small = std::fs::metadata(&file).is_ok_and(|m| m.len() <= MAX_READ);
                    match small.then(|| std::fs::read_to_string(&file).ok()).flatten() {
                        Some(text) => text,
                        None => continue,
                    }
                }
            };
            for (line, character) in links_to(&text, &file, &path, anchor.as_deref()) {
                let at = Position { line, character };
                found.push(Location {
                    path: file.clone(),
                    range: Range { start: at, end: at },
                });
            }
        }
        let t = self.strings();
        if found.is_empty() {
            self.say(Level::Info, t.lsp_no_references.to_owned());
        } else {
            let title = fill(t.lsp_references_of, &[&name, &found.len()]);
            self.lsp_show_places(title, &found, Encoding::Utf32);
        }
        true
    }

    /// Where the Markdown link at a character of a document leads, and
    /// the characters it covers; none outside Markdown.
    pub(crate) fn markdown_follow(
        &self,
        index: usize,
        at: usize,
    ) -> Option<(Span<usize>, Followed)> {
        let doc = self.docs.get(index)?;
        if doc.language != Language::Markdown {
            return None;
        }
        let rope = doc.buffer.rope();
        if rope.len_bytes() > MAX_CHECKED {
            return None;
        }
        let text = rope.to_string();
        let at = text.char_indices().nth(at).map_or(text.len(), |(b, _)| b);
        let base = doc.path.as_ref().and_then(|p| p.parent());
        let (range, followed) = follow_at(&text, at, base)?;
        let start = text[..range.start].chars().count();
        let chars = start..start + text[range].chars().count();
        Some((chars, followed))
    }

    /// Checks the links of the Markdown documents that changed, or not
    /// checked for a while, and puts their problems; takes back those of
    /// the files closed, or that a server took. At each frame.
    pub(crate) fn markdown_links_poll(&mut self) {
        self.markdown_links_followed();
        let t = self.strings();
        let now = Instant::now();
        let mut open: HashSet<PathBuf> = HashSet::new();
        for doc in &self.docs {
            let Some(path) = doc.path.clone() else {
                continue;
            };
            if doc.language != Language::Markdown || self.lsp.serves(&path, false) {
                continue;
            }
            open.insert(path.clone());
            let (id, version) = (doc.id, doc.buffer.version());
            if let Some(&(v, when)) = self.md_links.checked.get(&id)
                && v == version
                && now.duration_since(when) < AGAIN
            {
                continue;
            }
            self.md_links.checked.insert(id, (version, now));
            let list: Vec<Diagnostic> = match path.parent() {
                Some(base) if doc.buffer.rope().len_chars() <= MAX_CHECKED => {
                    let text = doc.buffer.rope().to_string();
                    broken_links(&text, base)
                        .iter()
                        .take(200)
                        .map(|l| diagnostic(doc, t, l))
                        .collect()
                }
                _ => Vec::new(),
            };
            let had = self.md_links.owned.contains(&path);
            if list.is_empty() && !had {
                continue;
            }
            let same = had && self.lsp.diagnostics.get(&path) == Some(&list);
            if list.is_empty() {
                self.md_links.owned.remove(&path);
            } else {
                self.md_links.owned.insert(path.clone());
            }
            if !same {
                self.lsp.set_diagnostics(path, list);
            }
        }
        let gone: Vec<PathBuf> = self.md_links.owned.difference(&open).cloned().collect();
        for path in gone {
            self.md_links.owned.remove(&path);
            self.lsp.set_diagnostics(path, Vec::new());
        }
        let ids: HashSet<u64> = self.docs.iter().map(|d| d.id).collect();
        self.md_links.checked.retain(|id, _| ids.contains(id));
    }

    /// `from` was renamed or moved to `to`: the links of the Markdown files
    /// of the project that led to it lead there again, and those of a
    /// Markdown file that moved still lead where they did. The open
    /// documents at once; the files on the disk on a thread of their own,
    /// the whole project being looked at.
    pub(crate) fn markdown_links_follow(&mut self, from: &Path, to: &Path) {
        let Some(scope) = self.root().or_else(|| to.parent().map(Path::to_path_buf)) else {
            return;
        };
        let mut open = HashSet::new();
        let (mut links, mut files) = (0, 0);
        for doc in &mut self.docs {
            let Some(file) = doc.path.clone() else {
                continue;
            };
            if doc.language != Language::Markdown {
                continue;
            }
            open.insert(file.clone());
            let before = vyron_filesystem::ops::moved(&file, to, from).unwrap_or(file.clone());
            let (Some(old_dir), Some(new_dir)) = (before.parent(), file.parent()) else {
                continue;
            };
            let edits = follow_move(&doc.buffer.text(), old_dir, new_dir, from, to);
            if edits.is_empty() {
                continue;
            }
            links += edits.len();
            files += 1;
            doc.buffer.apply_edits(&edits);
        }
        let looked = Arc::new(AtomicUsize::new(0));
        let count = looked.clone();
        let (from, to) = (from.to_path_buf(), to.to_path_buf());
        let job = Job::start(
            move |cancel| follow_on_disk(&scope, &open, (&from, &to), &count, cancel),
            self.waker(),
        );
        self.md_links.following.push(Following {
            job,
            looked,
            open: (links, files),
        });
    }

    /// Says what the updates of the links that are over changed.
    pub(crate) fn markdown_links_followed(&mut self) {
        let mut i = 0;
        while i < self.md_links.following.len() {
            let Some(done) = self.md_links.following[i].job.answer() else {
                i += 1;
                continue;
            };
            let f = self.md_links.following.remove(i);
            let (links, files) = (f.open.0 + done.links, f.open.1 + done.files);
            for e in done.failed {
                self.say(Level::Error, e);
            }
            if links > 0 {
                self.md_links.checked.clear();
                let t = self.strings();
                self.say(Level::Info, fill(t.md_links_moved, &[&links, &files]));
            }
        }
    }

    /// Lists in the palette the fixes of the broken link at the caret, or
    /// on its line; false if there is none there, or a server serves the
    /// file (its own fixes, then).
    pub(crate) fn markdown_link_actions(&mut self) -> bool {
        let Some(index) = self.active else {
            return false;
        };
        let doc = &self.docs[index];
        let Some(path) = doc.path.clone() else {
            return false;
        };
        if doc.language != Language::Markdown || self.lsp.serves(&path, false) {
            return false;
        }
        let Some(base) = path.parent() else {
            return false;
        };
        let text = doc.buffer.text();
        let caret = doc.buffer.selection().head;
        let (line, _) = doc.buffer.caret_position();
        let links = broken_links(&text, base);
        let line_of = |at: usize| text.chars().take(at).filter(|&c| c == '\n').count();
        let Some(link) = links
            .iter()
            .find(|l| l.start <= caret && caret <= l.end)
            .or_else(|| links.iter().find(|l| line_of(l.start) == line))
        else {
            return false;
        };
        let fixes = fixes(&text, base, link);
        let t = self.strings();
        let list = fixes
            .iter()
            .enumerate()
            .map(|(i, f)| vyron_lsp::proto::CodeAction {
                title: match f {
                    Fix::Replace(_, url) => fill(t.md_link_fix_use, &[url]),
                    Fix::Create(file) => {
                        let shown = file.strip_prefix(base).unwrap_or(file);
                        fill(t.md_link_fix_create, &[&shown.display().to_string()])
                    }
                },
                kind: "quickfix".to_owned(),
                preferred: i == 0,
                edit: None,
                command: None,
                raw: Value::Null,
            })
            .collect();
        self.md_links.fixes = fixes;
        self.lsp.actions = Some(crate::lsp::Actions {
            doc: doc.id,
            server: LOCAL,
            list: Some(list),
        });
        self.open_palette(crate::palette::Mode::Actions);
        true
    }

    /// Does a fix of the palette: the address changed in the text, or the
    /// file made.
    pub(crate) fn markdown_link_fix(&mut self, i: usize) {
        let Some(fix) = self.md_links.fixes.get(i).cloned() else {
            return;
        };
        let t = self.strings();
        match fix {
            Fix::Replace(range, url) => {
                let Some(d) = self.active_document_mut() else {
                    return;
                };
                d.buffer.apply_edits(&[(range, url.clone())]);
                self.say(
                    Level::Info,
                    fill(t.action_done, &[&fill(t.md_link_fix_use, &[&url])]),
                );
            }
            Fix::Create(file) => {
                let made = file
                    .parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| {
                        if file.exists() {
                            return Ok(());
                        }
                        let stem = file
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let markdown = !file
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("txt"));
                        let first = if markdown {
                            format!("# {stem}\n")
                        } else {
                            String::new()
                        };
                        std::fs::write(&file, first)
                    });
                match made {
                    Ok(()) => {
                        // Checked again at once: the link is good now.
                        self.md_links.checked.clear();
                        self.say(
                            Level::Info,
                            fill(t.md_link_created, &[&file.display().to_string()]),
                        );
                    }
                    Err(e) => self.say(Level::Error, format!("{}: {e}", file.display())),
                }
            }
        }
        self.focus_editor = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_links_are_found() {
        let dir = std::env::temp_dir().join(format!("vyron-md-links-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::write(dir.join("docs/guide.md"), "# Guide\n\n## Bien démarrer\n").unwrap();
        std::fs::write(dir.join("photo de Nora.png"), b"").unwrap();
        let text = "# Notes de Nora Petit\n\n## Plan\n\n## Plan\n\n\
            [haut](#notes-de-nora-petit) [plan bis](#plan-1) [ancre html](#ici) <a id=\"ici\"></a>\n\
            [guide](docs/guide.md#bien-démarrer) [image](photo%20de%20Nora.png)\n\
            [web](https://example.com) [mail](mailto:nora@example.com) [racine](/abs.md)\n\
            [perdu](#nulle-part) [absent](docs/absent.md) [titre absent](docs/guide.md#fin)\n\
            ![schéma](img/schema.png)\n\n```\n[dans le code](rien.md)\n```\n";
        let found = broken_links(text, &dir);
        let what: Vec<(String, Broken)> = found
            .iter()
            .map(|l| {
                let s: String = text.chars().skip(l.start).take(l.end - l.start).collect();
                (s, l.broken.clone())
            })
            .collect();
        assert_eq!(
            what,
            [
                ("#nulle-part".into(), Broken::NoTitle("nulle-part".into())),
                (
                    "docs/absent.md".into(),
                    Broken::NoFile("docs/absent.md".into())
                ),
                (
                    "docs/guide.md#fin".into(),
                    Broken::NoTitleIn("fin".into(), "docs/guide.md".into())
                ),
                (
                    "img/schema.png".into(),
                    Broken::NoFile("img/schema.png".into())
                ),
            ]
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn broken_links_get_the_closest_fixes() {
        let dir = std::env::temp_dir().join(format!("vyron-md-fixes-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::create_dir_all(dir.join("img")).unwrap();
        std::fs::write(dir.join("docs/guide.md"), "# Guide\n\n## Installer\n").unwrap();
        std::fs::write(dir.join("docs/notes-nora.md"), "# Notes\n").unwrap();
        std::fs::write(dir.join("img/schema.png"), b"").unwrap();
        let text = "# Projet\n\n## Plan\n\n[a](#pln) [b](docs/guide.md#instaler) [c](docs/note-nora.md#haut) [d](img/shema.png) [e](loin/rien.md)\n";
        let found = broken_links(text, &dir);
        assert_eq!(found.len(), 5);
        let all: Vec<Vec<Fix>> = found.iter().map(|l| fixes(text, &dir, l)).collect();
        let at = |l: &BrokenLink| l.start..l.end;
        assert_eq!(all[0], [Fix::Replace(at(&found[0]), "#plan".into())]);
        assert_eq!(
            all[1],
            [Fix::Replace(
                at(&found[1]),
                "docs/guide.md#installer".into()
            )]
        );
        assert_eq!(
            all[2],
            [
                Fix::Replace(at(&found[2]), "docs/notes-nora.md#haut".into()),
                Fix::Create(dir.join("docs/note-nora.md")),
            ]
        );
        assert_eq!(
            all[3],
            [Fix::Replace(at(&found[3]), "img/schema.png".into())]
        );
        // Nothing close: only making the page.
        assert_eq!(all[4], [Fix::Create(dir.join("loin/rien.md"))]);
        assert_eq!(distance("plan", "pln"), 1);
        assert_eq!(distance("écrire", "ecrire"), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn every_markdown_file_of_a_large_project_follows_a_rename() {
        let dir = std::env::temp_dir().join(format!("vyron-md-all-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::write(dir.join("docs/guide.md"), "# Guide\n").unwrap();
        // Many files besides: before, only the first 4 000 were looked at.
        for d in 0..20 {
            let sub = dir.join(format!("src/m{d:02}"));
            std::fs::create_dir_all(&sub).unwrap();
            for f in 0..300 {
                std::fs::write(sub.join(format!("f{f}.rs")), "").unwrap();
            }
            std::fs::write(sub.join("lien.md"), "[guide](../../docs/guide.md)\n").unwrap();
        }
        // Left out: hidden, built, ignored by Git, and open in the editor.
        for skipped in [".cache", "target", "out"] {
            std::fs::create_dir_all(dir.join(skipped)).unwrap();
            std::fs::write(dir.join(skipped).join("x.md"), "[g](../docs/guide.md)\n").unwrap();
        }
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .current_dir(&dir)
                .args(args)
                .output()
                .unwrap()
        };
        git(&["init", "-q"]);
        std::fs::write(dir.join(".gitignore"), "out/\n").unwrap();
        std::fs::write(dir.join("ouvert.md"), "[g](docs/guide.md)\n").unwrap();
        let open = HashSet::from([dir.join("ouvert.md")]);

        let from = dir.join("docs/guide.md");
        let to = dir.join("docs/manuel.md");
        std::fs::rename(&from, &to).unwrap();
        let looked = AtomicUsize::new(0);
        let done = follow_on_disk(&dir, &open, (&from, &to), &looked, &AtomicBool::new(false));
        assert_eq!((done.links, done.files), (20, 20));
        assert!(done.failed.is_empty());
        assert!(looked.load(Ordering::Relaxed) > 6_000);
        for d in 0..20 {
            let text = std::fs::read_to_string(dir.join(format!("src/m{d:02}/lien.md"))).unwrap();
            assert_eq!(text, "[guide](../../docs/manuel.md)\n");
        }
        for skipped in [".cache", "target", "out"] {
            let text = std::fs::read_to_string(dir.join(skipped).join("x.md")).unwrap();
            assert_eq!(text, "[g](../docs/guide.md)\n", "{skipped} is left out");
        }
        let text = std::fs::read_to_string(dir.join("ouvert.md")).unwrap();
        assert_eq!(
            text, "[g](docs/guide.md)\n",
            "its document is changed instead"
        );

        // Stopped: nothing more is looked at.
        let looked = AtomicUsize::new(0);
        let none = all_markdown_files(&dir, &[], &looked, &AtomicBool::new(true));
        assert!(none.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn links_follow_a_file_that_moved() {
        let apply = |text: &str, edits: &[(Span<usize>, String)]| {
            let mut chars: Vec<char> = text.chars().collect();
            for (r, new) in edits.iter().rev() {
                chars.splice(r.clone(), new.chars());
            }
            chars.into_iter().collect::<String>()
        };
        let root = Path::new("/projet");
        let text = "Voir le [guide](docs/guide.md#installer), ![logo](docs/logo.png), \
            [lui](./docs/guide.md), [autre](docs/autre.md), [web](https://example.com/docs/guide.md).\n\n\
            [ref]: docs/guide.md \"Le guide\"\n\n```\n[code](docs/guide.md)\n```\n";
        // Renamed in its folder.
        let edits = follow_move(
            text,
            root,
            root,
            &root.join("docs/guide.md"),
            &root.join("docs/mode d'emploi.md"),
        );
        assert_eq!(
            apply(text, &edits),
            text.replace("docs/guide.md#", "docs/mode%20d'emploi.md#")
                .replace("./docs/guide.md)", "./docs/mode%20d'emploi.md)")
                .replace("[ref]: docs/guide.md", "[ref]: docs/mode%20d'emploi.md")
        );
        // A folder moved: what is inside follows.
        let edits = follow_move(
            text,
            root,
            root,
            &root.join("docs"),
            &root.join("aide/docs"),
        );
        let out = apply(text, &edits);
        assert!(
            out.contains("[guide](aide/docs/guide.md#installer)"),
            "{out}"
        );
        assert!(out.contains("![logo](aide/docs/logo.png)"), "{out}");
        assert!(
            out.contains("[web](https://example.com/docs/guide.md)"),
            "{out}"
        );
        assert!(out.contains("[code](docs/guide.md)"), "{out}");
        // The document itself moved down: its links still lead to the same files.
        let text = "[guide](docs/guide.md) [haut](#haut) [lettre](lettre.md)";
        let edits = follow_move(
            text,
            root,
            &root.join("notes"),
            &root.join("README.md"),
            &root.join("notes/README.md"),
        );
        assert_eq!(
            apply(text, &edits),
            "[guide](../docs/guide.md) [haut](#haut) [lettre](../lettre.md)"
        );
        assert_eq!(
            relative(Path::new("/a/b"), Path::new("/a/c/d.md")),
            "../c/d.md"
        );
    }

    #[test]
    fn the_anchor_being_typed_is_found() {
        assert_eq!(typed_anchor("Voir le [plan](#pl"), Some(("", "pl")));
        assert_eq!(
            typed_anchor("[x](docs/guide.md#"),
            Some(("docs/guide.md", ""))
        );
        assert_eq!(typed_anchor("[x](https://example.com/#top"), None);
        assert_eq!(typed_anchor("[x](#plan) puis #"), None);
        assert_eq!(typed_anchor("[x](docs/guide.md"), None);
        assert_eq!(typed_anchor("# Titre"), None);
        let blocks = parse("# Nora Petit\n\n## Plan\n\n> ## Plan\n");
        assert_eq!(
            titles(&blocks),
            [
                ("nora-petit".to_owned(), "Nora Petit".to_owned()),
                ("plan".to_owned(), "Plan".to_owned()),
                ("plan-1".to_owned(), "Plan".to_owned()),
            ]
        );
    }

    #[test]
    fn a_link_is_followed_to_its_title() {
        let dir = std::env::temp_dir().join(format!("vyron-md-follow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("guide.md"),
            "# Guide\n\n## Installer\n\nPas à pas.\n\n### Linux\n\n## Configurer\n",
        )
        .unwrap();
        let text = "# Nora Petit\n\nVoir [ici](#nora-petit), [là](guide.md#installer), [rien](#perdu), [web](https://example.com) et [ailleurs][g].\n\n[g]: guide.md\n";
        let at = |what: &str| text.find(what).unwrap() + 1;
        let (_, here) = follow_at(text, at("[ici]"), Some(&dir)).unwrap();
        assert_eq!((here.path, here.line), (None, 0));
        let (span, there) = follow_at(text, at("[là]"), Some(&dir)).unwrap();
        assert_eq!(&text[span], "[là](guide.md#installer)");
        assert_eq!(there.path, Some(dir.join("guide.md")));
        assert_eq!(there.line, 2);
        assert_eq!(
            there.section.as_deref(),
            Some("## Installer\n\nPas à pas.\n\n### Linux")
        );
        assert_eq!(follow_at(text, at("[rien]"), Some(&dir)), None);
        assert_eq!(follow_at(text, at("[web]"), Some(&dir)), None);
        let (_, defined) = follow_at(text, at("[ailleurs]"), Some(&dir)).unwrap();
        assert_eq!(defined.path, Some(dir.join("guide.md")));
        assert_eq!(github_line("L12-L20"), Some(11));
        assert_eq!(github_line("installer"), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_links_to_a_file_and_a_title_are_found() {
        let dir = std::env::temp_dir().join(format!("vyron-md-uses-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        let guide = dir.join("guide.md");
        std::fs::write(&guide, "# Guide\n\n## Installer\n").unwrap();
        let notes = dir.join("docs/notes.md");
        let text = "Voir [ça](../guide.md#installer),\n[le guide](../guide.md) et\n[n][g].\n\n[g]: ../guide.md#Installer\n";
        assert_eq!(
            links_to(text, &notes, &guide, Some("installer")),
            [(0, 10), (4, 5)]
        );
        assert_eq!(links_to(text, &notes, &guide, None).len(), 3);
        // Its own anchors are not uses of the file itself.
        let own = "## Installer\n\n[haut](#installer)\n";
        assert_eq!(links_to(own, &guide, &guide, None), []);
        assert_eq!(links_to(own, &guide, &guide, Some("installer")), [(2, 7)]);
        let followed = resolve("", "guide.md#installer", Some(&dir)).unwrap();
        assert_eq!(followed.line, 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_text_of_a_title_and_its_anchors_are_renamed() {
        assert_eq!(title_span("## Plan\n"), Some(3..7));
        assert_eq!(title_span("  ### Plan ###  "), Some(6..10));
        assert_eq!(title_span("# C#"), Some(2..4));
        assert_eq!(title_span("Titre souligné"), Some(0..14));
        let renamed = renamed_anchors("## Plan\n\n## Plan\n", "## Intro\n\n## Plan\n");
        assert_eq!(renamed.get("plan").map(String::as_str), Some("intro"));
        assert_eq!(renamed.get("plan-1").map(String::as_str), Some("plan"));
        let from = Path::new("/tmp/vyron-nowhere/docs/notes.md");
        let to = Path::new("/tmp/vyron-nowhere/guide.md");
        let text = "[a](../guide.md#Plan) [b](guide.md#plan) [c](../guide.md?x=1#plan-1)\n";
        let edits = rename_anchors(text, from, to, &renamed);
        assert_eq!(
            edits,
            [(16..20, "intro".to_owned()), (61..67, "plan".to_owned())]
        );
    }
}
