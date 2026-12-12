//! Writing Markdown: bold, italic, code and struck text put on or taken
//! off, links, titles, lists, quotes, tables laid out in columns and a
//! table of contents kept up to date. A bar of buttons above a `.md`
//! file, and the same as commands.

use crate::look::{Palette, mix};
use crate::workbench::Workbench;
use egui::{Event, Frame, Key, Margin, Modifiers, RichText, Ui};
use std::ops::Range;
use vyron_core::log::Level;
use vyron_core::{CommandId, Language, Strings};

/// A change of the text: `range` (in characters) becomes `text`, then
/// `select` (in characters, in the new text) is selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// What is replaced.
    pub range: Range<usize>,
    /// By what.
    pub text: String,
    /// What is selected after.
    pub select: Range<usize>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-' || c == '\''
}

/// The word around `at`, if there is one.
fn word_at(chars: &[char], at: usize) -> Option<Range<usize>> {
    let mut a = at.min(chars.len());
    while a > 0 && is_word(chars[a - 1]) {
        a -= 1;
    }
    let mut b = at.min(chars.len());
    while b < chars.len() && is_word(chars[b]) {
        b += 1;
    }
    (a < b).then_some(a..b)
}

fn slice(chars: &[char], r: Range<usize>) -> String {
    chars[r].iter().collect()
}

/// Puts `mark` (`**`, `*`, `` ` ``, `~~`) around the selection, or the
/// word at the caret; takes it off when it is there already.
pub fn wrap(text: &str, sel: Range<usize>, mark: &str) -> Edit {
    let chars: Vec<char> = text.chars().collect();
    let m: Vec<char> = mark.chars().collect();
    let n = m.len();
    let sel = if sel.is_empty() {
        word_at(&chars, sel.start).unwrap_or(sel)
    } else {
        sel
    };
    let inner = slice(&chars, sel.clone());
    // The marks just outside the selection.
    let outside = sel.start >= n
        && sel.end + n <= chars.len()
        && chars[sel.start - n..sel.start] == m[..]
        && chars[sel.end..sel.end + n] == m[..]
        // `*` is not the half of `**`.
        && !(mark == "*" && sel.start > n && chars[sel.start - n - 1] == '*' && chars.get(sel.end + n) == Some(&'*'));
    if outside && !sel.is_empty() {
        let start = sel.start - n;
        return Edit {
            range: start..sel.end + n,
            text: inner.clone(),
            select: start..start + inner.chars().count(),
        };
    }
    // The marks inside the selection.
    let len = inner.chars().count();
    if len >= 2 * n && inner.starts_with(mark) && inner.ends_with(mark) {
        let bare: String = inner.chars().skip(n).take(len - 2 * n).collect();
        let count = bare.chars().count();
        return Edit {
            range: sel.clone(),
            text: bare,
            select: sel.start..sel.start + count,
        };
    }
    Edit {
        range: sel.clone(),
        text: format!("{mark}{inner}{mark}"),
        select: sel.start + n..sel.start + n + len,
    }
}

/// Makes a link of the selection, or the word at the caret: the caret
/// goes between the parentheses. A selected address becomes the target.
pub fn link(text: &str, sel: Range<usize>) -> Edit {
    let chars: Vec<char> = text.chars().collect();
    let sel = if sel.is_empty() {
        word_at(&chars, sel.start).unwrap_or(sel)
    } else {
        sel
    };
    let inner = slice(&chars, sel.clone());
    if is_url(&inner) {
        let out = format!("[]({inner})");
        return Edit {
            range: sel.clone(),
            text: out,
            select: sel.start + 1..sel.start + 1,
        };
    }
    let len = inner.chars().count();
    let at = sel.start + len + 3;
    Edit {
        range: sel,
        text: format!("[{inner}]()"),
        select: at..at,
    }
}

/// Whether a text is a web address.
pub fn is_url(s: &str) -> bool {
    (s.starts_with("https://") || s.starts_with("http://"))
        && s.len() > 8
        && !s.contains(char::is_whitespace)
}

/// What pasting `pasted` over `selected` gives in Markdown: a link, when
/// an address is pasted over words.
pub fn paste_link(selected: &str, pasted: &str) -> Option<String> {
    let url = pasted.trim();
    (!selected.is_empty() && !selected.contains('\n') && !is_url(selected) && is_url(url))
        .then(|| format!("[{selected}]({url})"))
}

/// The lines touched by a selection.
fn lines_of(text: &str, sel: &Range<usize>) -> (usize, usize) {
    let mut line = 0;
    let (mut first, mut last) = (0, 0);
    for (i, c) in text.chars().enumerate() {
        if i == sel.start {
            first = line;
        }
        if i == sel.end {
            last = line;
            break;
        }
        if c == '\n' {
            line += 1;
        }
    }
    if sel.start >= text.chars().count() {
        first = line;
    }
    if sel.end >= text.chars().count() {
        last = line;
    }
    // A selection that ends at the start of a line leaves that line alone.
    if last > first && sel.end > 0 && text.chars().nth(sel.end - 1) == Some('\n') {
        last -= 1;
    }
    (first, last.max(first))
}

/// Replaces lines `first..=last` with `new`, selecting them.
fn rewrite_lines(text: &str, first: usize, last: usize, new: &[String]) -> Edit {
    let mut start = 0;
    let mut end = text.chars().count();
    let mut line = 0;
    for (i, c) in text.chars().enumerate() {
        if c == '\n' {
            if line == last {
                end = i;
                break;
            }
            line += 1;
            if line == first {
                start = i + 1;
            }
        }
    }
    if first == 0 {
        start = 0;
    }
    let out = new.join("\n");
    let len = out.chars().count();
    Edit {
        range: start..end,
        text: out,
        select: start..start + len,
    }
}

/// The kinds of lines that a button puts on or takes off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prefix {
    /// `- `
    Bullet,
    /// `1. `, `2. `…
    Numbered,
    /// `- [ ] `
    Task,
    /// `> `
    Quote,
}

/// What a line starts with, besides its spaces: a marker of a list or a
/// quote, as `(indent, marker, rest)`.
fn split_marker(line: &str) -> (String, String, String) {
    let indent: String = line
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let rest = &line[indent.len()..];
    for m in [
        "- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "- ", "* ", "+ ", "> ",
    ] {
        if let Some(r) = rest.strip_prefix(m) {
            return (indent, m.to_owned(), r.to_owned());
        }
    }
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if !digits.is_empty() {
        let tail = &rest[digits.len()..];
        for sign in [". ", ") "] {
            if let Some(r) = tail.strip_prefix(sign) {
                return (indent, format!("{digits}{sign}"), r.to_owned());
            }
        }
    }
    (indent, String::new(), rest.to_owned())
}

fn is_kind(marker: &str, kind: Prefix) -> bool {
    match kind {
        Prefix::Bullet => matches!(marker, "- " | "* " | "+ "),
        Prefix::Numbered => marker.starts_with(|c: char| c.is_ascii_digit()),
        Prefix::Task => marker.len() == 6 && marker.contains('['),
        Prefix::Quote => marker == "> ",
    }
}

/// Puts the marker of `kind` on the lines of the selection, in place of
/// another one; takes it off when they all have it. Blank lines are left.
pub fn prefix(text: &str, sel: Range<usize>, kind: Prefix) -> Edit {
    let (first, last) = lines_of(text, &sel);
    let lines: Vec<&str> = text.split('\n').collect();
    let chosen: Vec<&str> = lines[first..=last.min(lines.len() - 1)].to_vec();
    let all = chosen
        .iter()
        .filter(|l| !l.trim().is_empty())
        .all(|l| is_kind(&split_marker(l).1, kind));
    let mut n = 0;
    let new: Vec<String> = chosen
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                return (*l).to_owned();
            }
            let (indent, _, rest) = split_marker(l);
            if all {
                return format!("{indent}{rest}");
            }
            n += 1;
            let marker = match kind {
                Prefix::Bullet => "- ".to_owned(),
                Prefix::Numbered => format!("{n}. "),
                Prefix::Task => "- [ ] ".to_owned(),
                Prefix::Quote => "> ".to_owned(),
            };
            format!("{indent}{marker}{rest}")
        })
        .collect();
    rewrite_lines(text, first, last, &new)
}

