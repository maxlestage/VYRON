//! Emmet: a short abbreviation written, Tab turns it into HTML or CSS.
//!
//! HTML: `ul>li.item$*3`, `nav>a[href=#]{Home}+a{About}`, `div#app.dark`,
//! `(header>h1)+main+footer`, `table>tr*2>td*3`, `!` for a whole page.
//! The operators are `>` (inside), `+` (beside), `^` (one level up),
//! `*N` (N times, `$` numbering them), `()` (a group), `#id`, `.class`,
//! `[attributes]` and `{text}`. A tag left out is guessed from its parent:
//! `li` in a list, `td` in a row, `option` in a select, `div` elsewhere.
//!
//! CSS: `m10` → `margin: 10px;`, `p10-20` → `padding: 10px 20px;`,
//! `w100p` → `width: 100%;`, `c#f` → `color: #fff;`, `df` →
//! `display: flex;`, `posa`, `jcsb`, `aic`… and `!` at the end for
//! `!important`.

/// What an abbreviation gives: the text, and where the caret goes in it
/// (in characters).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expansion {
    /// The text that replaces the abbreviation.
    pub text: String,
    /// Where the caret goes, from the start of the text, in characters.
    pub caret: usize,
}

/// The kind of text an abbreviation is expanded for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    /// HTML, and the templates that write it.
    Html,
    /// JSX: `className` and `htmlFor`.
    Jsx,
    /// CSS, SCSS, Less.
    Css,
}

/// The elements that never close.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

/// The elements written inline, on the line of their text.
const INLINE: &[&str] = &[
    "a", "abbr", "b", "bdo", "br", "button", "cite", "code", "em", "i", "img", "input", "kbd",
    "label", "mark", "q", "s", "samp", "select", "small", "span", "strong", "sub", "sup",
    "textarea", "time", "u", "var",
];

/// The usual elements of HTML: a word alone expands only if it is one.
const KNOWN: &[&str] = &[
    "a",
    "abbr",
    "address",
    "area",
    "article",
    "aside",
    "audio",
    "b",
    "base",
    "blockquote",
    "body",
    "br",
    "button",
    "canvas",
    "caption",
    "cite",
    "code",
    "col",
    "colgroup",
    "data",
    "datalist",
    "dd",
    "del",
    "details",
    "dfn",
    "dialog",
    "div",
    "dl",
    "dt",
    "em",
    "embed",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hgroup",
    "hr",
    "html",
    "i",
    "iframe",
    "img",
    "input",
    "ins",
    "kbd",
    "label",
    "legend",
    "li",
    "link",
    "main",
    "map",
    "mark",
    "menu",
    "meta",
    "meter",
    "nav",
    "noscript",
    "object",
    "ol",
    "optgroup",
    "option",
    "output",
    "p",
    "picture",
    "pre",
    "progress",
    "q",
    "s",
    "samp",
    "script",
    "search",
    "section",
    "select",
    "slot",
    "small",
    "source",
    "span",
    "strong",
    "style",
    "sub",
    "summary",
    "sup",
    "svg",
    "table",
    "tbody",
    "td",
    "template",
    "textarea",
    "tfoot",
    "th",
    "thead",
    "time",
    "title",
    "tr",
    "track",
    "u",
    "ul",
    "var",
    "video",
    "wbr",
];

/// The elements of SVG: in an abbreviation, never a word alone (`text`).
const SVG: &[&str] = &[
    "circle",
    "clippath",
    "defs",
    "ellipse",
    "g",
    "image",
    "line",
    "lineargradient",
    "mask",
    "path",
    "pattern",
    "polygon",
    "polyline",
    "radialgradient",
    "rect",
    "stop",
    "symbol",
    "text",
    "tspan",
    "use",
];

/// The attributes an element gets by itself.
fn default_attributes(tag: &str) -> &'static [(&'static str, &'static str)] {
    match tag {
        "a" => &[("href", "")],
        "img" => &[("src", ""), ("alt", "")],
        "input" => &[("type", "text")],
        "link" => &[("rel", "stylesheet"), ("href", "")],
        "form" => &[("action", "")],
        "label" => &[("for", "")],
        "iframe" => &[("src", "")],
        "source" => &[("src", "")],
        "meta" => &[("name", ""), ("content", "")],
        "button" => &[("type", "button")],
        _ => &[],
    }
}

