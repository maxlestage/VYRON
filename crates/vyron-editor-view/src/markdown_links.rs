//! The links of Markdown checked as you write, without a language server:
//! a file that is not there, a title the document does not have. They are
//! put with the problems, underlined in the text.

use crate::document::Document;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range as Span;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_editor::TextVersion;
use vyron_filesystem::io::read_as_is;
use vyron_filesystem::{Changes, DocumentAt, DocumentId, Door, LineEnding};
use vyron_lsp::Value;
use vyron_lsp::proto::{Diagnostic, Encoding, Range, Severity};
use vyron_markdown::{Block, Placed, parse, slug};
use vyron_panel::task::Task;

/// Past this, a file is not checked.
pub const MAX_CHECKED: usize = 2_000_000;

/// Past this, another Markdown file is not read to find its titles.
pub const MAX_READ: u64 = 4_000_000;

/// The files on the disk change too: everything is checked again after this.
pub const AGAIN: Duration = Duration::from_secs(4);

/// What the links of the open documents were last seen as.
#[derive(Default)]
pub struct LinkCheck {
    /// The version of each document checked last, and when.
    pub checked: HashMap<DocumentId, (TextVersion, Instant)>,
    /// The files whose problems were found here, not by a server.
    pub owned: HashSet<PathBuf>,
    /// The fixes offered for the link at the caret, in the palette, and the
    /// text they are for.
    pub fixes: Option<(DocumentAt, Vec<Fix>)>,
    /// The Markdown files of the project being brought up to date after
    /// a rename, on threads of their own: each waits for the one before,
    /// which can be about the same files.
    pub following: VecDeque<Following>,
    /// Hears that the last of them is over.
    pub last: Option<Receiver<()>>,
}

/// What the links follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follows {
    /// A file renamed or moved.
    File,
    /// The titles of a file, whose anchors changed.
    Titles,
}

/// The links of the files on the disk following a file, or titles.
pub struct Following {
    /// What they follow.
    pub what: Follows,
    /// The work going on.
    pub job: Task<(OnDisk, Changes)>,
    /// The files looked at so far.
    pub looked: Arc<AtomicUsize>,
    /// What the open documents had changed already: links, documents.
    pub open: (usize, usize),
    /// The open documents left as they were, and why.
    pub left: Vec<String>,
    /// The folder looked in.
    pub scope: PathBuf,
    /// The project it is for: it may be left meanwhile.
    pub project: Option<PathBuf>,
}

/// What the files on the disk changed.
#[derive(Default)]
pub struct OnDisk {
    /// The links changed.
    pub links: usize,
    /// The files written.
    pub files: usize,
    /// The files that could not be written, and why.
    pub failed: Vec<(PathBuf, String)>,
}

/// Past this, the project is not looked at further for Markdown files.
pub const MOST_LOOKED: usize = 500_000;

impl LinkCheck {
    /// Whether the links of files on the disk are being brought up to date.
    pub fn following(&self) -> bool {
        !self.following.is_empty()
    }

    /// The files looked at so far by the updates running.
    pub fn looked(&self) -> usize {
        self.following
            .iter()
            .map(|f| f.looked.load(Ordering::Relaxed))
            .sum()
    }
}

/// Every Markdown file of `base`, but in the folders of `skip` and those
/// hidden, of builds or of packages; counted in `looked`, stopped by
/// `cancel`.
pub fn all_markdown_files(
    base: &Path,
    skip: &[PathBuf],
    looked: &AtomicUsize,
    cancel: &AtomicBool,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut queue = VecDeque::from([base.to_path_buf()]);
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
/// are, in the editor). They are written through `door`, that says which.
pub fn follow_on_disk(
    door: &mut Door,
    scope: &Path,
    open: &HashSet<PathBuf>,
    (from, to): (&Path, &Path),
    looked: &AtomicUsize,
    cancel: &AtomicBool,
) -> OnDisk {
    const MOST: u64 = 2_000_000;
    // The folders Git leaves out whole: built, downloaded, not written.
    let skip = vyron_git::ignored_folders(scope);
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
        let Ok(read) = read_as_is(&file, MOST) else {
            continue;
        };
        let edits = follow_move(&read.text, old_dir, new_dir, from, to);
        if edits.is_empty() {
            continue;
        }
        let new = edited(&read.text, &edits);
        match door.save(&file, &new, read.encoding, LineEnding::Lf) {
            Ok(()) => {
                done.links += edits.len();
                done.files += 1;
            }
            Err(e) => done.failed.push((file, e.to_string())),
        }
    }
    done
}