/// Where the box of a task is on a line, in characters, and whether it is
/// ticked: `- [ ] `, `* [x] `, `1. [ ] `… after any indentation.
pub(crate) fn task_box(line: &str) -> Option<(usize, bool)> {
    let chars: Vec<char> = line.chars().collect();
    let mut i = chars
        .iter()
        .take_while(|c| **c == ' ' || **c == '\t')
        .count();
    match chars.get(i) {
        Some('-' | '*' | '+') => i += 1,
        Some(c) if c.is_ascii_digit() => {
            while chars.get(i).is_some_and(char::is_ascii_digit) {
                i += 1;
            }
            if !matches!(chars.get(i), Some('.' | ')')) {
                return None;
            }
            i += 1;
        }
        _ => return None,
    }
    if chars.get(i) != Some(&' ') || chars.get(i + 1) != Some(&'[') {
        return None;
    }
    let done = match chars.get(i + 2) {
        Some(' ') => false,
        Some('x' | 'X') => true,
        _ => return None,
    };
    let after = chars.get(i + 4);
    (chars.get(i + 3) == Some(&']') && after.is_none_or(|c| c.is_whitespace()))
        .then_some((i + 2, done))
}

/// Ticks the tasks of lines `first..=last`, or unticks them all when they
/// are all done; the other lines are left. `None` when there is no task.
/// The text keeps its length, so `select` stays where it was.
pub fn toggle_tasks(text: &str, first: usize, last: usize, select: Range<usize>) -> Option<Edit> {
    let lines: Vec<&str> = text.split('\n').collect();
    let last = last.min(lines.len().saturating_sub(1));
    let boxes: Vec<(usize, Option<(usize, bool)>)> = (first..=last)
        .map(|n| (n, lines.get(n).and_then(|l| task_box(l))))
        .collect();
    if boxes.iter().all(|(_, b)| b.is_none()) {
        return None;
    }
    let tick = boxes.iter().any(|(_, b)| matches!(b, Some((_, false))));
    let new: Vec<String> = boxes
        .iter()
        .map(|(n, b)| match b {
            Some((at, _)) => {
                let mut chars: Vec<char> = lines[*n].chars().collect();
                chars[*at] = if tick { 'x' } else { ' ' };
                chars.into_iter().collect()
            }
            None => lines[*n].to_owned(),
        })
        .collect();
    let mut edit = rewrite_lines(text, first, last, &new);
    edit.select = select;
    Some(edit)
}

/// Replaces lines `first..=last` with `new`, each given with the length of
/// the marker it had at its start (a `#` or a number, in characters): the
/// selection keeps its place in the text, moved with what was before it.
fn rewrite_marked(
    text: &str,
    first: usize,
    last: usize,
    new: &[(String, usize)],
    select: Range<usize>,
) -> Edit {
    let lines: Vec<&str> = text.split('\n').collect();
    let lens: Vec<usize> = lines.iter().map(|l| l.chars().count()).collect();
    let mut starts = Vec::with_capacity(lines.len());
    let mut at = 0;
    for len in &lens {
        starts.push(at);
        at += len + 1;
    }
    let strings: Vec<String> = new.iter().map(|(l, _)| l.clone()).collect();
    let mut edit = rewrite_lines(text, first, last, &strings);
    let delta: Vec<isize> = new
        .iter()
        .zip(first..=last)
        .map(|((l, _), n)| l.chars().count() as isize - lens[n] as isize)
        .collect();
    let map = |offset: usize| -> usize {
        let line = starts.partition_point(|&s| s <= offset).saturating_sub(1);
        let column = offset - starts[line];
        if line < first {
            return offset;
        }
        if line > last {
            return (offset as isize + delta.iter().sum::<isize>()) as usize;
        }
        let k = line - first;
        let before: isize = delta[..k].iter().sum();
        let start = (starts[line] as isize + before) as usize;
        let (new_line, marker) = &new[k];
        let column = if column >= *marker {
            (column as isize + delta[k]).max(0) as usize
        } else {
            column
        };
        start + column.min(new_line.chars().count())
    };
    edit.select = map(select.start)..map(select.end);
    edit
}

/// For each line, whether it is in a block of code (its fences too).
fn code_lines(lines: &[&str]) -> Vec<bool> {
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

/// Why the titles could not be moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadingRefusal {
    /// No title on the lines.
    NoHeading,
    /// They are all at the first level already, or at the sixth.
    Edge,
}

/// Moves the titles of lines `first..=last` one level up (`##` → `#`) or
/// down (`#` → `##`); the other lines, and blocks of code, are left. When
/// one of them can go no further, none moves.
pub fn shift_headings(
    text: &str,
    first: usize,
    last: usize,
    deeper: bool,
    select: Range<usize>,
) -> Result<Edit, HeadingRefusal> {
    let lines: Vec<&str> = text.split('\n').collect();
    let last = last.min(lines.len().saturating_sub(1));
    let code = code_lines(&lines);
    let level = |n: usize| -> Option<usize> {
        let line = lines[n];
        let hashes = line.chars().take_while(|c| *c == '#').count();
        ((1..=6).contains(&hashes)
            && !code[n]
            && (line.len() == hashes || line[hashes..].starts_with(' ')))
        .then_some(hashes)
    };
    let levels: Vec<Option<usize>> = (first..=last).map(level).collect();
    if levels.iter().all(Option::is_none) {
        return Err(HeadingRefusal::NoHeading);
    }
    if levels
        .iter()
        .flatten()
        .any(|l| if deeper { *l == 6 } else { *l == 1 })
    {
        return Err(HeadingRefusal::Edge);
    }
    let new: Vec<(String, usize)> = levels
        .iter()
        .zip(first..=last)
        .map(|(l, n)| match l {
            Some(l) => {
                let to = if deeper { l + 1 } else { l - 1 };
                (format!("{}{}", "#".repeat(to), &lines[n][*l..]), *l)
            }
            None => (lines[n].to_owned(), 0),
        })
        .collect();
    Ok(rewrite_marked(text, first, last, &new, select))
}

/// The number of columns of the indentation of a line, a tab counting four.
fn indent_width(line: &str) -> usize {
    line.chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum()
}

