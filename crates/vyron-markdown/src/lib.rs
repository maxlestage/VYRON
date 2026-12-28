//! The preview of Markdown: a document laid out as it will read, beside
//! its text.
//!
//! The text is read by `pulldown-cmark` (CommonMark, with the tables, the
//! struck text, the task lists and the notes of GitHub), turned into
//! [`Block`]s once per version, then drawn at every frame.

use vyron_filesystem::{DocumentId, TextVersion};
mod html;
pub mod picture;

use egui::text::LayoutJob;
use egui::{
    Align, CursorIcon, FontId, Frame, Margin, Rect, Role, ScrollArea, Sense, Stroke, TextFormat,
    Ui, WidgetInfo, pos2, vec2,
};
use pulldown_cmark::{BlockQuoteKind, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::Strings;
use vyron_highlight as highlight;
use vyron_panel::look::{Palette, mix, strong};

/// How a piece of text looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// In bold.
    pub bold: bool,
    /// In italics.
    pub italic: bool,
    /// Code, in the font of the code.
    pub code: bool,
    /// Struck through.
    pub strike: bool,
    /// The number of a footnote, small and raised.
    pub note: bool,
}

/// A piece of text in one style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// The text.
    pub text: String,
    /// How it looks.
    pub style: Style,
    /// Where it leads, if it is a link.
    pub link: Option<String>,
}

/// Text in several styles.
pub type Text = Vec<Run>;

/// The notes of GitHub: a quote that starts with `[!NOTE]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Callout {
    /// `[!NOTE]`
    Note,
    /// `[!TIP]`
    Tip,
    /// `[!IMPORTANT]`
    Important,
    /// `[!WARNING]`
    Warning,
    /// `[!CAUTION]`
    Caution,
}

/// An item of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// For a task: whether it is done.
    pub check: Option<bool>,
    /// The line of the text where it starts, from 0.
    pub line: usize,
    /// What it holds.
    pub blocks: Vec<Block>,
}

/// A footnote, shown at the bottom of the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// Its number, in the order of the references.
    pub number: usize,
    /// Its name in the text: `[^name]`.
    pub label: String,
    /// The line of the text where it is written, from 0.
    pub line: usize,
    /// The line of its first reference, if it has one.
    pub back: Option<usize>,
    /// What it holds.
    pub blocks: Vec<Block>,
}

/// How a column of a table is aligned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    /// To the left, or as it comes.
    Left,
    /// In the middle.
    Center,
    /// To the right.
    Right,
}

/// A block of the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// A title, from 1 to 6.
    Heading {
        /// Its level.
        level: u8,
        /// Its text.
        text: Text,
    },
    /// A paragraph.
    Paragraph(Text),
    /// A block of code.
    Code {
        /// The language given after the fence.
        language: String,
        /// The code.
        text: String,
    },
    /// A quote, or a note.
    Quote {
        /// The kind of note, if it is one.
        callout: Option<Callout>,
        /// What it holds.
        blocks: Vec<Block>,
    },
    /// A list.
    List {
        /// The first number, if the list is numbered.
        start: Option<u64>,
        /// Its items.
        items: Vec<Item>,
    },
    /// A paragraph that is only a picture.
    Image {
        /// Where it is: a path from the document, or an address.
        url: String,
        /// Its text, for those who cannot see it.
        alt: String,
        /// Where it leads, when it is in a link.
        link: Option<String>,
    },
    /// A line across.
    Rule,
    /// A table.
    Table {
        /// How each column is aligned.
        columns: Vec<Column>,
        /// The cells of the head.
        head: Vec<Text>,
        /// The rows of cells.
        rows: Vec<Vec<Text>>,
    },
    /// The footnotes, at the bottom.
    Notes(Vec<Note>),
}

/// A block of the top, with the line of the text where it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    /// The line where it starts, from 0.
    pub line: usize,
    /// The block.
    pub block: Block,
}

/// What is open while reading.
enum Open {
    Quote(Option<Callout>, Vec<Block>),
    List(Option<u64>, Vec<Item>),
    Item(Option<bool>, Vec<Block>, usize),
    Note(String, Vec<Block>, usize),
    Table {
        columns: Vec<Column>,
        head: Vec<Text>,
        rows: Vec<Vec<Text>>,
        row: Vec<Text>,
    },
}

/// The most quotes and lists shown one in another; deeper, what they hold is
/// shown at the last one. Each takes some of the stack: a line of a thousand
/// `>` would stop VYRON.
const MOST_DEEP: usize = 24;

/// Reads a document.
struct Reader {
    out: Vec<Placed>,
    open: Vec<Open>,
    text: Text,
    bold: usize,
    italic: usize,
    strike: usize,
    links: Vec<String>,
    code: Option<(String, String)>,
    heading: Option<u8>,
    /// The line where the block of the top being read started.
    line: usize,
    /// The line where the last block opened, at any depth.
    at: usize,
    depth: usize,
    /// The pictures of the paragraph being read, each with where it leads.
    images: Vec<(String, Option<String>)>,
    /// How many pictures are open: the text is what they show.
    pictured: usize,
    /// Whether the paragraph being read has something beside its pictures.
    beside: bool,
    /// The quotes and lists open too deep to be shown.
    over: usize,
    /// The tags of HTML open in the paragraph, with where they lead.
    tags: Vec<(String, Option<String>)>,
    /// The footnotes written: name, line, blocks.
    notes: Vec<(String, usize, Vec<Block>)>,
    /// The footnotes referred to, by name: number, line of the first reference.
    refs: HashMap<String, (usize, usize)>,
}

impl Reader {
    fn style(&self) -> Style {
        let tag = |does| self.tags.iter().any(|(t, _)| html::does(t) == Some(does));
        Style {
            bold: self.bold > 0 || tag(html::Does::Bold),
            italic: self.italic > 0 || tag(html::Does::Italic),
            code: tag(html::Does::Code),
            strike: self.strike > 0 || tag(html::Does::Strike),
            note: false,
        }
    }

    /// Where what is being read leads.
    fn link(&self) -> Option<String> {
        self.links
            .last()
            .or_else(|| self.tags.iter().rev().find_map(|(_, to)| to.as_ref()))
            .cloned()
    }

    fn run(&mut self, text: &str, style: Style) {
        let link = self.link();
        self.beside |= self.pictured == 0 && !text.trim().is_empty();
        match self.text.last_mut() {
            Some(last) if last.style == style && last.link == link => last.text.push_str(text),
            _ => self.text.push(Run {
                text: text.to_owned(),
                style,
                link,
            }),
        }
    }

    fn put(&mut self, block: Block) {
        match self.open.last_mut() {
            Some(Open::Quote(_, blocks))
            | Some(Open::Item(_, blocks, _))
            | Some(Open::Note(_, blocks, _)) => blocks.push(block),
            Some(Open::List(..)) | Some(Open::Table { .. }) => {}
            None => self.out.push(Placed {
                line: self.line,
                block,
            }),
        }
    }

    /// Text left loose (the items of a tight list) becomes a paragraph; a
    /// picture and nothing else, the picture itself.
    fn flush(&mut self) {
        if self.code.is_some() || self.heading.is_some() {
            return;
        }
        let text = std::mem::take(&mut self.text);
        let images = std::mem::take(&mut self.images);
        let beside = std::mem::take(&mut self.beside);
        self.tags.clear();
        match <[_; 1]>::try_from(images) {
            Ok([(url, link)]) if !beside => {
                let alt = plain(&text)
                    .trim()
                    .trim_start_matches('🖼')
                    .trim()
                    .to_owned();
                self.put(Block::Image { url, alt, link });
            }
            _ if plain(&text).trim().is_empty() => {}
            _ => self.put(Block::Paragraph(with_addresses(text))),
        }
    }

