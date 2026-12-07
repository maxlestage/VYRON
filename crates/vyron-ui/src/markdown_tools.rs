//! Writing Markdown: bold, italic, code and struck text put on or taken
//! off, links, titles, lists, quotes, tables laid out in columns and a
//! table of contents kept up to date. A bar of buttons above a `.md`
//! file, and the same as commands.

use crate::look::{Palette, mix};
use crate::workbench::Workbench;
use egui::{Frame, Margin, RichText, Ui};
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

/// Lays the table around line `at` out in columns, as `(first, last,
/// lines)`; none when the line is not in a table.
pub fn table_at(text: &str, at: usize) -> Option<(usize, usize, Vec<String>)> {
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
    let delimiter = rows
        .get(1)
        .and_then(|r| r.iter().map(|c| align_of(c)).collect::<Option<Vec<_>>>())?;
    let columns = rows
        .iter()
        .map(Vec::len)
        .max()
        .unwrap_or(0)
        .max(delimiter.len());
    let width = |s: &str| s.chars().count();
    let mut widths = vec![3; columns];
    for (k, row) in rows.iter().enumerate() {
        if k == 1 {
            continue;
        }
        for (c, cell) in row.iter().enumerate() {
            widths[c] = widths[c].max(width(cell));
        }
    }
    let indent: String = lines[first]
        .chars()
        .take_while(|c| c.is_whitespace())
        .collect();
    let out = rows
        .iter()
        .enumerate()
        .map(|(k, row)| {
            let parts: Vec<String> = (0..columns)
                .map(|c| {
                    let w = widths[c];
                    let a = delimiter.get(c).copied().unwrap_or(Align::None);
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
                            format!("{}{cell}{}", " ".repeat(pad / 2), " ".repeat(pad - pad / 2))
                        }
                        _ => format!("{cell}{}", " ".repeat(pad)),
                    }
                })
                .collect();
            format!("{indent}| {} |", parts.join(" | "))
        })
        .collect();
    Some((first, last, out))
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
            CommandId::MarkdownTableOfContents => toc_edit(&text, s.head),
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