/// Numbers again the numbered items of the list around `line`, from the
/// number of the first one, level by level: `1. 2. 3.`, and `1. 2.` again
/// in each nested list. `None` when there is no numbered list there.
pub fn renumber_list(text: &str, line: usize, select: Range<usize>) -> Option<Edit> {
    let lines: Vec<&str> = text.split('\n').collect();
    let code = code_lines(&lines);
    let is_item = |n: usize| {
        let m = split_marker(lines[n]).1;
        !code[n] && !m.is_empty() && m != "> "
    };
    let listy = |n: usize| {
        is_item(n) || (!code[n] && lines[n].starts_with([' ', '\t']) && !lines[n].trim().is_empty())
    };
    let blank = |n: usize| lines[n].trim().is_empty();
    if line >= lines.len() || !listy(line) {
        return None;
    }
    let mut first = line;
    while first > 0 {
        if listy(first - 1) {
            first -= 1;
        } else if first >= 2 && blank(first - 1) && listy(first - 2) {
            first -= 2;
        } else {
            break;
        }
    }
    let mut last = line;
    while last + 1 < lines.len() {
        if listy(last + 1) {
            last += 1;
        } else if last + 2 < lines.len() && blank(last + 1) && listy(last + 2) {
            last += 2;
        } else {
            break;
        }
    }
    // The lists open at each indentation: (indentation, next number).
    let mut open: Vec<(usize, u64)> = Vec::new();
    let mut numbered = false;
    let mut new = Vec::new();
    for (n, &l) in lines.iter().enumerate().take(last + 1).skip(first) {
        if !is_item(n) {
            new.push((l.to_owned(), 0));
            continue;
        }
        let width = indent_width(l);
        while open.last().is_some_and(|(w, _)| *w > width) {
            open.pop();
        }
        let (indent, marker, rest) = split_marker(l);
        let digits: String = marker.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            // A bullet ends a numbered list at its level.
            if open.last().is_some_and(|(w, _)| *w == width) {
                open.pop();
            }
            new.push((l.to_owned(), 0));
            continue;
        }
        numbered = true;
        let sign = &marker[digits.len()..];
        let number = match open.last_mut() {
            Some((w, next)) if *w == width => {
                let n = *next;
                *next += 1;
                n
            }
            _ => {
                let own = digits.parse::<u64>().unwrap_or(1);
                open.push((width, own + 1));
                own
            }
        };
        let old = indent.chars().count() + marker.chars().count();
        new.push((format!("{indent}{number}{sign}{rest}"), old));
    }
    numbered.then(|| rewrite_marked(text, first, last, &new, select))
}

/// The name of a footnote written `[^name]` at the start of `s`, and its
/// length in chars.
fn footnote_at(s: &[char]) -> Option<(String, usize)> {
    if s.len() < 4 || s[0] != '[' || s[1] != '^' {
        return None;
    }
    let end = s
        .iter()
        .skip(2)
        .position(|&c| c == ']' || c.is_whitespace())?
        + 2;
    (s[end] == ']' && end > 2).then(|| (s[2..end].iter().collect(), end + 1))
}

/// Inserts a footnote: its reference `[^n]` after the selection, its note
/// `[^n]: ` at the end of the document, where the caret goes to write it.
/// `n` follows the largest number already used.
pub fn insert_footnote(text: &str, select: Range<usize>) -> Edit {
    let chars: Vec<char> = text.chars().collect();
    let lines: Vec<&str> = text.split('\n').collect();
    let code = code_lines(&lines);
    let mut largest = 0u64;
    for (line, in_code) in lines.iter().zip(&code) {
        if *in_code {
            continue;
        }
        let l: Vec<char> = line.chars().collect();
        for i in 0..l.len() {
            if let Some((name, _)) = footnote_at(&l[i..])
                && let Ok(n) = name.parse::<u64>()
            {
                largest = largest.max(n);
            }
        }
    }
    let name = format!("[^{}]", largest + 1);
    let at = select.end.min(chars.len());
    let mut new = name.clone();
    new.extend(&chars[at..]);
    // Under the notes already at the end, or after a blank line.
    let last = lines.iter().rev().find(|l| !l.trim().is_empty());
    let after_note = last.is_some_and(|l| {
        let l: Vec<char> = l.trim_start().chars().collect();
        footnote_at(&l).is_some_and(|(_, n)| l.get(n) == Some(&':'))
    });
    let trimmed = new.trim_end_matches('\n').len();
    new.truncate(trimmed);
    new.push_str(if after_note { "\n" } else { "\n\n" });
    new.push_str(&name);
    new.push_str(": ");
    let end = at + new.chars().count();
    if text.ends_with('\n') {
        new.push('\n');
    }
    Edit {
        range: at..chars.len(),
        text: new,
        select: end..end,
    }
}

/// The next level of title of the line of the caret: none, `#` … `######`,
/// then none again.
pub fn heading(text: &str, sel: Range<usize>) -> Edit {
    let (first, _) = lines_of(text, &sel);
    let line = text.split('\n').nth(first).unwrap_or("");
    let hashes = line.chars().take_while(|c| *c == '#').count();
    let rest = if hashes > 0 && line[hashes..].starts_with(' ') {
        &line[hashes + 1..]
    } else if hashes > 0 && line.len() == hashes {
        ""
    } else {
        line
    };
    let level = if hashes > 0 && (line.len() == hashes || line[hashes..].starts_with(' ')) {
        hashes
    } else {
        0
    };
    let new = match level {
        6 => rest.to_owned(),
        l => format!("{} {rest}", "#".repeat(l + 1)),
    };
    let mut e = rewrite_lines(text, first, first, &[new]);
    // The caret at the end of the title.
    e.select = e.select.end..e.select.end;
    e
}

/// The cells of a row of a table, without the outer bars.
fn cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t
        .strip_suffix('|')
        .filter(|s| !s.ends_with('\\'))
        .unwrap_or(t);
    let mut out = Vec::new();
    let mut cell = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cell.push_str("\\|");
                chars.next();
            }
            '|' => out.push(std::mem::take(&mut cell).trim().to_owned()),
            c => cell.push(c),
        }
    }
    out.push(cell.trim().to_owned());
    out
}

/// The alignment of a column, from the line under the head.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Align {
    None,
    Left,
    Center,
    Right,
}

fn align_of(cell: &str) -> Option<Align> {
    let c = cell.trim();
    let body = c.trim_start_matches(':').trim_end_matches(':');
    if body.is_empty() || !body.chars().all(|ch| ch == '-') {
        return None;
    }
    Some(match (c.starts_with(':'), c.ends_with(':')) {
        (true, true) => Align::Center,
        (false, true) => Align::Right,
        (true, false) => Align::Left,
        (false, false) => Align::None,
    })
}

fn is_row(line: &str) -> bool {
    line.trim_start().starts_with('|')
}

/// A Markdown table of the text: its lines, its cells and how its columns
/// are aligned.
struct Table {
    first: usize,
    last: usize,
    rows: Vec<Vec<String>>,
    aligns: Vec<Align>,
    indent: String,
}

impl Table {
    /// The table around line `at`; none when the line is not in a table.
    fn around(text: &str, at: usize) -> Option<Table> {
        let lines: Vec<&str> = text.split('\n').collect();
        if !lines.get(at).is_some_and(|l| is_row(l)) {
            return None;
        }
        let mut first = at;
        while first > 0 && is_row(lines[first - 1]) {
            first -= 1;
        }
        let mut last = at;
        while last + 1 < lines.len() && is_row(lines[last + 1]) {
            last += 1;
        }
        let rows: Vec<Vec<String>> = lines[first..=last].iter().map(|l| cells(l)).collect();
        let aligns = rows
            .get(1)
            .and_then(|r| r.iter().map(|c| align_of(c)).collect::<Option<Vec<_>>>())?;
        let indent = lines[first]
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect();
        Some(Table {
            first,
            last,
            rows,
            aligns,
            indent,
        })
    }

    /// The number of columns: of the longest row, or of the line under
    /// the head.
    fn columns(&self) -> usize {
        self.rows
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .max(self.aligns.len())
    }