    /// The mark of a picture, before what it shows.
    fn picture(&mut self, url: String) {
        let link = self.link();
        // A picture alone leads to itself, one in a link where the link does.
        self.links.push(link.clone().unwrap_or_else(|| url.clone()));
        self.images.push((url, link));
        self.pictured += 1;
        let style = Style {
            italic: true,
            ..self.style()
        };
        self.run("🖼 ", style);
    }

    fn picture_read(&mut self) {
        self.links.pop();
        self.pictured = self.pictured.saturating_sub(1);
    }

    /// Ends a title.
    fn title(&mut self) {
        let level = self.heading.take().unwrap_or(1);
        let text = with_addresses(std::mem::take(&mut self.text));
        self.images.clear();
        self.beside = false;
        self.tags.clear();
        self.put(Block::Heading { level, text });
    }

    /// Whether a quote or a list that opens is too deep to be one.
    fn too_deep(&mut self) -> bool {
        // An item is always in its list.
        let deep = self.over > 0
            || self.open.len() >= MOST_DEEP && !matches!(self.open.last(), Some(Open::List(..)));
        if deep {
            self.flush();
            self.over += 1;
        }
        deep
    }

    /// HTML in the middle of a text. A tag that is not known stays as it is
    /// written: `Vec<String>` is more often a type than a tag.
    fn inline_html(&mut self, written: &str) {
        match html::read(written) {
            Some(pieces) => {
                for piece in pieces {
                    self.piece(piece, false);
                }
            }
            None => self.run(written, self.style()),
        }
    }

    /// A block of HTML; as code when it holds a tag that is not known.
    fn block_html(&mut self, written: &str) {
        let Some(pieces) = html::read(written) else {
            let text = written.trim_end().to_owned();
            self.put(Block::Code {
                language: "html".to_owned(),
                text,
            });
            return;
        };
        for piece in pieces {
            self.piece(piece, true);
        }
        if self.heading.is_some() {
            self.title();
        }
        self.flush();
    }

