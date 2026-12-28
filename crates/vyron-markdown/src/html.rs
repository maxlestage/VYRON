//! The HTML written in a Markdown document, as far as a preview needs it: a
//! page of GitHub often opens with a logo in the middle, and hides notes in
//! comments. What is not known here stays as it is written.

/// A piece of HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Piece {
    /// Text, its entities read.
    Text(String),
    /// `<b>`, with what its attributes say.
    Open(String, Vec<(String, String)>),
    /// `</b>`.
    Close(String),
}

/// What a tag does to the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Does {
    /// In bold.
    Bold,
    /// In italics.
    Italic,
    /// Struck through.
    Strike,
    /// In the font of the code.
    Code,
    /// A link.
    Link,
    /// A picture.
    Picture,
    /// Goes to the next line.
    Break,
    /// A line across.
    Rule,
    /// A title of this level.
    Title(u8),
    /// A paragraph, or a box: what is around it is on other lines.
    Block,
    /// Nothing that a preview shows.
    Nothing,
}

/// What a tag does, when it is known.
pub(crate) fn does(tag: &str) -> Option<Does> {
    Some(match tag {
        "b" | "strong" => Does::Bold,
        "i" | "em" | "cite" | "var" => Does::Italic,
        "s" | "del" | "strike" => Does::Strike,
        "code" | "kbd" | "samp" | "tt" => Does::Code,
        "a" => Does::Link,
        "img" => Does::Picture,
        "br" => Does::Break,
        "hr" => Does::Rule,
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Does::Title(tag.as_bytes()[1] - b'0'),
        "p" | "div" | "center" | "details" | "section" | "header" | "footer" | "figure"
        | "figcaption" => Does::Block,
        "summary" => Does::Bold,
        "span" | "sub" | "sup" | "u" | "ins" | "mark" | "small" | "big" | "font" | "abbr"
        | "picture" | "source" | "wbr" | "q" | "bdi" | "bdo" => Does::Nothing,
        _ => return None,
    })
}

/// Takes the comments out: `<!-- … -->`, and what follows one never closed.
fn without_comments(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find("<!--") {
        out.push_str(&rest[..at]);
        rest = match rest[at + 4..].find("-->") {
            Some(end) => &rest[at + 4 + end + 3..],
            None => "",
        };
    }
    out.push_str(rest);
    out
}

/// Reads HTML into its pieces; none when a tag is not one a preview knows,
/// or is not one at all: `Vec<String>`, a table, a script.
pub(crate) fn read(html: &str) -> Option<Vec<Piece>> {
    let html = without_comments(html);
    let mut out = Vec::new();
    let mut rest = html.as_str();
    while let Some(at) = rest.find('<') {
        if at > 0 {
            out.push(Piece::Text(entities(&rest[..at])));
        }
        let (piece, after) = tag(&rest[at..])?;
        out.push(piece);
        rest = after;
    }
    if !rest.is_empty() {
        out.push(Piece::Text(entities(rest)));
    }
    Some(out)
}

/// Reads the tag a text starts with, and gives what follows it.
fn tag(text: &str) -> Option<(Piece, &str)> {
    let inner = text.strip_prefix('<')?;
    let (close, inner) = match inner.strip_prefix('/') {
        Some(rest) => (true, rest),
        None => (false, inner),
    };
    let end = inner
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(inner.len());
    let name = inner[..end].to_ascii_lowercase();
    does(&name)?;
    let mut rest = &inner[end..];
    let mut attributes = Vec::new();
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if let Some(after) = rest.strip_prefix('>') {
            let piece = if close {
                Piece::Close(name)
            } else {
                Piece::Open(name, attributes)
            };
            return Some((piece, after));
        }
        let end = rest.find(|c: char| c.is_whitespace() || "=>/\"'<".contains(c))?;
        if end == 0 {
            return None;
        }
        let key = rest[..end].to_ascii_lowercase();
        rest = rest[end..].trim_start();
        let mut value = String::new();
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''));
            let (read, left) = match quote {
                Some(q) => after[1..].split_once(q)?,
                None => after.split_at(after.find(|c: char| c.is_whitespace() || c == '>')?),
            };
            value = entities(read);
            rest = left;
        }
        attributes.push((key, value));
    }
}

/// Reads the entities of a text: `&amp;`, `&#233;`, `&#xe9;`.
fn entities(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let read = rest[1..].find(';').filter(|n| *n < 12).and_then(|n| {
            let name = &rest[1..1 + n];
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                "copy" => '©',
                "middot" => '·',
                "bull" => '•',
                "hellip" => '…',
                "ndash" => '–',
                "mdash" => '—',
                "rarr" => '→',
                "larr" => '←',
                _ => {
                    let n = name.strip_prefix('#')?;
                    let n = match n.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => n.parse().ok()?,
                    };
                    char::from_u32(n).filter(|c| !c.is_control())?
                }
            };
            Some((c, n + 2))
        });
        let (c, len) = read.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[len..];
    }
    out.push_str(rest);
    out
}

/// The value of an attribute.
pub(crate) fn value<'a>(attributes: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attributes
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}