    /// The lines of the table laid out in columns.
    fn layout(&self) -> Vec<String> {
        let columns = self.columns();
        let width = |s: &str| s.chars().count();
        let mut widths = vec![3; columns];
        for (k, row) in self.rows.iter().enumerate() {
            if k == 1 {
                continue;
            }
            for (c, cell) in row.iter().enumerate() {
                widths[c] = widths[c].max(width(cell));
            }
        }
        let indent = &self.indent;
        self.rows
            .iter()
            .enumerate()
            .map(|(k, row)| {
                let parts: Vec<String> = (0..columns)
                    .map(|c| {
                        let w = widths[c];
                        let a = self.aligns.get(c).copied().unwrap_or(Align::None);
                        if k == 1 {
                            return match a {
                                Align::None => "-".repeat(w),
                                Align::Left => format!(":{}", "-".repeat(w - 1)),
                                Align::Right => format!("{}:", "-".repeat(w - 1)),
                                Align::Center => format!(":{}:", "-".repeat(w - 2)),
                            };
                        }
                        let cell = row.get(c).map(String::as_str).unwrap_or("");
                        let pad = w - width(cell);
                        match a {
                            Align::Right => format!("{}{cell}", " ".repeat(pad)),
                            Align::Center => {
                                format!(
                                    "{}{cell}{}",
                                    " ".repeat(pad / 2),
                                    " ".repeat(pad - pad / 2)
                                )
                            }
                            _ => format!("{cell}{}", " ".repeat(pad)),
                        }
                    })
                    .collect();
                format!("{indent}| {} |", parts.join(" | "))
            })
            .collect()
    }
}

/// Lays the table around line `at` out in columns, as `(first, last,
/// lines)`; none when the line is not in a table.
pub fn table_at(text: &str, at: usize) -> Option<(usize, usize, Vec<String>)> {
    let table = Table::around(text, at)?;
    Some((table.first, table.last, table.layout()))
}

/// What to change in a Markdown table, at the caret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableChange {
    /// A row with empty cells under the caret's (under the head, from it).
    InsertRow,
    /// A column after the caret's, its title to be typed over.
    InsertColumn,
    /// The caret's column taken away.
    DeleteColumn,
    /// The caret's column aligned the next way: as written, on the left,
    /// in the center, on the right, and again.
    AlignColumn,
    /// The caret's column moved one place to the left.
    MoveColumnLeft,
    /// The caret's column moved one place to the right.
    MoveColumnRight,
    /// The rows under the head sorted by the caret's column, numbers by
    /// their value; sorted already, the other way round.
    SortByColumn,
}

/// Why a table could not be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableRefusal {
    /// The caret is in no table.
    NoTable,
    /// The table has one column only.
    LastColumn,
    /// The column is at the edge it would move past.
    Edge,
}

/// The cell of a row the character `column` is in: the number of bars
/// before it, a bar written `\|` aside.
fn cell_of(line: &str, column: usize) -> usize {
    let chars: Vec<char> = line.chars().collect();
    let mut bars: usize = 0;
    for (i, c) in chars.iter().enumerate().take(column) {
        if *c == '|' && (i == 0 || chars[i - 1] != '\\') {
            bars += 1;
        }
    }
    bars.saturating_sub(1)
}

/// Where the text of cell `k` of a row laid out starts and ends, in
/// characters; an empty cell is the place after its bar and a space.
fn cell_span(line: &str, k: usize) -> Range<usize> {
    let chars: Vec<char> = line.chars().collect();
    let mut bars = 0;
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '|' && (i == 0 || chars[i - 1] != '\\') {
            bars += 1;
            if bars == k + 1 {
                break;
            }
        }
        i += 1;
    }
    let open = (i + 2).min(chars.len());
    let mut close = open;
    while close < chars.len() && !(chars[close] == '|' && chars[close - 1] != '\\') {
        close += 1;
    }
    let mut start = open;
    while start < close && chars[start] == ' ' {
        start += 1;
    }
    let mut end = close;
    while end > start && chars[end - 1] == ' ' {
        end -= 1;
    }
    if start == end { open..open } else { start..end }
}

/// Changes the table at the caret, on `line` at character `column`, and
/// lays it out again: a row or a column added, or a column taken away.
/// A new column is titled `title`, selected to be typed over.
pub fn change_table(
    text: &str,
    line: usize,
    column: usize,
    change: TableChange,
    title: &str,
) -> Result<Edit, TableRefusal> {
    let mut table = Table::around(text, line).ok_or(TableRefusal::NoTable)?;
    let row = line - table.first;
    let row_text = text.split('\n').nth(line).unwrap_or("");
    let columns = table.columns();
    let cell = cell_of(row_text, column).min(columns.saturating_sub(1));
    for r in &mut table.rows {
        r.resize(columns, String::new());
    }
    table.aligns.resize(columns, Align::None);
    let (to_row, to_cell, select) = match change {
        TableChange::InsertRow => {
            let at = (row + 1).max(2);
            table.rows.insert(at, vec![String::new(); columns]);
            (at, 0, false)
        }
        TableChange::InsertColumn => {
            let at = cell + 1;
            for (k, r) in table.rows.iter_mut().enumerate() {
                let new = match k {
                    0 => title.to_owned(),
                    1 => "---".to_owned(),
                    _ => String::new(),
                };
                r.insert(at, new);
            }
            table.aligns.insert(at, Align::None);
            (0, at, true)
        }
        TableChange::DeleteColumn => {
            if columns < 2 {
                return Err(TableRefusal::LastColumn);
            }
            for r in &mut table.rows {
                r.remove(cell);
            }
            table.aligns.remove(cell);
            (row, cell.min(columns - 2), false)
        }
        TableChange::AlignColumn => {
            table.aligns[cell] = match table.aligns[cell] {
                Align::None => Align::Left,
                Align::Left => Align::Center,
                Align::Center => Align::Right,
                Align::Right => Align::None,
            };
            (row, cell, false)
        }
        TableChange::MoveColumnLeft | TableChange::MoveColumnRight => {
            let to = if change == TableChange::MoveColumnLeft {
                cell.checked_sub(1)
            } else {
                Some(cell + 1).filter(|c| *c < columns)
            };
            let to = to.ok_or(TableRefusal::Edge)?;
            for r in &mut table.rows {
                r.swap(cell, to);
            }
            table.aligns.swap(cell, to);
            (row, to, false)
        }
        TableChange::SortByColumn => {
            if table.rows.len() > 2 {
                let order = |a: &Vec<String>, b: &Vec<String>| {
                    vyron_editor::buffer::natural_order(&a[cell], &b[cell])
                };
                let body: Vec<Vec<String>> = table.rows[2..].to_vec();
                let mut sorted = body.clone();
                sorted.sort_by(order);
                if sorted == body {
                    sorted.sort_by(|a, b| order(b, a));
                }
                table.rows.truncate(2);
                table.rows.extend(sorted);
            }
            (0, cell, false)
        }
    };
    Ok(table.rewrite(text, to_row, to_cell, select))
}

impl Table {
    /// The table laid out in place of its lines, with the text of a cell
    /// selected (or the caret at its start).
    fn rewrite(&self, text: &str, row: usize, cell: usize, select: bool) -> Edit {
        let out = self.layout();
        let mut edit = rewrite_lines(text, self.first, self.last, &out);
        let before: usize = out[..row].iter().map(|l| l.chars().count() + 1).sum();
        let span = cell_span(&out[row], cell);
        let at = edit.range.start + before;
        edit.select = if select {
            at + span.start..at + span.end
        } else {
            at + span.start..at + span.start
        };
        edit
    }
}

/// Tab in a Markdown table, on `line` at character `column`: the table
/// laid out again and the text of the next cell selected — the first of
/// the next row after the last of a row, a new row after the last cell.
/// With `back`, the cell before; none past the first. None out of a table.
pub fn table_tab(text: &str, line: usize, column: usize, back: bool) -> Option<Edit> {
    let mut table = Table::around(text, line)?;
    let columns = table.columns();
    for r in &mut table.rows {
        r.resize(columns, String::new());
    }
    table.aligns.resize(columns, Align::None);
    let row_text = text.split('\n').nth(line).unwrap_or("");
    let row = line - table.first;
    let cell = cell_of(row_text, column).min(columns - 1);
    // The line under the head holds no cell to fill.
    let row = if row == 1 && back { 0 } else { row };
    let (row, cell) = if back {
        match (row, cell) {
            (0, 0) => (0, 0),
            (2, 0) => (0, columns - 1),
            (r, 0) => (r - 1, columns - 1),
            (r, c) => (r, c - 1),
        }
    } else if row == 1 {
        (2.min(table.rows.len()), 0)
    } else if cell + 1 < columns {
        (row, cell + 1)
    } else {
        let next = if row == 0 { 2 } else { row + 1 };
        (next, 0)
    };
    if row == table.rows.len() {
        table.rows.push(vec![String::new(); columns]);
    }
    Some(table.rewrite(text, row, cell, true))
}