    /// A piece of HTML; in a `block`, some of them make blocks.
    fn piece(&mut self, piece: html::Piece, block: bool) {
        use html::{Does, Piece};
        match piece {
            Piece::Text(text) => {
                // The spaces and the lines are those of the code.
                let mut words = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if text.starts_with(char::is_whitespace) && !self.text.is_empty() {
                    words.insert(0, ' ');
                }
                if text.ends_with(char::is_whitespace) && !words.ends_with(' ') {
                    words.push(' ');
                }
                if !words.trim().is_empty() || !self.text.is_empty() {
                    self.run(&words, self.style());
                }
            }
            Piece::Open(tag, attributes) => match html::does(&tag) {
                Some(Does::Break) => self.run("\n", self.style()),
                Some(Does::Picture) => {
                    let url = html::value(&attributes, "src").unwrap_or_default();
                    if !url.is_empty() {
                        self.picture(url.to_owned());
                        let alt = html::value(&attributes, "alt").unwrap_or_default();
                        self.run(alt, self.style());
                        self.picture_read();
                    }
                }
                Some(Does::Rule) if block => {
                    self.flush();
                    self.put(Block::Rule);
                }
                Some(Does::Block) if block => self.flush(),
                Some(Does::Title(level)) if block => {
                    self.flush();
                    self.heading = Some(level);
                }
                Some(Does::Block | Does::Title(_) | Does::Rule | Does::Nothing) | None => {}
                Some(_) => {
                    let to = html::value(&attributes, "href").map(str::to_owned);
                    self.tags.push((tag, to));
                }
            },
            Piece::Close(tag) => {
                match html::does(&tag) {
                    Some(Does::Title(_)) if block && self.heading.is_some() => self.title(),
                    Some(Does::Block) if block => self.flush(),
                    _ => {}
                }
                if let Some(at) = self.tags.iter().rposition(|(t, _)| *t == tag) {
                    self.tags.remove(at);
                }
                // What a `<details>` holds comes under its title.
                if block && tag == "summary" {
                    self.flush();
                }
            }
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Paragraph => self.flush(),
            Tag::Heading { level, .. } => {
                self.flush();
                self.heading = Some(level as u8);
            }
            Tag::BlockQuote(_) | Tag::List(_) | Tag::Item | Tag::FootnoteDefinition(_)
                if self.too_deep() => {}
            Tag::BlockQuote(kind) => {
                self.flush();
                let callout = kind.map(|k| match k {
                    BlockQuoteKind::Note => Callout::Note,
                    BlockQuoteKind::Tip => Callout::Tip,
                    BlockQuoteKind::Important => Callout::Important,
                    BlockQuoteKind::Warning => Callout::Warning,
                    BlockQuoteKind::Caution => Callout::Caution,
                });
                self.open.push(Open::Quote(callout, Vec::new()));
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                let language = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split_whitespace().next().unwrap_or("").to_owned()
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((language, String::new()));
            }
            Tag::HtmlBlock => {
                self.flush();
                self.code = Some((String::new(), String::new()));
            }
            Tag::List(start) => {
                self.flush();
                self.open.push(Open::List(start, Vec::new()));
            }
            Tag::Item => self.open.push(Open::Item(None, Vec::new(), self.at)),
            Tag::FootnoteDefinition(label) => {
                self.flush();
                self.open
                    .push(Open::Note(label.to_lowercase(), Vec::new(), self.at));
            }
            Tag::Table(aligns) => {
                self.flush();
                let columns = aligns
                    .into_iter()
                    .map(|a| match a {
                        pulldown_cmark::Alignment::Center => Column::Center,
                        pulldown_cmark::Alignment::Right => Column::Right,
                        _ => Column::Left,
                    })
                    .collect();
                self.open.push(Open::Table {
                    columns,
                    head: Vec::new(),
                    rows: Vec::new(),
                    row: Vec::new(),
                });
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(Open::Table { row, .. }) = self.open.last_mut() {
                    row.clear();
                }
            }
            Tag::TableCell => self.text.clear(),
            Tag::Emphasis => self.italic += 1,
            Tag::Strong => self.bold += 1,
            Tag::Strikethrough => self.strike += 1,
            Tag::Link { dest_url, .. } => self.links.push(dest_url.into_string()),
            Tag::Image { dest_url, .. } => {
                self.picture(dest_url.into_string());
                self.italic += 1;
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.flush(),
            TagEnd::Heading(_) => self.title(),
            TagEnd::BlockQuote(_) | TagEnd::List(_) | TagEnd::Item | TagEnd::FootnoteDefinition
                if self.over > 0 =>
            {
                self.flush();
                self.over -= 1;
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                if let Some(Open::Quote(callout, blocks)) = self.open.pop() {
                    self.put(Block::Quote { callout, blocks });
                }
            }
            TagEnd::HtmlBlock => {
                if let Some((_, text)) = self.code.take() {
                    self.block_html(&text);
                }
            }
            TagEnd::CodeBlock => {
                if let Some((language, mut text)) = self.code.take() {
                    if text.ends_with('\n') {
                        text.pop();
                    }
                    self.put(Block::Code { language, text });
                }
            }
            TagEnd::List(_) => {
                self.flush();
                if let Some(Open::List(start, items)) = self.open.pop() {
                    self.put(Block::List { start, items });
                }
            }
            TagEnd::Item => {
                self.flush();
                if let Some(Open::Item(check, blocks, line)) = self.open.pop()
                    && let Some(Open::List(_, items)) = self.open.last_mut()
                {
                    items.push(Item {
                        check,
                        blocks,
                        line,
                    });
                }
            }
            TagEnd::FootnoteDefinition => {
                self.flush();
                if let Some(Open::Note(label, blocks, line)) = self.open.pop() {
                    self.notes.push((label, line, blocks));
                }
            }
            TagEnd::TableCell => {
                let cell = with_addresses(std::mem::take(&mut self.text));
                self.images.clear();
                self.beside = false;
                self.tags.clear();
                if let Some(Open::Table { row, .. }) = self.open.last_mut() {
                    row.push(cell);
                }
            }
            TagEnd::TableHead => {
                if let Some(Open::Table { head, row, .. }) = self.open.last_mut() {
                    *head = std::mem::take(row);
                }
            }
            TagEnd::TableRow => {
                if let Some(Open::Table { rows, row, .. }) = self.open.last_mut() {
                    rows.push(std::mem::take(row));
                }
            }
            TagEnd::Table => {
                if let Some(Open::Table {
                    columns,
                    head,
                    rows,
                    ..
                }) = self.open.pop()
                {
                    self.put(Block::Table {
                        columns,
                        head,
                        rows,
                    });
                }
            }
            TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.strike = self.strike.saturating_sub(1),
            TagEnd::Link => {
                self.links.pop();
            }
            TagEnd::Image => {
                self.picture_read();
                self.italic = self.italic.saturating_sub(1);
            }
            _ => {}
        }
    }
}

/// Whether a tag makes a block, which counts for the depth of the blocks.
fn is_block(tag: &Tag) -> bool {
    matches!(
        tag,
        Tag::Paragraph
            | Tag::Heading { .. }
            | Tag::BlockQuote(_)
            | Tag::CodeBlock(_)
            | Tag::HtmlBlock
            | Tag::List(_)
            | Tag::Item
            | Tag::Table(_)
            | Tag::FootnoteDefinition(_)
    )
}

fn ends_block(tag: &TagEnd) -> bool {
    matches!(
        tag,
        TagEnd::Paragraph
            | TagEnd::Heading(_)
            | TagEnd::BlockQuote(_)
            | TagEnd::CodeBlock
            | TagEnd::HtmlBlock
            | TagEnd::List(_)
            | TagEnd::Item
            | TagEnd::Table
            | TagEnd::FootnoteDefinition
    )
}

/// Makes links of the web addresses written as they are, as GitHub does.
fn with_addresses(text: Text) -> Text {
    let mut out = Text::new();
    for run in text {
        let found = if run.link.is_some() || run.style.code {
            Vec::new()
        } else {
            vyron_core::links::addresses(&run.text)
        };
        let mut at = 0;
        let mut push = |range: Range<usize>, link: Option<String>| {
            if !range.is_empty() {
                out.push(Run {
                    text: run.text[range].to_owned(),
                    style: run.style,
                    link,
                });
            }
        };
        for address in found {
            push(at..address.start, None);
            at = address.end;
            let to = run.text[address.clone()].to_owned();
            push(address, Some(to));
        }
        push(at..run.text.len(), run.link.clone());
    }
    out
}

/// The facts written at the top of a document, between two lines of `---`
/// (or `+++`): their language, their text, and where the document goes on.
fn front_matter(source: &str) -> Option<(&'static str, &str, usize)> {
    let mut lines = source.split_inclusive('\n');
    let first = lines.next()?;
    let (mark, language) = match first.trim_end() {
        "---" => ("---", "yaml"),
        "+++" => ("+++", "toml"),
        _ => return None,
    };
    let mut end = first.len();
    for (n, line) in lines.enumerate() {
        let written = line.trim_end();
        if written == mark || (mark == "---" && written == "...") {
            // Two lines across are not facts, nor is a text between them.
            let held = &source[first.len()..end];
            let facts = held.lines().next().is_some_and(|l| {
                let name = l.split([':', '=']).next().unwrap_or_default();
                name.len() < l.len() && !name.trim().contains(char::is_whitespace)
            });
            return (n > 0 && facts).then(|| (language, held.trim_end(), end + line.len()));
        }
        end += line.len();
    }
    None
}

/// Reads Markdown into blocks.
pub fn parse(source: &str) -> Vec<Placed> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM;
    // The start of each line, to find the line of a block.
    let starts: Vec<usize> = std::iter::once(0)
        .chain(source.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let line_of = |offset: usize| starts.partition_point(|&s| s <= offset).saturating_sub(1);
    let mut r = Reader {
        out: Vec::new(),
        open: Vec::new(),
        text: Vec::new(),
        bold: 0,
        italic: 0,
        strike: 0,
        links: Vec::new(),
        code: None,
        heading: None,
        line: 0,
        at: 0,
        depth: 0,
        images: Vec::new(),
        pictured: 0,
        beside: false,
        over: 0,
        tags: Vec::new(),
        notes: Vec::new(),
        refs: HashMap::new(),
    };
    let mut from = 0;
    if let Some((language, text, end)) = front_matter(source) {
        from = end;
        r.put(Block::Code {
            language: language.to_owned(),
            text: text.to_owned(),
        });
    }
    for (event, range) in Parser::new_ext(&source[from..], options).into_offset_iter() {
        let range = range.start + from..range.end + from;
        match event {
            Event::Start(tag) => {
                r.at = line_of(range.start);
                if is_block(&tag) {
                    if r.depth == 0 {
                        r.line = line_of(range.start);
                    }
                    r.depth += 1;
                }
                r.start(tag);
            }
            Event::End(tag) => {
                let block = ends_block(&tag);
                r.end(tag);
                if block {
                    r.depth = r.depth.saturating_sub(1);
                }
            }
            Event::Text(text) => match &mut r.code {
                Some((_, code)) => code.push_str(&text),
                None => r.run(&text, r.style()),
            },
            Event::Html(html) => match &mut r.code {
                Some((_, code)) => code.push_str(&html),
                None => r.run(&html, r.style()),
            },
            Event::Code(code) | Event::InlineMath(code) | Event::DisplayMath(code) => {
                let style = Style {
                    code: true,
                    ..r.style()
                };
                r.run(&code, style);
            }
            Event::InlineHtml(html) => r.inline_html(&html),
            Event::SoftBreak => r.run(" ", r.style()),
            Event::HardBreak => r.run("\n", r.style()),
            Event::Rule => {
                if r.depth == 0 {
                    r.line = line_of(range.start);
                }
                r.flush();
                r.put(Block::Rule);
            }
            Event::TaskListMarker(done) => {
                if r.over == 0
                    && let Some(Open::Item(check, _, _)) = r.open.last_mut()
                {
                    *check = Some(done);
                }
            }
            Event::FootnoteReference(name) => {
                // Numbered in the order they are first referred to.
                let label = name.to_lowercase();
                let next = r.refs.len() + 1;
                let line = line_of(range.start);
                let (number, _) = *r.refs.entry(label.clone()).or_insert((next, line));
                let style = Style {
                    note: true,
                    ..r.style()
                };
                r.links.push(format!("#^{label}"));
                r.run(&number.to_string(), style);
                r.links.pop();
            }
        }
    }
    r.flush();
    // The footnotes, at the bottom: those referred to in their order, then
    // the others as they were written.
    let mut notes: Vec<Note> = std::mem::take(&mut r.notes)
        .into_iter()
        .map(|(label, line, blocks)| {
            let (number, back) = match r.refs.get(&label) {
                Some(&(n, at)) => (n, Some(at)),
                None => (usize::MAX, None),
            };
            Note {
                number,
                label,
                line,
                back,
                blocks,
            }
        })
        .collect();
    notes.sort_by_key(|n| n.number);
    let referred = notes.iter().filter(|n| n.back.is_some()).count();
    for (i, note) in notes.iter_mut().enumerate().skip(referred) {
        note.number = i + 1;
    }
    if !notes.is_empty() {
        let last = r.out.last().map_or(0, |p| p.line);
        let line = notes.iter().map(|n| n.line).min().unwrap_or(0).max(last);
        r.out.push(Placed {
            line,
            block: Block::Notes(notes),
        });
    }
    r.out
}

/// The anchor of a title, as GitHub makes it: `## Hello, world` → `hello-world`.
pub fn slug(text: &Text) -> String {
    let mut out = String::new();
    for run in text {
        for c in run.text.chars() {
            if c.is_alphanumeric() || c == '_' || c == '-' {
                out.extend(c.to_lowercase());
            } else if c == ' ' {
                out.push('-');
            }
        }
    }
    out
}

/// A title a link may lead to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Title {
    /// Its anchor, as GitHub makes it: `-1`, `-2` after a repeated one.
    pub anchor: String,
    /// Its text.
    pub text: String,
    /// The block of the top that holds it.
    pub block: usize,
}