/// A part of an abbreviation.
#[derive(Debug, Clone, Default, PartialEq)]
struct Node {
    /// The tag; empty, to be guessed. None: a group.
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    attributes: Vec<(String, Option<String>)>,
    text: Option<String>,
    count: usize,
    children: Vec<Node>,
}

/// Reads an abbreviation.
struct Parser {
    chars: Vec<char>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn name(&mut self) -> String {
        let start = self.at;
        while let Some(c) = self.peek() {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '$' | '@') {
                self.at += 1;
            } else {
                break;
            }
        }
        self.chars[start..self.at].iter().collect()
    }

    /// Up to the closing character, `{` and `}` nesting.
    fn until(&mut self, close: char) -> Option<String> {
        let start = self.at;
        while let Some(c) = self.peek() {
            if c == close {
                let s: String = self.chars[start..self.at].iter().collect();
                self.at += 1;
                return Some(s);
            }
            self.at += 1;
        }
        None
    }

    fn number(&mut self) -> Option<usize> {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        let n: String = self.chars[start..self.at].iter().collect();
        n.parse().ok()
    }

    /// `[a=1 b="two words" c]`.
    fn attributes(&mut self) -> Option<Vec<(String, Option<String>)>> {
        let inside = self.until(']')?;
        let chars: Vec<char> = inside.chars().collect();
        let mut list = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            let start = i;
            while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '=' {
                i += 1;
            }
            let name: String = chars[start..i].iter().collect();
            if name.is_empty() {
                break;
            }
            let mut value = None;
            if i < chars.len() && chars[i] == '=' {
                i += 1;
                if i < chars.len() && (chars[i] == '"' || chars[i] == '\'') {
                    let quote = chars[i];
                    i += 1;
                    let start = i;
                    while i < chars.len() && chars[i] != quote {
                        i += 1;
                    }
                    value = Some(chars[start..i].iter().collect());
                    i += 1;
                } else {
                    let start = i;
                    while i < chars.len() && !chars[i].is_whitespace() {
                        i += 1;
                    }
                    value = Some(chars[start..i].iter().collect());
                }
            }
            list.push((name, value));
        }
        Some(list)
    }

    /// An element or a group, and how many times.
    fn term(&mut self) -> Option<Node> {
        let mut node = Node {
            count: 1,
            ..Node::default()
        };
        if self.peek() == Some('(') {
            self.at += 1;
            node.children = self.expression()?;
            if self.peek() != Some(')') {
                return None;
            }
            self.at += 1;
        } else {
            let tag = self.name();
            // A tag starts with a letter: `$a->b` is code, not Emmet.
            if tag.chars().next().is_some_and(|c| !c.is_ascii_alphabetic()) {
                return None;
            }
            node.tag = Some(tag);
            loop {
                match self.peek() {
                    Some('#') => {
                        self.at += 1;
                        node.id = Some(self.name());
                    }
                    Some('.') => {
                        self.at += 1;
                        let class = self.name();
                        if class.is_empty() {
                            return None;
                        }
                        node.classes.push(class);
                    }
                    Some('[') => {
                        self.at += 1;
                        node.attributes.extend(self.attributes()?);
                    }
                    Some('{') => {
                        self.at += 1;
                        node.text = Some(self.until('}')?);
                    }
                    _ => break,
                }
            }
            let empty = node.tag.as_deref() == Some("")
                && node.id.is_none()
                && node.classes.is_empty()
                && node.attributes.is_empty()
                && node.text.is_none();
            if empty {
                return None;
            }
        }
        if self.peek() == Some('*') {
            self.at += 1;
            node.count = self.number().filter(|n| (1..=1000).contains(n))?;
        }
        Some(node)
    }

    /// Terms joined by `+`, `>` and `^`, up to the end or a `)`.
    fn expression(&mut self) -> Option<Vec<Node>> {
        // The levels open: the siblings of each.
        let mut levels: Vec<Vec<Node>> = vec![Vec::new()];
        levels.last_mut()?.push(self.term()?);
        loop {
            match self.peek() {
                Some('+') => {
                    self.at += 1;
                    levels.last_mut()?.push(self.term()?);
                }
                Some('>') => {
                    self.at += 1;
                    levels.push(vec![self.term()?]);
                }
                Some('^') => {
                    while self.peek() == Some('^') {
                        self.at += 1;
                        if levels.len() > 1 {
                            close(&mut levels);
                        }
                    }
                    levels.last_mut()?.push(self.term()?);
                }
                _ => break,
            }
        }
        while levels.len() > 1 {
            close(&mut levels);
        }
        levels.pop()
    }
}