/// The anchor GitHub gives a title.
pub fn slug(title: &str) -> String {
    title
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

const TOC_START: &str = "<!-- toc -->";
const TOC_END: &str = "<!-- /toc -->";

/// The titles of a document, outside its blocks of code, as `(level,
/// text)`.
pub fn titles(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut fence: Option<&str> = None;
    let mut in_toc = false;
    for line in text.split('\n') {
        let t = line.trim_start();
        if let Some(f) = fence {
            if t.starts_with(f) {
                fence = None;
            }
            continue;
        }
        if t.starts_with("```") {
            fence = Some("```");
            continue;
        }
        if t.starts_with("~~~") {
            fence = Some("~~~");
            continue;
        }
        if t.starts_with(TOC_START) {
            in_toc = true;
        }
        if t.starts_with(TOC_END) {
            in_toc = false;
        }
        if in_toc || line.starts_with(' ') {
            continue;
        }
        let hashes = line.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
            let title = line[hashes + 1..].trim().trim_end_matches('#').trim();
            if !title.is_empty() {
                out.push((hashes, title.to_owned()));
            }
        }
    }
    out
}

/// The table of contents of a document: a list of links to its titles,
/// the single top title left out, between two markers.
pub fn toc(text: &str) -> String {
    let mut all = titles(text);
    if all.iter().filter(|(l, _)| *l == 1).count() == 1 && all.first().is_some_and(|(l, _)| *l == 1)
    {
        all.remove(0);
    }
    let top = all.iter().map(|(l, _)| *l).min().unwrap_or(1);
    let mut seen = std::collections::HashMap::new();
    let mut out = vec![TOC_START.to_owned(), String::new()];
    for (level, title) in &all {
        let base = slug(&strip_inline(title));
        let n = seen.entry(base.clone()).or_insert(0usize);
        let anchor = if *n == 0 {
            base.clone()
        } else {
            format!("{base}-{n}")
        };
        *n += 1;
        out.push(format!(
            "{}- [{}](#{anchor})",
            "  ".repeat(level - top),
            strip_inline(title)
        ));
    }
    out.push(String::new());
    out.push(TOC_END.to_owned());
    out.join("\n")
}

/// A title without its links and marks: `[a](b)` reads `a`.
fn strip_inline(title: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = title.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '[' => {
                if let Some(close) = chars[i..].iter().position(|c| *c == ']') {
                    let close = i + close;
                    out.extend(&chars[i + 1..close]);
                    i = close + 1;
                    if chars.get(i) == Some(&'(')
                        && let Some(end) = chars[i..].iter().position(|c| *c == ')')
                    {
                        i += end + 1;
                    }
                    continue;
                }
                out.push('[');
            }
            '*' | '`' | '~' => {}
            c => out.push(c),
        }
        i += 1;
    }
    out
}

/// Puts the table of contents at the caret, or updates the one there is.
pub fn toc_edit(text: &str, caret: usize) -> Edit {
    let fresh = toc(text);
    let chars: Vec<char> = text.chars().collect();
    let find = |needle: &str| {
        let n: Vec<char> = needle.chars().collect();
        chars.windows(n.len()).position(|w| w == n.as_slice())
    };
    if let (Some(a), Some(b)) = (find(TOC_START), find(TOC_END))
        && a < b
    {
        let end = b + TOC_END.chars().count();
        let len = fresh.chars().count();
        return Edit {
            range: a..end,
            text: fresh,
            select: a + len..a + len,
        };
    }
    // At the start of the line of the caret.
    let mut start = caret.min(chars.len());
    while start > 0 && chars[start - 1] != '\n' {
        start -= 1;
    }
    let text = format!("{fresh}\n\n");
    let len = text.chars().count();
    Edit {
        range: start..start,
        text,
        select: start + len..start + len,
    }
}

/// A table to fill in, at the caret.
pub fn new_table(t: &Strings) -> String {
    let c = t.md_column;
    format!("| {c} 1 | {c} 2 |\n| --- | --- |\n|  |  |\n")
}

impl Workbench {
    /// Applies an edit to the document being edited.
    fn md_apply(&mut self, edit: Edit) {
        let Some(d) = self.active_document_mut() else {
            return;
        };
        let caret = edit.text.chars().count();
        d.buffer.replace_with_caret(edit.range, &edit.text, caret);
        d.buffer.select(edit.select.start, edit.select.end);
        self.focus_editor = true;
    }

    /// Runs a writing tool of Markdown on the document being edited.
    pub(crate) fn markdown_tool(&mut self, command: CommandId) {
        let t = self.strings();
        let Some(d) = self.active_document() else {
            return;
        };
        if d.language != Language::Markdown {
            self.say(Level::Info, t.md_not_markdown.to_owned());
            return;
        }
        let text = d.buffer.text();
        let s = d.buffer.selection();
        let sel = s.range();
        let edit = match command {
            CommandId::MarkdownBold => wrap(&text, sel, "**"),
            CommandId::MarkdownItalic => wrap(&text, sel, "*"),
            CommandId::MarkdownStrikethrough => wrap(&text, sel, "~~"),
            CommandId::MarkdownCode => wrap(&text, sel, "`"),
            CommandId::MarkdownLink => link(&text, sel),
            CommandId::MarkdownHeading => heading(&text, sel),
            CommandId::MarkdownBulletList => prefix(&text, sel, Prefix::Bullet),
            CommandId::MarkdownNumberedList => prefix(&text, sel, Prefix::Numbered),
            CommandId::MarkdownTaskList => prefix(&text, sel, Prefix::Task),
            CommandId::MarkdownQuote => prefix(&text, sel, Prefix::Quote),
            CommandId::MarkdownInsertFootnote => insert_footnote(&text, sel),
            CommandId::MarkdownRenumberList => {
                let (line, _) = d.buffer.caret_position();
                match renumber_list(&text, line, sel) {
                    Some(edit) => edit,
                    None => {
                        self.say(Level::Info, t.markdown_no_numbered_list.to_owned());
                        return;
                    }
                }
            }
            CommandId::MarkdownPromoteHeading | CommandId::MarkdownDemoteHeading => {
                let (first, last) = lines_of(&text, &sel);
                let deeper = command == CommandId::MarkdownDemoteHeading;
                match shift_headings(&text, first, last, deeper, sel) {
                    Ok(edit) => edit,
                    Err(refusal) => {
                        let why = match refusal {
                            HeadingRefusal::NoHeading => t.markdown_no_heading,
                            HeadingRefusal::Edge => t.markdown_heading_edge,
                        };
                        self.say(Level::Info, why.to_owned());
                        return;
                    }
                }
            }
            CommandId::MarkdownToggleTask => {
                let (first, last) = lines_of(&text, &sel);
                match toggle_tasks(&text, first, last, sel) {
                    Some(edit) => edit,
                    None => {
                        self.say(Level::Info, t.markdown_no_task.to_owned());
                        return;
                    }
                }
            }
            CommandId::MarkdownTableOfContents => toc_edit(&text, s.head),
            CommandId::MarkdownTableInsertRow
            | CommandId::MarkdownTableInsertColumn
            | CommandId::MarkdownTableDeleteColumn
            | CommandId::MarkdownTableAlignColumn
            | CommandId::MarkdownTableMoveColumnLeft
            | CommandId::MarkdownTableMoveColumnRight
            | CommandId::MarkdownTableSortByColumn => {
                let (line, column) = d.buffer.caret_position();
                let change = match command {
                    CommandId::MarkdownTableInsertRow => TableChange::InsertRow,
                    CommandId::MarkdownTableInsertColumn => TableChange::InsertColumn,
                    CommandId::MarkdownTableAlignColumn => TableChange::AlignColumn,
                    CommandId::MarkdownTableMoveColumnLeft => TableChange::MoveColumnLeft,
                    CommandId::MarkdownTableMoveColumnRight => TableChange::MoveColumnRight,
                    CommandId::MarkdownTableSortByColumn => TableChange::SortByColumn,
                    _ => TableChange::DeleteColumn,
                };
                match change_table(&text, line, column, change, t.md_column) {
                    Ok(edit) => edit,
                    Err(refusal) => {
                        let why = match refusal {
                            TableRefusal::NoTable => t.markdown_table_nothing,
                            TableRefusal::LastColumn => t.table_last_column,
                            TableRefusal::Edge => t.table_column_edge,
                        };
                        self.say(Level::Info, why.to_owned());
                        return;
                    }
                }
            }
            CommandId::MarkdownTable => {
                let (line, _) = d.buffer.caret_position();
                match table_at(&text, line) {
                    Some((first, last, rows)) => rewrite_lines(&text, first, last, &rows),
                    None => {
                        let table = new_table(t);
                        let at = sel.start;
                        let prefix = if at > 0 && text.chars().nth(at - 1) != Some('\n') {
                            "\n\n"
                        } else {
                            ""
                        };
                        let all = format!("{prefix}{table}");
                        // The first title selected, to be typed over.
                        let from = at + prefix.chars().count() + 2;
                        let len = t.md_column.chars().count() + 2;
                        Edit {
                            range: sel,
                            text: all,
                            select: from..from + len,
                        }
                    }
                }
            }
            _ => return,
        };
        self.md_apply(edit);
    }
}