/// The titles of a document, in their order, those of its quotes and lists
/// with them.
pub fn titles(blocks: &[Placed]) -> Vec<Title> {
    fn walk(b: &Block, block: usize, seen: &mut HashMap<String, usize>, out: &mut Vec<Title>) {
        match b {
            Block::Heading { text, .. } => {
                let base = slug(text);
                let n = seen.entry(base.clone()).or_insert(0);
                let anchor = if *n == 0 { base } else { format!("{base}-{n}") };
                *n += 1;
                out.push(Title {
                    anchor,
                    text: plain(text),
                    block,
                });
            }
            Block::Quote { blocks, .. } => {
                for b in blocks {
                    walk(b, block, seen, out);
                }
            }
            Block::List { items, .. } => {
                for b in items.iter().flat_map(|i| &i.blocks) {
                    walk(b, block, seen, out);
                }
            }
            _ => {}
        }
    }
    let mut seen = HashMap::new();
    let mut out = Vec::new();
    for (i, placed) in blocks.iter().enumerate() {
        walk(&placed.block, i, &mut seen, &mut out);
    }
    out
}

/// The text without its styles.
pub fn plain(text: &Text) -> String {
    text.iter().map(|r| r.text.as_str()).collect()
}

// ── The preview, on screen ─────────────────────────────────────────────

/// The preview of a document, kept from one frame to the next.
#[derive(Default)]
pub struct Preview {
    /// Whether the preview is shown beside the Markdown files.
    pub open: bool,
    /// The blocks, of a document at a version.
    read: Option<(DocumentId, TextVersion, Arc<Vec<Placed>>)>,
    /// The line of the caret the preview last followed, in which document.
    followed: Option<(DocumentId, usize)>,
    /// A block of the top to bring into view.
    reveal: Option<usize>,
    /// The pictures of the document, read from the disk.
    images: RefCell<Pictures>,
    /// The height of each block when it was last drawn, for blocks read at
    /// once (their address) and a width: a block out of view only takes its
    /// place.
    heights: (usize, u32, Vec<f32>),
}

/// The pictures of the preview: each read once, again when its file changes.
#[derive(Default)]
struct Pictures {
    /// The folder of the document: the paths of its pictures start there.
    base: Option<PathBuf>,
    /// Each picture, with the time its file was changed; none if it could
    /// not be read.
    loaded: HashMap<PathBuf, (Option<std::time::SystemTime>, Option<egui::TextureHandle>)>,
}

/// The file of a picture of a document, if it is one on the disk.
pub fn picture_path(base: &Path, url: &str) -> Option<PathBuf> {
    if url.contains("://") || url.starts_with("data:") || url.is_empty() {
        return None;
    }
    let url = url.trim_start_matches('<').trim_end_matches('>');
    let url = url.split(['?', '#']).next().unwrap_or(url);
    let url = vyron_core::links::decoded(url);
    // The page of someone else would make Windows say who is reading it.
    if vyron_core::paths::on_network(&url) {
        return None;
    }
    let path = Path::new(&url);
    Some(if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    })
}

impl Pictures {
    /// The texture of a picture of the document, read if it was not yet.
    fn get(&mut self, ctx: &egui::Context, url: &str) -> Option<egui::TextureHandle> {
        let path = picture_path(self.base.as_deref()?, url)?;
        let changed = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some((when, texture)) = self.loaded.get(&path)
            && *when == changed
        {
            return texture.clone();
        }
        let largest = ctx.input(|i| i.max_texture_side).max(1024);
        // Why it cannot be read is not shown here, in any language.
        let read = crate::picture::decode(&path, largest, &vyron_core::i18n::EN);
        let texture = read.ok().map(|d| {
            ctx.load_texture(
                format!("vyron-preview-{}", path.display()),
                d.texture_image(),
                egui::TextureOptions::LINEAR,
            )
        });
        self.loaded.insert(path, (changed, texture.clone()));
        texture
    }
}

/// What a click in the preview asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// To follow a link.
    Link(String),
    /// To put the caret at this line of the text.
    Line(usize),
    /// To tick or untick the task of this line of the text.
    Task(usize),
}

impl Preview {
    /// The blocks of a document, read again only when it has changed.
    pub fn blocks(
        &mut self,
        doc: DocumentId,
        version: TextVersion,
        text: impl FnOnce() -> String,
    ) -> Arc<Vec<Placed>> {
        match &self.read {
            Some((d, v, blocks)) if *d == doc && *v == version => blocks.clone(),
            _ => {
                let blocks = Arc::new(parse(&text()));
                self.read = Some((doc, version, blocks.clone()));
                blocks
            }
        }
    }

    /// Brings into view the block of the top where the caret is, when the
    /// caret has moved to another line.
    pub fn follow(&mut self, doc: DocumentId, line: usize, blocks: &[Placed]) {
        if self.followed == Some((doc, line)) {
            return;
        }
        self.followed = Some((doc, line));
        self.reveal = Some(blocks.partition_point(|b| b.line <= line).saturating_sub(1));
    }

    /// Brings a title into view, from its anchor, or the footnotes from
    /// `^name`; whether there was one.
    pub fn go_to_anchor(&mut self, anchor: &str, blocks: &[Placed]) -> bool {
        let anchor = &vyron_core::links::decoded(anchor);
        let found = match anchor.strip_prefix('^') {
            Some(label) => blocks.iter().position(
                |b| matches!(&b.block, Block::Notes(notes) if notes.iter().any(|n| n.label == label)),
            ),
            None => {
                let titles = titles(blocks);
                let of = |a: &str| titles.iter().find(|t| t.anchor == a).map(|t| t.block);
                of(anchor).or_else(|| of(&anchor.to_lowercase()))
            }
        };
        self.reveal = found.or(self.reveal);
        found.is_some()
    }
}

/// The size of the text of the preview.
const BODY: f32 = 14.5;

/// The colors of the preview.
struct Look<'a> {
    colors: &'a Palette,
    t: &'static Strings,
    /// The pictures, when the document has a folder.
    pictures: Option<&'a RefCell<Pictures>>,
    /// Whether a click on the box of a task ticks it in the text.
    tasks: bool,
}