/// Brings the links of `files` on the disk up to date after the anchors of
/// `target` changed, from the first of each pair to the second. They are
/// written through `door`, that says which.
pub fn rename_on_disk(
    door: &mut Door,
    files: &[PathBuf],
    target: &Path,
    renamed: &HashMap<String, String>,
    looked: &AtomicUsize,
) -> OnDisk {
    let mut done = OnDisk::default();
    for file in files {
        looked.fetch_add(1, Ordering::Relaxed);
        let Ok(read) = read_as_is(file, MAX_READ) else {
            continue;
        };
        let edits = rename_anchors(&read.text, file, target, renamed);
        if edits.is_empty() {
            continue;
        }
        let new = edited(&read.text, &edits);
        match door.save(file, &new, read.encoding, LineEnding::Lf) {
            Ok(()) => {
                done.links += edits.len();
                done.files += 1;
            }
            Err(e) => done.failed.push((file.clone(), e.to_string())),
        }
    }
    done
}

/// A text with its edits, in the order of their places, in characters.
pub fn edited(text: &str, edits: &[(Span<usize>, String)]) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    for (range, new) in edits.iter().rev() {
        chars.splice(range.clone(), new.chars());
    }
    chars.into_iter().collect()
}

/// The actions of the palette are those of this, not of a server.
pub const LOCAL: usize = usize::MAX;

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
pub const SECTION: usize = 14;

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
pub fn github_line(anchor: &str) -> Option<usize> {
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
pub fn follow_at(
    text: &str,
    at: usize,
    base: Option<&Path>,
    online: &dyn Fn(&Path) -> bool,
) -> Option<(Span<usize>, Followed)> {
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
    Some((range, resolve(text, &url, base, online)?))
}

/// Where an address written in a Markdown text leads, from the folder of
/// that text: none for a web address, a file that is not there, a title
/// the text does not have. `online` says of a file that is not there that it
/// is in the project all the same, and only online.
pub fn resolve(
    text: &str,
    url: &str,
    base: Option<&Path>,
    online: &dyn Fn(&Path) -> bool,
) -> Option<Followed> {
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
        if !path.is_file() && !online(&path) {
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
                    out.push((anchor, vyron_markdown::plain(text)));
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

/// Whether an address leads off the disk: a web page, an e-mail, another
/// computer of the network…
pub fn elsewhere(url: &str) -> bool {
    // A scheme of one letter is a drive of Windows: `C:/notes.md`.
    let scheme = url.split_once(':').is_some_and(|(s, _)| {
        s.len() > 1
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    // The links are looked at as soon as the document is open: Windows would
    // say to that computer who is reading, `%5C%5Cserver` or not.
    scheme || url.starts_with('/') || vyron_core::paths::on_network(&decode(url))
}

/// Decodes the `%20` and the like of a path.
pub fn decode(path: &str) -> String {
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
/// the other Markdown files are read from the disk. `online` says of what is
/// not on the disk that it is in the project all the same: its link is good.
pub fn broken_links(text: &str, base: &Path, online: &dyn Fn(&Path) -> bool) -> Vec<BrokenLink> {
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
                (!online(&plain_path(&path))).then_some(Broken::NoFile(name))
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
pub fn distance(a: &str, b: &str) -> usize {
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
pub fn closest<'a>(wanted: &str, candidates: impl Iterator<Item = &'a str>) -> Vec<String> {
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
pub fn files_under(base: &Path) -> Vec<String> {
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
pub fn plain_path(path: &Path) -> PathBuf {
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

/// The way from a folder to a path, written with `/`. A path on another drive
/// of Windows stays whole: no way leads there.
pub fn relative(dir: &Path, to: &Path) -> String {
    vyron_core::paths::relative(dir, to)
}

/// The addresses of a Markdown text that may lead to files, where they are
/// in bytes: those of links and pictures, and of definitions `[name]: …`.
pub fn addresses(text: &str) -> Vec<(usize, String)> {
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
pub fn code_lines_of(lines: &[&str]) -> Vec<bool> {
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
        if file.starts_with("./") && !new.starts_with("..") && !Path::new(&new).is_absolute() {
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
pub fn markdown_files(base: &Path) -> Vec<PathBuf> {
    files_under(base)
        .into_iter()
        .filter(|f| is_markdown(Path::new(f)))
        .map(|f| base.join(f))
        .collect()
}

/// Whether the links of a file are read, by its name.
pub fn is_markdown(file: &Path) -> bool {
    file.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

/// What is wrong, for people.
pub fn message(t: &Strings, broken: &Broken) -> String {
    match broken {
        Broken::NoFile(file) => fill(t.md_link_no_file, &[file]),
        Broken::NoTitle(anchor) => fill(t.md_link_no_title, &[anchor]),
        Broken::NoTitleIn(anchor, file) => fill(t.md_link_no_title_in, &[anchor, file]),
    }
}

/// A broken link as the editor shows the problems of the servers.
pub fn diagnostic(doc: &Document, t: &Strings, link: &BrokenLink) -> Diagnostic {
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

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_filesystem::By;

    #[test]
    fn a_link_to_what_is_only_online_is_not_broken() {
        let base = std::env::temp_dir().join("vyron-md-not-there").join("docs");
        let away = base.with_file_name("src").join("a.md");
        let online = |path: &Path| path == away || path == base.with_file_name("src");
        let text = "[a](../src/a.md#top) [folder](../src/) [lost](../src/b.md)\n";
        let found = broken_links(text, &base, &online);
        let said: Vec<&Broken> = found.iter().map(|l| &l.broken).collect();
        assert_eq!(said, [&Broken::NoFile("../src/b.md".into())]);
    }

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
        let found = broken_links(text, &dir, &|_| false);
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
        let found = broken_links(text, &dir, &|_| false);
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
        let mut door = Door::of_project(&dir, By::Tool, None).in_batch();
        let go = AtomicBool::new(false);
        let done = follow_on_disk(&mut door, &dir, &open, (&from, &to), &looked, &go);
        assert_eq!(door.close().files.len(), 20, "each one written is told");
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
            edited(text, &edits),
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
        let out = edited(text, &edits);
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
            edited(text, &edits),
            "[guide](../docs/guide.md) [haut](#haut) [lettre](../lettre.md)"
        );
        assert_eq!(
            relative(Path::new("/a/b"), Path::new("/a/c/d.md")),
            "../c/d.md"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_link_between_two_drives_is_written_whole() {
        let at = |dir: &str, to: &str| relative(Path::new(dir), Path::new(to));
        assert_eq!(at(r"C:\nora", r"D:\pics\a.png"), "D:/pics/a.png");
        assert_eq!(at(r"\\?\C:\nora", r"C:\pics\a.png"), "../pics/a.png");
        assert_eq!(at(r"C:\nora", r"\\?\D:\a.png"), "D:/a.png");
        // The document goes to another drive: its links still lead to the
        // same files.
        let text = "[guide](./docs/guide.md) [new](new.md) [self](README.md)";
        let edits = follow_move(
            text,
            Path::new(r"C:\nora"),
            Path::new(r"D:\nora"),
            Path::new(r"C:\nora\README.md"),
            Path::new(r"D:\nora\README.md"),
        );
        assert_eq!(
            edited(text, &edits),
            "[guide](C:/nora/docs/guide.md) [new](C:/nora/new.md) [self](README.md)"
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
        let (_, here) = follow_at(text, at("[ici]"), Some(&dir), &|_| false).unwrap();
        assert_eq!((here.path, here.line), (None, 0));
        let (span, there) = follow_at(text, at("[là]"), Some(&dir), &|_| false).unwrap();
        assert_eq!(&text[span], "[là](guide.md#installer)");
        assert_eq!(there.path, Some(dir.join("guide.md")));
        assert_eq!(there.line, 2);
        assert_eq!(
            there.section.as_deref(),
            Some("## Installer\n\nPas à pas.\n\n### Linux")
        );
        assert_eq!(follow_at(text, at("[rien]"), Some(&dir), &|_| false), None);
        assert_eq!(follow_at(text, at("[web]"), Some(&dir), &|_| false), None);
        let (_, defined) = follow_at(text, at("[ailleurs]"), Some(&dir), &|_| false).unwrap();
        assert_eq!(defined.path, Some(dir.join("guide.md")));
        assert_eq!(github_line("L12-L20"), Some(11));
        assert_eq!(github_line("installer"), None);
        // One that is only online is followed too, without its titles.
        let online = |path: &Path| path == dir.join("away.md");
        let away = resolve("", "away.md#plan", Some(&dir), &online).unwrap();
        assert_eq!((away.path, away.line), (Some(dir.join("away.md")), 0));
        assert_eq!(resolve("", "lost.md", Some(&dir), &online), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_link_does_not_look_at_another_computer() {
        // Nothing is said of these: to say one is broken, VYRON would have
        // asked that computer.
        let base = std::env::temp_dir();
        for url in [
            "//server/share/a.md",
            r"\\\\server\\share\\a.md",
            "%5C%5Cserver%5Cshare%5Ca.md",
            "%2F%2Fserver/share/a.md",
        ] {
            let text = format!("[a]({url}) and [b](no-such-file.md)");
            let found = broken_links(&text, &base, &|_| false);
            let said: Vec<&Broken> = found.iter().map(|l| &l.broken).collect();
            assert_eq!(said, [&Broken::NoFile("no-such-file.md".into())], "{url}");
        }
        assert!(!elsewhere("C:/notes/a.md"));
        assert!(!elsewhere("docs/a%20b.md"));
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
        let followed = resolve("", "guide.md#installer", Some(&dir), &|_| false).unwrap();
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