/// Whether the caret of a Markdown document is on a row of a table.
pub(crate) fn caret_in_table(doc: &crate::document::Document) -> bool {
    if doc.language != Language::Markdown {
        return false;
    }
    let (line, _) = doc.buffer.caret_position();
    is_row(&doc.buffer.rope().line(line))
}

/// Before the editor reads the keys: Tab and Shift+Tab in a Markdown
/// table go from cell to cell.
pub(crate) fn before_editor(wb: &mut Workbench, ui: &mut Ui, index: usize, pane: usize) {
    let doc = &wb.docs[index];
    if doc.language != Language::Markdown
        || doc.buffer.is_read_only()
        || doc.buffer.selections().len() > 1
        || ui.memory(|m| m.focused()) != Some(crate::editor::id(doc.id, pane))
    {
        return;
    }
    let is_tab = |e: &Event| {
        matches!(
            e,
            Event::Key {
                key: Key::Tab,
                pressed: true,
                modifiers,
                ..
            } if *modifiers == Modifiers::NONE || *modifiers == Modifiers::SHIFT
        )
    };
    let Some(back) = ui.input(|i| {
        i.events.iter().find(|e| is_tab(e)).map(|e| match e {
            Event::Key { modifiers, .. } => modifiers.shift,
            _ => false,
        })
    }) else {
        return;
    };
    if !caret_in_table(doc) {
        return;
    }
    let (line, column) = doc.buffer.caret_position();
    let text = doc.buffer.text();
    let Some(edit) = table_tab(&text, line, column, back) else {
        return;
    };
    let mut taken = false;
    ui.input_mut(|i| {
        i.events.retain(|e| {
            if !taken && is_tab(e) {
                taken = true;
                return false;
            }
            true
        })
    });
    let doc = &mut wb.docs[index];
    let caret = edit.text.chars().count();
    doc.buffer.replace_with_caret(edit.range, &edit.text, caret);
    doc.buffer.select(edit.select.start, edit.select.end);
    doc.view.scroll_to_caret = true;
}