/// Shows the preview in a rectangle; returns what a click asked for.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    preview: &mut Preview,
    blocks: &[Placed],
    base: Option<&Path>,
    colors: &Palette,
    t: &'static Strings,
) -> Option<Action> {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let ui = &mut child;
    ui.painter().rect_filled(rect, 0.0, colors.background);
    let reveal = preview.reveal.take();
    {
        let mut pictures = preview.images.borrow_mut();
        if pictures.base.as_deref() != base {
            *pictures = Pictures {
                base: base.map(Path::to_path_buf),
                loaded: HashMap::new(),
            };
        }
    }
    let look = Look {
        colors,
        t,
        pictures: Some(&preview.images),
        tasks: true,
    };
    let mut action = None;
    let double = ui.input(|i| {
        i.pointer
            .button_double_clicked(egui::PointerButton::Primary)
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    ScrollArea::vertical()
        .id_salt("vyron-markdown-preview")
        .auto_shrink(false)
        .show(ui, |ui| {
            Frame::new()
                .inner_margin(Margin {
                    left: 28,
                    right: 28,
                    top: 18,
                    bottom: 40,
                })
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width().min(760.0));
                    ui.spacing_mut().item_spacing.y = 10.0;
                    if blocks.is_empty() {
                        ui.label(egui::RichText::new(t.preview_empty).color(colors.text_muted));
                    }
                    let key = (blocks.as_ptr() as usize, ui.available_width().to_bits());
                    let heights = &mut preview.heights;
                    if (heights.0, heights.1) != key || heights.2.len() != blocks.len() {
                        *heights = (key.0, key.1, vec![f32::NAN; blocks.len()]);
                    }
                    for (i, placed) in blocks.iter().enumerate() {
                        let top = ui.cursor().top();
                        let known = heights.2[i];
                        let place =
                            Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=top + known);
                        // Out of view, a block drawn before only takes its
                        // place: a long document draws what can be seen.
                        if known.is_finite() && reveal != Some(i) && !ui.is_rect_visible(place) {
                            ui.add_space(known);
                            continue;
                        }
                        if let Some(a) = block(ui, &placed.block, &look, 0) {
                            action = Some(a);
                        }
                        heights.2[i] = ui.cursor().top() - top;
                        let area =
                            Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top());
                        if reveal == Some(i) {
                            ui.scroll_to_rect(area, Some(Align::TOP));
                        }
                        if action.is_none()
                            && let Some(pos) = double
                            && area.contains(pos)
                            && ui.clip_rect().contains(pos)
                        {
                            action = Some(Action::Line(placed.line));
                        }
                    }
                });
        });
    action
}

/// Shows blocks where the ui is, one under the other, as in the answers
/// of the assistant; `below_code` draws under each block of code, given its
/// language and its text. Returns what a click asked for.
pub fn inline(
    ui: &mut Ui,
    blocks: &[Placed],
    colors: &Palette,
    t: &'static Strings,
    below_code: &mut dyn FnMut(&mut Ui, &str, &str),
) -> Option<Action> {
    let look = Look {
        colors,
        t,
        pictures: None,
        tasks: false,
    };
    let mut action = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        for placed in blocks {
            match &placed.block {
                Block::Code { language, text } => {
                    code(ui, language, text, &look);
                    below_code(ui, language, text);
                }
                b => {
                    if let Some(a) = block(ui, b, &look, 0) {
                        action = Some(a);
                    }
                }
            }
        }
    });
    action
}

/// Shows a block.
fn block(ui: &mut Ui, b: &Block, look: &Look, depth: usize) -> Option<Action> {
    let colors = look.colors;
    match b {
        Block::Heading { level, text } => {
            let size = match level {
                1 => 26.0,
                2 => 21.0,
                3 => 17.5,
                4 => 15.5,
                _ => BODY,
            };
            if *level <= 2 {
                ui.add_space(4.0);
            }
            let color = if *level >= 6 {
                colors.text_muted
            } else {
                colors.text
            };
            let action = rich(ui, text, size, true, color, look, true);
            if *level <= 2 {
                let y = ui.cursor().top() - 4.0;
                let x = ui.max_rect().x_range();
                ui.painter().hline(x, y, Stroke::new(1.0, colors.border));
                ui.add_space(2.0);
            }
            action
        }
        Block::Paragraph(text) => rich(ui, text, BODY, false, colors.text, look, true),
        Block::Code { language, text } => {
            code(ui, language, text, look);
            None
        }
        Block::Quote { callout, blocks } => {
            let (bar, title) = match callout {
                None => (mix(colors.border, colors.text_muted, 0.4), None),
                Some(c) => {
                    let (color, i) = match c {
                        Callout::Note => (colors.info, 0),
                        Callout::Tip => (colors.success, 1),
                        Callout::Important => (colors.accent, 2),
                        Callout::Warning => (colors.warning, 3),
                        Callout::Caution => (colors.error, 4),
                    };
                    (color, Some((color, look.t.callouts[i])))
                }
            };
            let mut action = None;
            let r = Frame::new()
                .inner_margin(Margin {
                    left: 14,
                    right: 0,
                    top: 2,
                    bottom: 2,
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    if let Some((color, title)) = title {
                        ui.label(egui::RichText::new(title).font(strong(BODY)).color(color));
                    }
                    for b in blocks {
                        if let Some(a) = block(ui, b, look, depth) {
                            action = Some(a);
                        }
                    }
                });
            let rect = r.response.rect;
            ui.painter().rect_filled(
                Rect::from_min_max(rect.min, pos2(rect.min.x + 3.0, rect.max.y)),
                1.5,
                bar,
            );
            action
        }
        Block::List { start, items } => {
            let mut action = None;
            for (n, item) in items.iter().enumerate() {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    // The box of a task is ticked or unticked with a click.
                    let clickable = look.tasks && item.check.is_some();
                    let sense = if clickable {
                        Sense::click()
                    } else {
                        Sense::hover()
                    };
                    // Wide enough for `1000.`, all the numbers of a list alike.
                    let last = start.unwrap_or(0).saturating_add(items.len() as u64 - 1);
                    let digits = last.checked_ilog10().unwrap_or(0) as f32 + 1.0;
                    let wide = (digits * BODY * 0.6 + 6.0).max(22.0);
                    let (marker, response) = ui.allocate_exact_size(vec2(wide, BODY * 1.3), sense);
                    if clickable {
                        // Named by its text, for screen readers.
                        let name = item
                            .blocks
                            .iter()
                            .find_map(|b| match b {
                                Block::Paragraph(text) => Some(plain(text)),
                                _ => None,
                            })
                            .unwrap_or_default();
                        let done = item.check == Some(true);
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::CheckBox,
                                true,
                                done,
                                name.clone(),
                            )
                        });
                        let response = response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(look.t.markdown_tick_task);
                        if response.clicked() {
                            action = Some(Action::Task(item.line));
                        }
                    }
                    let painter = ui.painter();
                    match (item.check, start) {
                        (Some(done), _) => {
                            let r = Rect::from_center_size(marker.center(), vec2(13.0, 13.0));
                            let stroke = Stroke::new(
                                1.2,
                                if done {
                                    colors.accent
                                } else {
                                    colors.text_muted
                                },
                            );
                            if done {
                                painter.rect_filled(r, 3.0, colors.accent);
                                painter.line(
                                    vec![
                                        pos2(r.left() + 3.0, r.center().y),
                                        pos2(r.center().x - 0.5, r.bottom() - 3.5),
                                        pos2(r.right() - 3.0, r.top() + 3.5),
                                    ],
                                    Stroke::new(1.6, colors.accent_text),
                                );
                            } else {
                                painter.rect_stroke(r, 3.0, stroke, egui::StrokeKind::Inside);
                            }
                        }
                        (None, Some(first)) => {
                            painter.text(
                                pos2(marker.right(), marker.center().y),
                                egui::Align2::RIGHT_CENTER,
                                format!("{}.", first.saturating_add(n as u64)),
                                FontId::proportional(BODY),
                                colors.text_muted,
                            );
                        }
                        (None, None) => {
                            let c = pos2(marker.center().x + 4.0, marker.center().y);
                            match depth % 3 {
                                0 => {
                                    painter.circle_filled(c, 2.6, colors.text_muted);
                                }
                                1 => {
                                    painter.circle_stroke(
                                        c,
                                        2.4,
                                        Stroke::new(1.1, colors.text_muted),
                                    );
                                }
                                _ => {
                                    painter.rect_filled(
                                        Rect::from_center_size(c, vec2(4.5, 4.5)),
                                        0.5,
                                        colors.text_muted,
                                    );
                                }
                            }
                        }
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for b in &item.blocks {
                            if let Some(a) = block(ui, b, look, depth + 1) {
                                action = Some(a);
                            }
                        }
                    });
                });
            }
            action
        }
        Block::Image { url, alt, link } => {
            let to = link.as_ref().unwrap_or(url);
            let texture = look
                .pictures
                .and_then(|p| p.borrow_mut().get(ui.ctx(), url));
            let Some(texture) = texture else {
                // Not on the disk (an address, a file missing): its text.
                let text = vec![Run {
                    text: format!("🖼 {alt}"),
                    style: Style {
                        italic: true,
                        ..Style::default()
                    },
                    link: Some(to.clone()),
                }];
                return rich(ui, &text, BODY, false, colors.text, look, true);
            };
            // As large as it is, never wider than the page.
            let natural = texture.resolution_vec2();
            let k = (ui.available_width() / natural.x).min(1.0);
            let r = ui
                .add(
                    egui::Image::from_texture((texture.id(), natural * k))
                        .corner_radius(6)
                        .sense(Sense::click()),
                )
                .on_hover_text(if alt.is_empty() { url } else { alt })
                .on_hover_cursor(CursorIcon::PointingHand);
            let label = if alt.is_empty() { url } else { alt };
            r.widget_info(|| WidgetInfo::labeled(Role::Image, true, label));
            r.clicked().then(|| Action::Link(to.clone()))
        }
        Block::Rule => {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
            ui.painter()
                .hline(r.x_range(), r.center().y, Stroke::new(1.0, colors.border));
            None
        }
        Block::Table {
            columns,
            head,
            rows,
        } => table(ui, columns, head, rows, look),
        Block::Notes(notes) => footnotes(ui, notes, look),
    }
}