/// Puts the last level opened in the last element of the level under it.
fn close(levels: &mut Vec<Vec<Node>>) {
    if let Some(children) = levels.pop()
        && let Some(parent) = levels.last_mut().and_then(|l| l.last_mut())
    {
        parent.children.extend(children);
    }
}

/// The tag guessed for an element written without one.
fn implicit(parent: Option<&str>) -> &'static str {
    match parent {
        Some("ul" | "ol" | "menu") => "li",
        Some("table" | "tbody" | "thead" | "tfoot") => "tr",
        Some("tr") => "td",
        Some("select" | "optgroup" | "datalist") => "option",
        Some("dl") => "dt",
        Some(p) if INLINE.contains(&p) => "span",
        _ => "div",
    }
}

/// `$` numbered: `item$$` the 3rd of many is `item03`.
fn number(text: &str, index: usize) -> String {
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$' {
            let start = i;
            while i < chars.len() && chars[i] == '$' {
                i += 1;
            }
            out.push_str(&format!("{:0width$}", index, width = i - start));
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Writes the elements.
struct Writer {
    flavor: Flavor,
    unit: String,
    out: String,
    caret: Option<usize>,
}

impl Writer {
    fn mark(&mut self) {
        if self.caret.is_none() {
            self.caret = Some(self.out.chars().count());
        }
    }

    fn nodes(&mut self, nodes: &[Node], parent: Option<&str>, depth: usize, index: usize) {
        let mut first = true;
        for node in nodes {
            for n in 1..=node.count {
                // A group numbers its elements with its own count.
                let i = if node.count > 1 { n } else { index };
                if node.tag.is_none() {
                    self.nodes(&node.children, parent, depth, i);
                    first = false;
                    continue;
                }
                if !first {
                    self.out.push('\n');
                }
                first = false;
                self.element(node, parent, depth, i);
            }
        }
    }

    fn element(&mut self, node: &Node, parent: Option<&str>, depth: usize, index: usize) {
        let tag = match node.tag.as_deref() {
            Some("") | None => implicit(parent).to_owned(),
            Some(t) => number(t, index),
        };
        let indent = self.unit.repeat(depth);
        self.out.push_str(&indent);
        self.out.push('<');
        self.out.push_str(&tag);
        let (class_name, for_name) = match self.flavor {
            Flavor::Jsx => ("className", "htmlFor"),
            _ => ("class", "for"),
        };
        let mut attributes: Vec<(String, Option<String>)> = Vec::new();
        if let Some(id) = &node.id {
            attributes.push(("id".into(), Some(number(id, index))));
        }
        if !node.classes.is_empty() {
            let classes: Vec<String> = node.classes.iter().map(|c| number(c, index)).collect();
            attributes.push((class_name.into(), Some(classes.join(" "))));
        }
        for (name, value) in default_attributes(&tag) {
            let name = if *name == "for" { for_name } else { name };
            if !node.attributes.iter().any(|(n, _)| n == name) {
                attributes.push((name.to_string(), Some(value.to_string())));
            }
        }
        for (name, value) in &node.attributes {
            let name = match name.as_str() {
                "class" => class_name,
                "for" => for_name,
                other => other,
            };
            attributes.push((name.to_owned(), value.as_ref().map(|v| number(v, index))));
        }
        for (name, value) in attributes {
            self.out.push(' ');
            self.out.push_str(&name);
            match value {
                Some(v) => {
                    self.out.push_str("=\"");
                    if v.is_empty() {
                        self.mark();
                    }
                    self.out.push_str(&v);
                    self.out.push('"');
                }
                None if self.flavor == Flavor::Jsx => self.out.push_str("={true}"),
                None => {}
            }
        }
        if VOID.contains(&tag.as_str()) {
            self.out.push_str(if self.flavor == Flavor::Jsx {
                " />"
            } else {
                ">"
            });
            return;
        }
        self.out.push('>');
        let text = node.text.as_ref().map(|t| number(t, index));
        if node.children.is_empty() {
            match text {
                Some(t) => self.out.push_str(&t),
                None => self.mark(),
            }
        } else {
            if let Some(t) = text {
                self.out.push('\n');
                self.out.push_str(&self.unit.repeat(depth + 1));
                self.out.push_str(&t);
            }
            self.out.push('\n');
            self.nodes(&node.children, Some(&tag), depth + 1, index);
            self.out.push('\n');
            self.out.push_str(&indent);
        }
        self.out.push_str("</");
        self.out.push_str(&tag);
        self.out.push('>');
    }
}

/// A whole page of HTML 5.
fn page(unit: &str) -> Expansion {
    let lines = [
        "<!DOCTYPE html>".to_owned(),
        "<html lang=\"en\">".to_owned(),
        "<head>".to_owned(),
        format!("{unit}<meta charset=\"UTF-8\">"),
        format!("{unit}<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">"),
        format!("{unit}<title>Document</title>"),
        "</head>".to_owned(),
        "<body>".to_owned(),
        unit.to_owned(),
        "</body>".to_owned(),
        "</html>".to_owned(),
    ];
    let before: usize = lines[..8].iter().map(|l| l.chars().count() + 1).sum();
    Expansion {
        text: lines.join("\n"),
        caret: before + unit.chars().count(),
    }
}

/// Whether an abbreviation is worth expanding in HTML: a known element, or
/// written with Emmet's signs. A plain word stays a word.
fn looks_like_html(abbreviation: &str) -> bool {
    if abbreviation.chars().any(|c| ">+^*#.[{(".contains(c)) {
        return true;
    }
    KNOWN.contains(&abbreviation.to_ascii_lowercase().as_str())
}

/// Whether every tag written is an element: a known one, a custom one
/// (`my-card`), or a component (`Button`). `file.txt` is a file name.
fn tags_are_elements(node: &Node) -> bool {
    let ok = match node.tag.as_deref() {
        None | Some("") => true,
        Some(tag) => {
            let lower = tag.to_ascii_lowercase();
            KNOWN.contains(&lower.as_str())
                || SVG.contains(&lower.as_str())
                || tag.contains('-')
                || tag.contains(':')
                || tag.starts_with(|c: char| c.is_ascii_uppercase())
        }
    };
    ok && node.children.iter().all(tags_are_elements)
}

/// The HTML of an abbreviation, its lines after the first indented with
/// `indent` (the indentation of the line it is on), `unit` a level deeper.
pub fn html(abbreviation: &str, flavor: Flavor, unit: &str, indent: &str) -> Option<Expansion> {
    let abbreviation = abbreviation.trim();
    if abbreviation == "!" && flavor == Flavor::Html {
        return Some(with_indent(page(unit), indent));
    }
    if abbreviation.is_empty() || !looks_like_html(abbreviation) {
        return None;
    }
    let mut parser = Parser {
        chars: abbreviation.chars().collect(),
        at: 0,
    };
    let nodes = parser.expression()?;
    if parser.at != parser.chars.len() || !nodes.iter().all(tags_are_elements) {
        return None;
    }
    let mut writer = Writer {
        flavor,
        unit: unit.to_owned(),
        out: String::new(),
        caret: None,
    };
    writer.nodes(&nodes, None, 0, 1);
    let caret = writer.caret.unwrap_or_else(|| writer.out.chars().count());
    Some(with_indent(
        Expansion {
            text: writer.out,
            caret,
        },
        indent,
    ))
}

/// The lines after the first moved by `indent`, the caret with them.
fn with_indent(e: Expansion, indent: &str) -> Expansion {
    if indent.is_empty() {
        return e;
    }
    let mut text = String::new();
    let mut caret = e.caret;
    let mut seen = 0;
    for (i, line) in e.text.split('\n').enumerate() {
        if i > 0 {
            text.push('\n');
            text.push_str(indent);
            if seen <= e.caret {
                caret += indent.chars().count();
            }
            seen += 1;
        }
        text.push_str(line);
        seen += line.chars().count();
    }
    // `seen` counts the new lines as it goes: one char each.
    Expansion { text, caret }
}

/// The CSS properties written by their initials, with a value after them.
const CSS_VALUES: &[(&str, &str, bool)] = &[
    // (abbreviation, property, takes no unit)
    ("m", "margin", false),
    ("mt", "margin-top", false),
    ("mr", "margin-right", false),
    ("mb", "margin-bottom", false),
    ("ml", "margin-left", false),
    ("p", "padding", false),
    ("pt", "padding-top", false),
    ("pr", "padding-right", false),
    ("pb", "padding-bottom", false),
    ("pl", "padding-left", false),
    ("w", "width", false),
    ("h", "height", false),
    ("maw", "max-width", false),
    ("mah", "max-height", false),
    ("miw", "min-width", false),
    ("mih", "min-height", false),
    ("t", "top", false),
    ("r", "right", false),
    ("b", "bottom", false),
    ("l", "left", false),
    ("g", "gap", false),
    ("fz", "font-size", false),
    ("bdrs", "border-radius", false),
    ("bdw", "border-width", false),
    ("lh", "line-height", true),
    ("z", "z-index", true),
    ("fw", "font-weight", true),
    ("op", "opacity", true),
    ("fx", "flex", true),
    ("ord", "order", true),
    ("fxg", "flex-grow", true),
    ("fxsh", "flex-shrink", true),
];

/// The CSS properties of a color.
const CSS_COLORS: &[(&str, &str)] = &[
    ("c", "color"),
    ("bgc", "background-color"),
    ("bdc", "border-color"),
    ("bg", "background"),
];

/// The CSS declarations written by their initials alone.
const CSS_WORDS: &[(&str, &str)] = &[
    ("d", "display: block;"),
    ("db", "display: block;"),
    ("di", "display: inline;"),
    ("dib", "display: inline-block;"),
    ("df", "display: flex;"),
    ("dif", "display: inline-flex;"),
    ("dg", "display: grid;"),
    ("dn", "display: none;"),
    ("pos", "position: relative;"),
    ("posa", "position: absolute;"),
    ("posr", "position: relative;"),
    ("posf", "position: fixed;"),
    ("poss", "position: sticky;"),
    ("fl", "float: left;"),
    ("fr", "float: right;"),
    ("fdc", "flex-direction: column;"),
    ("fdr", "flex-direction: row;"),
    ("fww", "flex-wrap: wrap;"),
    ("jcc", "justify-content: center;"),
    ("jcsb", "justify-content: space-between;"),
    ("jcsa", "justify-content: space-around;"),
    ("jcfs", "justify-content: flex-start;"),
    ("jcfe", "justify-content: flex-end;"),
    ("aic", "align-items: center;"),
    ("aifs", "align-items: flex-start;"),
    ("aife", "align-items: flex-end;"),
    ("ais", "align-items: stretch;"),
    ("tac", "text-align: center;"),
    ("tal", "text-align: left;"),
    ("tar", "text-align: right;"),
    ("tdn", "text-decoration: none;"),
    ("tdu", "text-decoration: underline;"),
    ("ttu", "text-transform: uppercase;"),
    ("ttl", "text-transform: lowercase;"),
    ("fwb", "font-weight: bold;"),
    ("fwn", "font-weight: normal;"),
    ("fsi", "font-style: italic;"),
    ("ovh", "overflow: hidden;"),
    ("ova", "overflow: auto;"),
    ("cp", "cursor: pointer;"),
    ("bxz", "box-sizing: border-box;"),
    ("bxsz", "box-sizing: border-box;"),
    ("bdn", "border: none;"),
    ("lsn", "list-style: none;"),
    ("wsnw", "white-space: nowrap;"),
    ("usn", "user-select: none;"),
    ("pen", "pointer-events: none;"),
    ("trs", "transition: all 0.3s ease;"),
    ("ofc", "object-fit: cover;"),
    ("m:a", "margin: auto;"),
    ("ma", "margin: auto;"),
];

/// The values of `10-20`, `-5`, `1.5e`, `100p`: each with its unit.
fn css_numbers(value: &str, unitless: bool) -> Option<String> {
    let chars: Vec<char> = value.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let mut negative = false;
        if chars[i] == '-' {
            negative = true;
            i += 1;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
            i += 1;
        }
        if start == i {
            return None;
        }
        let number: String = chars[start..i].iter().collect();
        number.parse::<f64>().ok()?;
        let unit_start = i;
        while i < chars.len() && chars[i].is_ascii_alphabetic() {
            i += 1;
        }
        let unit: String = chars[unit_start..i].iter().collect();
        let unit = match unit.as_str() {
            "" if unitless || number.parse::<f64>().ok()? == 0.0 => "",
            "" => "px",
            "p" => "%",
            "e" => "em",
            "r" => "rem",
            "x" => "ex",
            "vw" | "vh" | "px" | "em" | "rem" | "fr" | "s" | "ms" | "ch" => unit.as_str(),
            _ => return None,
        };
        let number = if number.starts_with('.') {
            format!("0{number}")
        } else {
            number
        };
        out.push(format!("{}{number}{unit}", if negative { "-" } else { "" }));
        // Between two values, one `-`; a second makes the next negative.
        if i < chars.len() {
            if chars[i] != '-' {
                return None;
            }
            i += 1;
            if i >= chars.len() {
                return None;
            }
            if chars[i] != '-' && !chars[i].is_ascii_digit() && chars[i] != '.' {
                return None;
            }
        }
    }
    (!out.is_empty()).then(|| out.join(" "))
}

/// `#f` → `#fff`, `#e0` → `#e0e0e0`, `#abc` and `#aabbcc` as they are.
fn css_color(hex: &str) -> Option<String> {
    if hex.is_empty() || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let hex = hex.to_ascii_lowercase();
    Some(match hex.len() {
        1 => format!("#{}", hex.repeat(3)),
        2 => format!("#{}", hex.repeat(3)),
        3 | 4 | 6 | 8 => format!("#{hex}"),
        _ => return None,
    })
}

/// The CSS declaration of an abbreviation, if it is one.
pub fn css(abbreviation: &str) -> Option<Expansion> {
    let mut a = abbreviation.trim();
    let important = a.ends_with('!');
    if important {
        a = &a[..a.len() - 1];
    }
    let declaration = css_declaration(a)?;
    let text = if important {
        format!("{} !important;", declaration.trim_end_matches(';'))
    } else {
        declaration
    };
    let caret = text.chars().count();
    Some(Expansion { text, caret })
}

fn css_declaration(a: &str) -> Option<String> {
    if let Some((_, d)) = CSS_WORDS.iter().find(|(w, _)| *w == a) {
        return Some((*d).to_owned());
    }
    if let Some(at) = a.find('#') {
        let (name, hex) = a.split_at(at);
        let (_, property) = CSS_COLORS.iter().find(|(w, _)| *w == name)?;
        return Some(format!("{property}: {};", css_color(&hex[1..])?));
    }
    // The longest name that the rest of the abbreviation is a value for.
    let split = a
        .char_indices()
        .find(|(_, c)| c.is_ascii_digit() || *c == '-' || *c == '.')
        .map(|(i, _)| i)?;
    let (name, value) = a.split_at(split);
    let (_, property, unitless) = CSS_VALUES.iter().find(|(w, _, _)| *w == name)?;
    if value == "a" {
        return Some(format!("{property}: auto;"));
    }
    Some(format!("{property}: {};", css_numbers(value, *unitless)?))
}

/// Whether a `>` after `before` closes a tag: a `<` is open in it.
fn closes_a_tag(before: &str) -> bool {
    match (before.rfind('<'), before.rfind('>')) {
        (Some(open), Some(close)) => open > close,
        (Some(_), None) => true,
        _ => false,
    }
}

/// The abbreviation that ends at the end of `line` (what is before the
/// caret): back to a space, or to what cannot be in one.
pub fn abbreviation_before(line: &str, flavor: Flavor) -> Option<&str> {
    let mut depth_brace = 0i32;
    let mut depth_bracket = 0i32;
    let mut start = line.len();
    for (i, c) in line.char_indices().rev() {
        match c {
            '}' => depth_brace += 1,
            '{' => depth_brace -= 1,
            ']' => depth_bracket += 1,
            '[' => depth_bracket -= 1,
            _ => {}
        }
        if depth_brace < 0 || depth_bracket < 0 {
            break;
        }
        let inside = depth_brace > 0 || depth_bracket > 0;
        let stops = match flavor {
            Flavor::Css => c.is_whitespace() || matches!(c, '{' | ';' | '}' | '(' | ')'),
            _ => c.is_whitespace() || matches!(c, '<' | '"' | '\'' | '`' | '='),
        };
        if stops && !inside {
            break;
        }
        // The `>` that closes a tag written before: `<div>ul>li`.
        if c == '>' && !inside && flavor != Flavor::Css && closes_a_tag(&line[..i]) {
            break;
        }
        start = i;
    }
    let found = &line[start..];
    (!found.is_empty() && depth_brace == 0 && depth_bracket == 0).then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(a: &str) -> String {
        html(a, Flavor::Html, "  ", "").expect(a).text
    }

    #[test]
    fn elements_inside_and_beside() {
        assert_eq!(h("p"), "<p></p>");
        assert_eq!(
            h("ul>li.item$*3"),
            "<ul>\n  <li class=\"item1\"></li>\n  <li class=\"item2\"></li>\n  <li class=\"item3\"></li>\n</ul>"
        );
        assert_eq!(
            h("nav>a[href=#]{Home}+a{About}"),
            "<nav>\n  <a href=\"#\">Home</a>\n  <a href=\"\">About</a>\n</nav>"
        );
        assert_eq!(
            h("div#app.dark.big"),
            "<div id=\"app\" class=\"dark big\"></div>"
        );
        assert_eq!(
            h("div>p>span^h2"),
            "<div>\n  <p>\n    <span></span>\n  </p>\n  <h2></h2>\n</div>"
        );
        assert_eq!(
            h("(header>h1)+main"),
            "<header>\n  <h1></h1>\n</header>\n<main></main>"
        );
        assert_eq!(
            h("img+br+input"),
            "<img src=\"\" alt=\"\">\n<br>\n<input type=\"text\">"
        );
    }

    #[test]
    fn tags_left_out_are_guessed_and_numbers_padded() {
        assert_eq!(h(".card"), "<div class=\"card\"></div>");
        assert_eq!(h("ul>.x"), "<ul>\n  <li class=\"x\"></li>\n</ul>");
        assert_eq!(
            h("table>.row*2>.cell"),
            "<table>\n  <tr class=\"row\">\n    <td class=\"cell\"></td>\n  </tr>\n  <tr class=\"row\">\n    <td class=\"cell\"></td>\n  </tr>\n</table>"
        );
        assert_eq!(h("p.i$$*2"), "<p class=\"i01\"></p>\n<p class=\"i02\"></p>");
        assert_eq!(h("p{Item $}*2"), "<p>Item 1</p>\n<p>Item 2</p>");
        assert_eq!(
            h("input[type=checkbox checked]"),
            "<input type=\"text\" type=\"checkbox\" checked>"
                .replace(" type=\"text\" type=\"checkbox\"", " type=\"checkbox\"")
        );
    }

    #[test]
    fn jsx_and_the_caret() {
        let e = html("label.l+input", Flavor::Jsx, "  ", "").unwrap();
        assert_eq!(
            e.text,
            "<label className=\"l\" htmlFor=\"\"></label>\n<input type=\"text\" />"
        );
        // The caret goes in the first empty place: the value of htmlFor.
        assert_eq!(&e.text[..e.caret], "<label className=\"l\" htmlFor=\"");
        let e = html("ul>li", Flavor::Html, "\t", "    ").unwrap();
        assert_eq!(e.text, "<ul>\n    \t<li></li>\n    </ul>");
        let before: String = e.text.chars().take(e.caret).collect();
        assert_eq!(before, "<ul>\n    \t<li>");
        let page = html("!", Flavor::Html, "  ", "").unwrap();
        assert!(page.text.starts_with("<!DOCTYPE html>"));
        let before: String = page.text.chars().take(page.caret).collect();
        assert!(before.ends_with("<body>\n  "));
    }

    #[test]
    fn a_plain_word_or_a_broken_abbreviation_stays() {
        assert_eq!(html("hello", Flavor::Html, "  ", ""), None);
        assert_eq!(html("ul>", Flavor::Html, "  ", ""), None);
        assert_eq!(html("a[href", Flavor::Html, "  ", ""), None);
        assert_eq!(html("p*0", Flavor::Html, "  ", ""), None);
        assert!(html("my-widget.x", Flavor::Html, "  ", "").is_some());
        assert_eq!(html("$a->b", Flavor::Html, "  ", ""), None);
        assert_eq!(html("2>1", Flavor::Html, "  ", ""), None);
        assert_eq!(html("file.txt", Flavor::Html, "  ", ""), None);
        assert_eq!(html("text", Flavor::Html, "  ", ""), None);
        assert!(html("Button.primary", Flavor::Jsx, "  ", "").is_some());
        assert!(html("svg>circle+path+use", Flavor::Html, "  ", "").is_some());
    }

    #[test]
    fn css_declarations() {
        let c = |a: &str| css(a).map(|e| e.text);
        assert_eq!(c("m10").as_deref(), Some("margin: 10px;"));
        assert_eq!(c("m0").as_deref(), Some("margin: 0;"));
        assert_eq!(c("p10-20").as_deref(), Some("padding: 10px 20px;"));
        assert_eq!(c("m-5").as_deref(), Some("margin: -5px;"));
        assert_eq!(c("m10--5").as_deref(), Some("margin: 10px -5px;"));
        assert_eq!(c("w100p").as_deref(), Some("width: 100%;"));
        assert_eq!(c("fz1.5r").as_deref(), Some("font-size: 1.5rem;"));
        assert_eq!(c("lh1.5").as_deref(), Some("line-height: 1.5;"));
        assert_eq!(c("z10").as_deref(), Some("z-index: 10;"));
        assert_eq!(c("op.5").as_deref(), Some("opacity: 0.5;"));
        assert_eq!(c("c#f").as_deref(), Some("color: #fff;"));
        assert_eq!(c("bgc#E0").as_deref(), Some("background-color: #e0e0e0;"));
        assert_eq!(c("df").as_deref(), Some("display: flex;"));
        assert_eq!(
            c("jcsb").as_deref(),
            Some("justify-content: space-between;")
        );
        assert_eq!(c("ma").as_deref(), Some("margin: auto;"));
        assert_eq!(
            c("posa!").as_deref(),
            Some("position: absolute !important;")
        );
        assert_eq!(c("color"), None);
        assert_eq!(c("m10q"), None);
        assert_eq!(c("c#xyz"), None);
    }

    #[test]
    fn the_abbreviation_before_the_caret() {
        assert_eq!(
            abbreviation_before("  ul>li*3", Flavor::Html),
            Some("ul>li*3")
        );
        assert_eq!(
            abbreviation_before("<div>a[title=\"two words\"]", Flavor::Html),
            Some("a[title=\"two words\"]")
        );
        assert_eq!(
            abbreviation_before("<p class=\"x\">ul>li", Flavor::Html),
            Some("ul>li")
        );
        assert_eq!(
            abbreviation_before("x p{Hello world}", Flavor::Html),
            Some("p{Hello world}")
        );
        assert_eq!(abbreviation_before("  ", Flavor::Html), None);
        assert_eq!(abbreviation_before(".a { m10", Flavor::Css), Some("m10"));
        assert_eq!(abbreviation_before("color:red;df", Flavor::Css), Some("df"));
    }
}