/// The bar of the writing tools, above a Markdown document.
pub(crate) fn toolbar(wb: &mut Workbench, ui: &mut Ui, t: &Strings, colors: &Palette) {
    if !wb
        .active_document()
        .is_some_and(|d| d.language == Language::Markdown)
    {
        return;
    }
    if !wb.settings.editor.markdown_toolbar {
        return;
    }
    // The tools of a table, when the caret is in one.
    let in_table = wb.active_document().is_some_and(caret_in_table);
    let mut chosen = None;
    Frame::new()
        .fill(mix(colors.background, colors.surface, 0.5))
        .inner_margin(Margin::symmetric(12, 3))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let mut b = |ui: &mut Ui, text: RichText, c: CommandId| {
                    let r = ui
                        .add(
                            egui::Button::new(text)
                                .frame(false)
                                .min_size(egui::vec2(26.0, 22.0)),
                        )
                        .on_hover_text(t.command(c));
                    r.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, t.command(c))
                    });
                    if r.clicked() {
                        chosen = Some(c);
                    }
                };
                let s = |x: &str| RichText::new(x).size(13.0).color(colors.text);
                b(ui, s("B").strong(), CommandId::MarkdownBold);
                b(ui, s("I").italics(), CommandId::MarkdownItalic);
                b(ui, s("S").strikethrough(), CommandId::MarkdownStrikethrough);
                b(ui, s("</>").monospace(), CommandId::MarkdownCode);
                b(ui, s(crate::icons::LINK), CommandId::MarkdownLink);
                ui.separator();
                b(ui, s("H").strong(), CommandId::MarkdownHeading);
                b(ui, s("•"), CommandId::MarkdownBulletList);
                b(ui, s("1."), CommandId::MarkdownNumberedList);
                b(ui, s("[ ]").monospace(), CommandId::MarkdownTaskList);
                b(ui, s(">").monospace(), CommandId::MarkdownQuote);
                ui.separator();
                b(ui, s(crate::icons::TABLE), CommandId::MarkdownTable);
                b(
                    ui,
                    s(crate::icons::LIST_TREE),
                    CommandId::MarkdownTableOfContents,
                );
                // Last, so that nothing moves when they come and go.
                if in_table {
                    ui.separator();
                    let m = |x: &str| RichText::new(x).size(12.0).monospace().color(colors.text);
                    b(ui, m("+\u{2015}"), CommandId::MarkdownTableInsertRow);
                    b(ui, m("+\u{2502}"), CommandId::MarkdownTableInsertColumn);
                    b(
                        ui,
                        m("\u{2212}\u{2502}"),
                        CommandId::MarkdownTableDeleteColumn,
                    );
                    b(ui, m("\u{2261}"), CommandId::MarkdownTableAlignColumn);
                    b(
                        ui,
                        m("\u{2190}\u{2502}"),
                        CommandId::MarkdownTableMoveColumnLeft,
                    );
                    b(
                        ui,
                        m("\u{2502}\u{2192}"),
                        CommandId::MarkdownTableMoveColumnRight,
                    );
                    b(ui, m("\u{21C5}"), CommandId::MarkdownTableSortByColumn);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new(RichText::new(t.md_preview).size(12.0)).frame(false))
                        .clicked()
                    {
                        chosen = Some(CommandId::MarkdownPreview);
                    }
                });
            });
        });
    if let Some(c) = chosen {
        wb.queue.push(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(text: &str, e: &Edit) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut out: String = chars[..e.range.start].iter().collect();
        out.push_str(&e.text);
        out.extend(&chars[e.range.end..]);
        out
    }

    #[test]
    fn a_numbered_list_is_numbered_again() {
        let text = "Avant\n\n3. trois\n1. un\n   - puce\n   1. a\n   5. b\n7. sept\n\n   suite\n9. neuf\n\nApres\n1. autre";
        // From its first number, level by level; the caret stays at its word.
        let e = renumber_list(text, 3, 13..13).unwrap();
        assert_eq!(
            apply(text, &e),
            "Avant\n\n3. trois\n4. un\n   - puce\n   1. a\n   2. b\n5. sept\n\n   suite\n6. neuf\n\nApres\n1. autre"
        );
        assert_eq!(e.select, 13..13);
        // Two digits: the text after the number moves with it.
        let long: String = (1..=10).map(|_| "1. x\n").collect();
        let e = renumber_list(&long, 0, 48..48).unwrap();
        assert!(apply(&long, &e).ends_with("9. x\n10. x\n"));
        assert_eq!(e.select, 49..49);
        // Not in a numbered list.
        assert_eq!(renumber_list(text, 0, 0..0), None);
        assert_eq!(renumber_list("- a\n- b", 0, 0..0), None);
        assert_eq!(renumber_list("```\n3. a\n```", 1, 0..0), None);
    }

    #[test]
    fn footnotes_are_inserted_with_the_next_number() {
        // The reference after the word, the note at the end, after a blank line.
        let doc = "Nora Petit écrit.\n";
        let e = insert_footnote(doc, 10..10);
        let out = apply(doc, &e);
        assert_eq!(out, "Nora Petit[^1] écrit.\n\n[^1]: \n");
        assert_eq!(e.select, 29..29);
        // Under the notes already there, with the next number; the names
        // in a block of code do not count.
        let doc = "Un[^1] et deux[^note].\n\n```\n[^9]\n```\n\n[^1]: Premier.\n[^note]: Autre.";
        let e = insert_footnote(doc, 2..2);
        let out = apply(doc, &e);
        assert!(out.starts_with("Un[^2][^1] et"), "{out}");
        assert!(out.ends_with("[^note]: Autre.\n[^2]: "), "{out}");
        assert_eq!(e.select.end, out.chars().count());
        // After a selection, not in it.
        let e = insert_footnote("mot", 0..3);
        assert_eq!(apply("mot", &e), "mot[^1]\n\n[^1]: ");
    }

    #[test]
    fn titles_go_up_and_down_a_level() {
        let text = "# Un\ntexte\n## Deux\n```\n# code\n```\n### Trois";
        let all = 0..text.chars().count();
        let e = shift_headings(text, 0, 6, true, all.clone()).unwrap();
        assert_eq!(
            apply(text, &e),
            "## Un\ntexte\n### Deux\n```\n# code\n```\n#### Trois"
        );
        assert_eq!(
            shift_headings(text, 0, 6, false, all),
            Err(HeadingRefusal::Edge)
        );
        // The caret's title only; the caret stays in its word.
        let e = shift_headings(text, 2, 2, false, 15..15).unwrap();
        assert_eq!(
            apply(text, &e),
            "# Un\ntexte\n# Deux\n```\n# code\n```\n### Trois"
        );
        assert_eq!(e.select, 14..14);
        assert_eq!(
            shift_headings(text, 1, 1, true, 6..6),
            Err(HeadingRefusal::NoHeading)
        );
        assert_eq!(
            shift_headings(text, 4, 4, true, 0..0),
            Err(HeadingRefusal::NoHeading)
        );
        assert_eq!(
            shift_headings("###### Six", 0, 0, true, 0..0),
            Err(HeadingRefusal::Edge)
        );
    }

    #[test]
    fn tasks_are_ticked_and_unticked() {
        let text = "# Courses\n- [ ] pain\n- [x] lait\n  1. [ ] beurre\ntexte\n- [link](a)";
        assert_eq!(task_box("- [ ] pain"), Some((3, false)));
        assert_eq!(task_box("  1. [X] beurre"), Some((6, true)));
        assert_eq!(task_box("- [ ]"), Some((3, false)));
        assert_eq!(task_box("- [link](a)"), None);
        assert_eq!(task_box("[ ] pas une liste"), None);
        // One left undone: all of them ticked; the selection stays.
        let e = toggle_tasks(text, 1, 3, 5..7).unwrap();
        let out = format!(
            "{}{}{}",
            &text[..e.range.start],
            e.text,
            &text[e.range.end..]
        );
        assert_eq!(
            out,
            "# Courses\n- [x] pain\n- [x] lait\n  1. [x] beurre\ntexte\n- [link](a)"
        );
        assert_eq!(e.select, 5..7);
        // All done: all unticked; the other lines are left.
        let e = toggle_tasks(&out, 0, 5, 0..0).unwrap();
        let back = format!("{}{}{}", &out[..e.range.start], e.text, &out[e.range.end..]);
        assert_eq!(
            back,
            "# Courses\n- [ ] pain\n- [ ] lait\n  1. [ ] beurre\ntexte\n- [link](a)"
        );
        // No task: nothing.
        assert_eq!(toggle_tasks(text, 4, 5, 0..0), None);
    }

    /// Applies an edit and shows the selection with `[` `]` or the caret
    /// with `|`.
    fn run(text: &str, e: Edit) -> String {
        let mut chars: Vec<char> = text.chars().collect();
        chars.splice(e.range.clone(), e.text.chars());
        if e.select.is_empty() {
            chars.insert(e.select.start, '|');
        } else {
            chars.insert(e.select.end, ']');
            chars.insert(e.select.start, '[');
        }
        chars.into_iter().collect()
    }

    #[test]
    fn marks_go_on_and_come_off() {
        let t = "make it bold now";
        assert_eq!(run(t, wrap(t, 8..12, "**")), "make it **[bold]** now");
        // The word at the caret.
        assert_eq!(run(t, wrap(t, 9..9, "*")), "make it *[bold]* now");
        // Off again, selected inside or with the marks.
        let t = "make it **bold** now";
        assert_eq!(run(t, wrap(t, 10..14, "**")), "make it [bold] now");
        assert_eq!(run(t, wrap(t, 8..16, "**")), "make it [bold] now");
        // Italic is not half of bold.
        assert_eq!(run(t, wrap(t, 10..14, "*")), "make it ***[bold]*** now");
        // Nothing around the caret: the marks, the caret between.
        assert_eq!(run("a  b", wrap("a  b", 2..2, "`")), "a `|` b");
    }

    #[test]
    fn links_are_made_around_words_or_addresses() {
        let t = "see the docs";
        assert_eq!(run(t, link(t, 8..12)), "see the [docs](|)");
        let t = "at https://example.com";
        assert_eq!(run(t, link(t, 3..22)), "at [|](https://example.com)");
        assert_eq!(
            paste_link("the docs", "https://example.com/a "),
            Some("[the docs](https://example.com/a)".into())
        );
        assert_eq!(paste_link("the docs", "plain"), None);
        assert_eq!(paste_link("", "https://example.com"), None);
    }

    #[test]
    fn lines_become_lists_and_back() {
        let t = "milk\neggs\n\nbread";
        assert_eq!(
            run(t, prefix(t, 0..14, Prefix::Bullet)),
            "[- milk\n- eggs\n\n- bread]"
        );
        let t = "- milk\n- eggs";
        assert_eq!(run(t, prefix(t, 0..13, Prefix::Bullet)), "[milk\neggs]");
        assert_eq!(
            run(t, prefix(t, 0..13, Prefix::Numbered)),
            "[1. milk\n2. eggs]"
        );
        assert_eq!(
            run(t, prefix(t, 2..2, Prefix::Task)),
            "[- [ ] milk]\n- eggs"
        );
        let t = "a\nquote\nb";
        assert_eq!(run(t, prefix(t, 3..3, Prefix::Quote)), "a\n[> quote]\nb");
        // A selection that ends at the start of a line leaves it alone.
        let t = "a\nb\nc";
        assert_eq!(run(t, prefix(t, 0..4, Prefix::Bullet)), "[- a\n- b]\nc");
    }

    #[test]
    fn titles_go_up_a_level_then_away() {
        let t = "intro\ntext";
        assert_eq!(run(t, heading(t, 2..2)), "# intro|\ntext");
        let t = "## intro";
        assert_eq!(run(t, heading(t, 0..0)), "### intro|");
        let t = "###### intro";
        assert_eq!(run(t, heading(t, 0..0)), "intro|");
        let t = "#hashtag";
        assert_eq!(run(t, heading(t, 0..0)), "# #hashtag|");
    }

    #[test]
    fn a_table_is_laid_out_in_columns() {
        let t = "text\n|Name|Age|City|\n|:-|-:|:-:|\n|Nora Petit|7|Lyon|\n| Al | 42 |\nafter";
        let (first, last, rows) = table_at(t, 2).unwrap();
        assert_eq!((first, last), (1, 4));
        assert_eq!(
            rows,
            [
                "| Name       | Age | City |",
                "| :--------- | --: | :--: |",
                "| Nora Petit |   7 | Lyon |",
                "| Al         |  42 |      |",
            ]
        );
        assert!(table_at(t, 0).is_none());
        // Without the line under the head, not a table.
        assert!(table_at("| a |\n| b |", 0).is_none());
        // A bar written in a cell stays.
        let (_, _, rows) = table_at("| a \\| b | c |\n|-|-|", 0).unwrap();
        assert_eq!(rows[0], "| a \\| b | c   |");
    }

    #[test]
    fn rows_and_columns_are_added_and_taken_away() {
        let t = "Avant\n| Nom | Ville |\n|-|-:|\n| Nora Petit | Lyon |\nAprès";
        // A row under the caret's, the caret in its first cell.
        let e = change_table(t, 3, 4, TableChange::InsertRow, "Colonne").unwrap();
        assert_eq!(
            run(t, e),
            "Avant\n| Nom        | Ville |\n| ---------- | ----: |\n| Nora Petit |  Lyon |\n| |           |       |\nAprès"
        );
        // From the head, the row goes under the line under it.
        let e = change_table(t, 1, 2, TableChange::InsertRow, "Colonne").unwrap();
        assert!(run(t, e).contains("----: |\n| |           |       |\n| Nora"));
        // A column after the caret's, its title selected.
        let e = change_table(t, 3, 4, TableChange::InsertColumn, "Colonne").unwrap();
        assert_eq!(
            run(t, e),
            "Avant\n| Nom        | [Colonne] | Ville |\n| ---------- | ------- | ----: |\n| Nora Petit |         |  Lyon |\nAprès"
        );
        // The caret's column taken away, its alignment with it.
        let e = change_table(t, 3, 4, TableChange::DeleteColumn, "Colonne").unwrap();
        assert_eq!(run(t, e), "Avant\n| Ville |\n| ----: |\n|  |Lyon |\nAprès");
        let one = "| Ville |\n| --- |";
        assert_eq!(
            change_table(one, 0, 3, TableChange::DeleteColumn, "C").unwrap_err(),
            TableRefusal::LastColumn
        );
        assert_eq!(
            change_table(t, 0, 0, TableChange::InsertRow, "C").unwrap_err(),
            TableRefusal::NoTable
        );
        // The column of the caret aligned in turn, then moved.
        let e = change_table(t, 3, 4, TableChange::AlignColumn, "C").unwrap();
        assert!(run(t, e).contains("| :--------- | ----: |"));
        let right = "| a | b |\n| -: | - |";
        let e = change_table(right, 0, 2, TableChange::AlignColumn, "C").unwrap();
        assert!(run(right, e).ends_with("| --- | --- |"));
        let e = change_table(t, 3, 4, TableChange::MoveColumnRight, "C").unwrap();
        assert_eq!(
            run(t, e),
            "Avant\n| Ville | Nom        |\n| ----: | ---------- |\n|  Lyon | |Nora Petit |\nAprès"
        );
        assert_eq!(
            change_table(t, 3, 4, TableChange::MoveColumnLeft, "C").unwrap_err(),
            TableRefusal::Edge
        );
        // The rows sorted by a column, numbers by their value, the head
        // kept; a second time, the other way.
        let prices = "| Article | Prix |\n|-|-:|\n| Pain | 12 |\n| Lait | 9 |\n| Beurre | 120 |";
        let e = change_table(prices, 0, 12, TableChange::SortByColumn, "C").unwrap();
        assert!(
            run(prices, e.clone())
                .ends_with("| Lait    |    9 |\n| Pain    |   12 |\n| Beurre  |  120 |")
        );
        let mut chars: Vec<char> = prices.chars().collect();
        chars.splice(e.range.clone(), e.text.chars());
        let asc: String = chars.into_iter().collect();
        let e = change_table(&asc, 0, 12, TableChange::SortByColumn, "C").unwrap();
        assert!(
            run(&asc, e).ends_with("| Beurre  |  120 |\n| Pain    |   12 |\n| Lait    |    9 |")
        );
        // A bar written in a cell is no bar between cells.
        assert_eq!(cell_of("| a \\| b | c |", 9), 0);
        assert_eq!(cell_of("| a \\| b | c |", 11), 1);
    }

    #[test]
    fn tab_goes_from_cell_to_cell() {
        let t = "| Nom | Ville |\n|-|-|\n| Nora Petit | Lyon |";
        // To the next cell, its text selected, the table laid out.
        let e = table_tab(t, 2, 3, false).unwrap();
        assert_eq!(
            run(t, e),
            "| Nom        | Ville |\n| ---------- | ----- |\n| Nora Petit | [Lyon]  |"
        );
        // From the end of the head to the first cell under it.
        let e = table_tab(t, 0, 10, false).unwrap();
        assert!(run(t, e).ends_with("| [Nora Petit] | Lyon  |"));
        // After the last cell, a new row.
        let e = table_tab(t, 2, 16, false).unwrap();
        assert!(run(t, e).ends_with("| Nora Petit | Lyon  |\n| |           |       |"));
        // Back: the cell before, the last of the row above.
        let e = table_tab(t, 2, 3, true).unwrap();
        assert!(run(t, e).starts_with("| Nom        | [Ville] |"));
        let e = table_tab(t, 0, 3, true).unwrap();
        assert!(run(t, e).starts_with("| [Nom]        |"));
        assert!(table_tab("text", 0, 0, false).is_none());
    }

    #[test]
    fn the_table_of_contents_links_the_titles() {
        let t = "# Guide\n\n## Install it\n\n```\n# not a title\n```\n\n### On Linux\n\n## Use [the CLI](cli.md)\n\n## Install it\n";
        assert_eq!(
            toc(t),
            "<!-- toc -->\n\n- [Install it](#install-it)\n  - [On Linux](#on-linux)\n- [Use the CLI](#use-the-cli)\n- [Install it](#install-it-1)\n\n<!-- /toc -->"
        );
        // Put at the caret, then updated in place.
        let e = toc_edit(t, 9);
        let once = {
            let mut c: Vec<char> = t.chars().collect();
            c.splice(e.range, e.text.chars());
            c.into_iter().collect::<String>()
        };
        assert!(once.starts_with("# Guide\n\n<!-- toc -->"));
        let again = format!("{once}\n## More\n");
        let e = toc_edit(&again, 0);
        assert!(e.text.contains("- [More](#more)"));
        assert_eq!(e.text.matches("<!-- toc -->").count(), 1);
        assert_eq!(slug("Ça marche, vraiment ?"), "ça-marche-vraiment-");
    }
}