/// Shows a table.
fn table(
    ui: &mut Ui,
    columns: &[Column],
    head: &[Text],
    rows: &[Vec<Text>],
    look: &Look,
) -> Option<Action> {
    let colors = look.colors;
    let mut action = None;
    ScrollArea::horizontal()
        .id_salt(ui.next_auto_id())
        .auto_shrink([false, true])
        .show(ui, |ui| {
            egui::Grid::new(ui.next_auto_id())
                .striped(true)
                .spacing(vec2(18.0, 7.0))
                .show(ui, |ui| {
                    let mut cells = |ui: &mut Ui, row: &[Text], header: bool| {
                        for (i, cell) in row.iter().enumerate() {
                            let align = match columns.get(i) {
                                Some(Column::Center) => egui::Layout::top_down(Align::Center),
                                Some(Column::Right) => egui::Layout::top_down(Align::Max),
                                _ => egui::Layout::top_down(Align::Min),
                            };
                            ui.with_layout(align, |ui| {
                                let color = colors.text;
                                if let Some(a) =
                                    rich(ui, cell, BODY - 0.5, header, color, look, false)
                                {
                                    action = Some(a);
                                }
                            });
                        }
                        ui.end_row();
                    };
                    cells(ui, head, true);
                    for row in rows {
                        cells(ui, row, false);
                    }
                });
        });
    action
}

pub use vyron_panel::code_job::code_job;

/// Shows a block of code, in the colors of its language.
fn code(ui: &mut Ui, language: &str, text: &str, look: &Look) {
    let colors = look.colors;
    let job = code_job(text, highlight::fence_language(language), 13.0, colors);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    Frame::new()
        .fill(mix(colors.background, colors.text, 0.04))
        .stroke(Stroke::new(1.0, mix(colors.background, colors.border, 0.6)))
        .corner_radius(8.0)
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ScrollArea::horizontal()
                .id_salt(ui.next_auto_id())
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let (rect, r) = ui.allocate_exact_size(galley.size(), Sense::hover());
                    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, galley.text()));
                    ui.painter().galley(rect.min, galley, colors.text);
                });
        });
}

/// The footnotes, under a line: each number leads to the note in the text,
/// each ↩ back to where it is referred to.
fn footnotes(ui: &mut Ui, notes: &[Note], look: &Look) -> Option<Action> {
    let colors = look.colors;
    let mut action = None;
    ui.add_space(6.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    ui.painter().hline(
        r.left()..=r.left() + r.width().min(180.0),
        r.center().y,
        Stroke::new(1.0, colors.border),
    );
    for note in notes {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let number = ui
                .add(
                    egui::Label::new(
                        egui::RichText::new(format!("{}.", note.number))
                            .size(BODY * 0.9)
                            .color(colors.accent),
                    )
                    .sense(Sense::click()),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(look.t.markdown_footnote_text);
            if number.clicked() {
                action = Some(Action::Line(note.line));
            }
            if let Some(back) = note.back {
                let r = ui
                    .add(
                        egui::Label::new(
                            egui::RichText::new("↩")
                                .size(BODY * 0.9)
                                .color(colors.accent),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(look.t.markdown_footnote_back);
                r.widget_info(|| {
                    WidgetInfo::labeled(Role::Link, true, look.t.markdown_footnote_back)
                });
                if r.clicked() {
                    action = Some(Action::Line(back));
                }
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for b in &note.blocks {
                    if let Some(a) = block(ui, b, look, 1) {
                        action = Some(a);
                    }
                }
            });
        });
    }
    action
}

/// Shows text in its styles; a click on a link asks to follow it.
fn rich(
    ui: &mut Ui,
    text: &Text,
    size: f32,
    bold: bool,
    color: egui::Color32,
    look: &Look,
    wrap: bool,
) -> Option<Action> {
    let colors = look.colors;
    let mut job = LayoutJob::default();
    job.wrap.max_width = if wrap {
        ui.available_width()
    } else {
        f32::INFINITY
    };
    let mut links: Vec<(Range<usize>, &str)> = Vec::new();
    let mut at = 0;
    for run in text {
        let s = run.style;
        let font = if s.note {
            FontId::proportional(size * 0.72)
        } else if s.code {
            FontId::monospace(size * 0.88)
        } else if s.bold || bold {
            strong(size)
        } else {
            FontId::proportional(size)
        };
        let mut format = TextFormat {
            font_id: font,
            color,
            italics: s.italic,
            line_height: Some(size * 1.45),
            ..Default::default()
        };
        if s.code {
            format.background = mix(colors.background, colors.text, 0.08);
            format.color = mix(color, colors.accent, 0.3);
        }
        if s.strike {
            format.strikethrough = Stroke::new(1.0, colors.text_muted);
            format.color = colors.text_muted;
        }
        if run.link.is_some() {
            format.color = colors.accent;
            format.underline = Stroke::new(1.0, colors.accent.gamma_multiply(0.45));
        }
        if s.note {
            format.valign = Align::TOP;
            format.underline = Stroke::NONE;
        }
        job.append(&run.text, 0.0, format);
        let n = run.text.chars().count();
        if let Some(link) = &run.link {
            links.push((at..at + n, link));
        }
        at += n;
    }
    if job.sections.is_empty() {
        return None;
    }
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let sense = if links.is_empty() {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(galley.size(), sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, galley.text()));
    let mut action = None;
    if let Some(pos) = response.hover_pos() {
        // The character under the pointer: past its middle, the caret is
        // after it, and the end of a link was not one.
        let at = pos - rect.min;
        let caret = galley.cursor_from_pos(at);
        let after = galley.pos_from_cursor(caret).left() > at.x;
        let index = caret.index.0.saturating_sub(usize::from(after));
        if let Some((_, link)) = links.iter().find(|(r, _)| r.contains(&index)) {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            response.clone().on_hover_text(*link);
            if response.clicked() {
                action = Some(Action::Link((*link).to_owned()));
            }
        }
    }
    ui.painter().galley(rect.min, galley, color);
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> Run {
        Run {
            text: text.into(),
            style: Style::default(),
            link: None,
        }
    }

    #[test]
    fn a_picture_alone_is_a_picture() {
        let blocks = parse("![The *logo*](images/logo.png)\n\nSee ![a](b.png) here.\n");
        assert_eq!(
            blocks[0].block,
            Block::Image {
                url: "images/logo.png".into(),
                alt: "The logo".into(),
                link: None,
            }
        );
        assert!(matches!(blocks[1].block, Block::Paragraph(_)));
        let base = Path::new("/notes");
        assert_eq!(
            picture_path(base, "images/my%20caf%C3%A9.png?v=2"),
            Some(PathBuf::from("/notes/images/my café.png"))
        );
        assert_eq!(picture_path(base, "https://example.com/a.png"), None);
        // Another computer: Windows would tell it who is reading.
        for url in [
            "//server/share/a.png",
            r"\\server\share\a.png",
            "%5C%5Cserver/a.png",
        ] {
            assert_eq!(picture_path(base, url), None, "{url}");
        }
    }

    /// The words of a text, each with where it leads.
    fn links(text: &Text) -> Vec<(&str, Option<&str>)> {
        text.iter()
            .map(|r| (r.text.as_str(), r.link.as_deref()))
            .collect()
    }

    fn paragraph(doc: &str) -> Text {
        match &parse(doc)[..] {
            [
                Placed {
                    block: Block::Paragraph(text),
                    ..
                },
            ] => text.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// The picture of a link opened the picture, not the link.
    #[test]
    fn a_picture_in_a_link_leads_where_the_link_does() {
        let build = Block::Image {
            url: "b.svg".into(),
            alt: "Build".into(),
            link: Some("https://a.b/ci".into()),
        };
        let doc = "[![Build](b.svg)](https://a.b/ci)";
        assert_eq!(parse(doc)[0].block, build);
        // In a tight list, there is no paragraph around it.
        let Block::List { items, .. } = &parse(&format!("- {doc}\n- two"))[0].block else {
            panic!()
        };
        assert_eq!(items[0].blocks, [build]);
        let two = paragraph(&format!("{doc} ![c](c.png)"));
        assert_eq!(
            links(&two),
            [
                ("🖼 Build", Some("https://a.b/ci")),
                (" ", None),
                ("🖼 c", Some("c.png"))
            ]
        );
    }

    #[test]
    fn an_address_written_as_it_is_is_a_link() {
        let text = paragraph("See https://a.b/x_y_z?c=1&d=2. `https://c.d` [https://e.f](g.md)");
        assert_eq!(
            links(&text),
            [
                ("See ", None),
                (
                    "https://a.b/x_y_z?c=1&d=2",
                    Some("https://a.b/x_y_z?c=1&d=2")
                ),
                (". ", None),
                ("https://c.d", None),
                (" ", None),
                ("https://e.f", Some("g.md")),
            ]
        );
    }

    /// Comments were shown, and the top of a page of GitHub was its code.
    #[test]
    fn html_is_shown_as_it_reads() {
        assert_eq!(parse("<!-- a note\n\nof two lines -->\n"), []);
        assert_eq!(paragraph("One<!-- not this -->, two."), [run("One, two.")]);
        assert_eq!(paragraph("One<br>two<br/>three"), [run("One\ntwo\nthree")]);
        let text =
            paragraph("Press <kbd>Ctrl</kbd>, <b>now</b>: <a href=\"a.md\">a</a> H<sub>2</sub>O");
        let styles: Vec<(&str, bool, bool, Option<&str>)> = text
            .iter()
            .map(|r| {
                let s = r.style;
                (r.text.as_str(), s.code, s.bold, r.link.as_deref())
            })
            .collect();
        assert_eq!(
            styles,
            [
                ("Press ", false, false, None),
                ("Ctrl", true, false, None),
                (", ", false, false, None),
                ("now", false, true, None),
                (": ", false, false, None),
                ("a", false, false, Some("a.md")),
                (" H2O", false, false, None),
            ]
        );
        // A tag left open ends with its paragraph.
        let blocks = parse("<b>One\n\ntwo\n");
        assert_eq!(blocks[1].block, Block::Paragraph(vec![run("two")]));
        let page = "<p align=\"center\">\n  <img src='logo.png' alt=\"R&eacute; &amp; &#233;\" width=80>\n</p>\n<h1 align=center>Caisse</h1>\n<p>One\n  two</p>\n\n<details>\n<summary>More</summary>\n\nHidden\n\n</details>\n";
        let blocks: Vec<Block> = parse(page).into_iter().map(|p| p.block).collect();
        let bold = Style {
            bold: true,
            ..Style::default()
        };
        assert_eq!(
            blocks,
            [
                Block::Image {
                    url: "logo.png".into(),
                    alt: "R&eacute; & é".into(),
                    link: None
                },
                Block::Heading {
                    level: 1,
                    text: vec![run("Caisse")]
                },
                Block::Paragraph(vec![run("One two")]),
                Block::Paragraph(vec![Run {
                    style: bold,
                    ..run("More")
                }]),
                Block::Paragraph(vec![run("Hidden")]),
            ]
        );
        // What is not known stays as it is written.
        assert_eq!(paragraph("A Vec<String> here"), [run("A Vec<String> here")]);
        assert_eq!(
            parse("<table>\n<tr><td>1</td></tr>\n</table>\n")[0].block,
            Block::Code {
                language: "html".into(),
                text: "<table>\n<tr><td>1</td></tr>\n</table>".into()
            }
        );
        // Written halfway.
        for doc in [
            "<b",
            "<img src=",
            "<img src=\"a",
            "<a href",
            "<p>\n<b a='",
            "<!--",
            "&#x;",
        ] {
            parse(doc);
            parse(&format!("<p>{doc}"));
        }
    }

    /// `title: A` over `---` was read as a title of the document.
    #[test]
    fn the_facts_at_the_top_are_not_a_title() {
        let blocks = parse("---\ntitle: A\ntags: [b]\n---\n\n# One\n");
        assert_eq!(
            blocks[0].block,
            Block::Code {
                language: "yaml".into(),
                text: "title: A\ntags: [b]".into()
            }
        );
        assert_eq!((blocks.len(), blocks[1].line), (2, 5));
        let toml = parse("+++\r\ntitle = 1\r\n+++\r\ntext\r\n");
        assert!(matches!(&toml[0].block, Block::Code { language, .. } if language == "toml"));
        assert_eq!(toml[1].line, 3);
        for doc in [
            "---\n\nA text\n\n---\n",
            "---\n---\n",
            "---\nOne text\n---\n",
        ] {
            assert_eq!(parse(doc)[0].block, Block::Rule, "{doc:?}");
        }
    }

    /// Each of them takes some of the stack: VYRON stopped.
    #[test]
    fn a_line_of_a_thousand_quotes_is_shown() {
        fn deep(blocks: &[Block]) -> usize {
            let inner = blocks.iter().map(|b| match b {
                Block::Quote { blocks, .. } => 1 + deep(blocks),
                Block::List { items, .. } => {
                    1 + items.iter().map(|i| deep(&i.blocks)).max().unwrap_or(0)
                }
                _ => 0,
            });
            inner.max().unwrap_or(0)
        }
        for mark in ["> ", "- ", "1. ", "> - "] {
            let blocks: Vec<Block> = parse(&format!("{}[x] the end\n\nafter\n", mark.repeat(5000)))
                .into_iter()
                .map(|p| p.block)
                .collect();
            assert!(deep(&blocks) <= MOST_DEEP, "{mark}");
            assert!(format!("{blocks:?}").contains("the end"), "{mark}");
            let after = Block::Paragraph(vec![run("after")]);
            assert_eq!(blocks.last(), Some(&after), "{mark}");
        }
    }

    #[test]
    fn blocks_are_read_with_their_lines() {
        let doc = "# Title\n\nSome *soft* and **bold** `code`, a [link](https://a.b).\n\n- one\n- [x] done\n  1. inner\n\n```rust\nfn main() {}\n```\n\n---\n\n> [!WARNING]\n> Careful\n\n| a | b |\n|:-:|--:|\n| 1 | 2 |\n";
        let blocks = parse(doc);
        let lines: Vec<usize> = blocks.iter().map(|b| b.line).collect();
        assert_eq!(lines, [0, 2, 4, 8, 12, 14, 17]);
        assert_eq!(
            blocks[0].block,
            Block::Heading {
                level: 1,
                text: vec![run("Title")]
            }
        );
        let Block::Paragraph(text) = &blocks[1].block else {
            panic!("{:?}", blocks[1]);
        };
        let styles: Vec<(&str, Style, Option<&str>)> = text
            .iter()
            .map(|r| (r.text.as_str(), r.style, r.link.as_deref()))
            .collect();
        let italic = Style {
            italic: true,
            ..Style::default()
        };
        let bold = Style {
            bold: true,
            ..Style::default()
        };
        let code = Style {
            code: true,
            ..Style::default()
        };
        assert_eq!(
            styles,
            [
                ("Some ", Style::default(), None),
                ("soft", italic, None),
                (" and ", Style::default(), None),
                ("bold", bold, None),
                (" ", Style::default(), None),
                ("code", code, None),
                (", a ", Style::default(), None),
                ("link", Style::default(), Some("https://a.b")),
                (".", Style::default(), None),
            ]
        );
        let Block::List { start: None, items } = &blocks[2].block else {
            panic!("{:?}", blocks[2]);
        };
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].check, None);
        assert_eq!(items[0].blocks, [Block::Paragraph(vec![run("one")])]);
        assert_eq!(items[1].check, Some(true));
        assert!(matches!(
            &items[1].blocks[..],
            [Block::Paragraph(_), Block::List { start: Some(1), .. }]
        ));
        assert_eq!(
            blocks[3].block,
            Block::Code {
                language: "rust".into(),
                text: "fn main() {}".into()
            }
        );
        assert_eq!(blocks[4].block, Block::Rule);
        assert_eq!(
            blocks[5].block,
            Block::Quote {
                callout: Some(Callout::Warning),
                blocks: vec![Block::Paragraph(vec![run("Careful")])]
            }
        );
        assert_eq!(
            blocks[6].block,
            Block::Table {
                columns: vec![Column::Center, Column::Right],
                head: vec![vec![run("a")], vec![run("b")]],
                rows: vec![vec![vec![run("1")], vec![run("2")]]],
            }
        );
    }

    #[test]
    fn footnotes_are_numbered_and_put_at_the_bottom() {
        let doc = "# Courses\n\nDu pain[^b] et du lait[^A], encore du pain[^b].\n\n[^a]: Demi-écrémé.\n[^b]: Chez Nora Petit.\n[^seul]: Jamais appelée.\n\nSans note[^rien].\n";
        let blocks = parse(doc);
        let Block::Paragraph(text) = &blocks[1].block else {
            panic!("{blocks:?}")
        };
        let notes: Vec<(&str, Option<&str>, bool)> = text
            .iter()
            .map(|r| (r.text.as_str(), r.link.as_deref(), r.style.note))
            .collect();
        assert_eq!(
            notes,
            [
                ("Du pain", None, false),
                ("1", Some("#^b"), true),
                (" et du lait", None, false),
                ("2", Some("#^a"), true),
                (", encore du pain", None, false),
                ("1", Some("#^b"), true),
                (".", None, false),
            ]
        );
        // A reference to no note stays as it is written.
        assert_eq!(
            blocks[2].block,
            Block::Paragraph(vec![run("Sans note[^rien].")])
        );
        let Block::Notes(notes) = &blocks.last().unwrap().block else {
            panic!("{blocks:?}")
        };
        let read: Vec<(usize, &str, usize, Option<usize>)> = notes
            .iter()
            .map(|n| (n.number, n.label.as_str(), n.line, n.back))
            .collect();
        assert_eq!(
            read,
            [
                (1, "b", 5, Some(2)),
                (2, "a", 4, Some(2)),
                (3, "seul", 6, None)
            ]
        );
        assert_eq!(
            notes[1].blocks,
            [Block::Paragraph(vec![run("Demi-écrémé.")])]
        );
        let mut preview = Preview::default();
        assert!(preview.go_to_anchor("^seul", &blocks));
        assert_eq!(preview.reveal, Some(blocks.len() - 1));
        assert!(!preview.go_to_anchor("^rien", &blocks));
    }

    #[test]
    fn the_preview_follows_the_caret_and_the_anchors() {
        let blocks = parse("# One\n\ntext\n\n## Two, again\n\nmore\n");
        assert_eq!(slug(&vec![run("Two, again")]), "two-again");
        let mut p = Preview::default();
        let doc = vyron_filesystem::DocumentIds::default().give();
        p.follow(doc, 5, &blocks);
        assert_eq!(p.reveal, Some(2));
        p.reveal = None;
        p.follow(doc, 5, &blocks);
        assert_eq!(p.reveal, None, "the same line is not followed twice");
        p.follow(doc, 0, &blocks);
        assert_eq!(p.reveal, Some(0));
        assert!(p.go_to_anchor("two-again", &blocks));
        assert_eq!(p.reveal, Some(2));
        assert!(!p.go_to_anchor("nowhere", &blocks));
        // The second title of the same name, one in a list, one written as a
        // browser does.
        let blocks = parse("# Été\n\n# Été\n\n- # Item\n");
        for (anchor, block) in [
            ("été", 0),
            ("été-1", 1),
            ("item", 2),
            ("%C3%89t%C3%A9-1", 1),
        ] {
            assert!(p.go_to_anchor(anchor, &blocks), "{anchor}");
            assert_eq!(p.reveal, Some(block), "{anchor}");
        }
    }
}
