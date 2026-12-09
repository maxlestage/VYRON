//! The tags of HTML, XML and JSX as they are typed: `>` after `<div class="a"`
//! writes `</div>` after the caret, `</` finishes the closest tag left open,
//! and the name of a tag changed changes the name of its pair.

use std::ops::Range;

/// The elements of HTML that never close.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr", "!doctype",
];

/// Whether a character can be in the name of a tag.
pub fn name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.')
}

/// The tag being written at the end of `before` (the text before the caret),
/// with its name, when a `>` typed now would end it: `<div class="a"` →
/// `div`. None for a closing tag, a tag ending with `/`, or a void element
/// in HTML (in XML and JSX, every tag closes).
pub fn opening_at_end(before: &str, html: bool) -> Option<String> {
    let open = last_open_bracket(before)?;
    if !html && after_a_name(before, open) {
        return None;
    }
    let inside = &before[open + 1..];
    if inside.starts_with(['/', '!', '?']) || inside.trim_end().ends_with('/') {
        return None;
    }
    let name: String = inside.chars().take_while(|c| name_char(*c)).collect();
    if name.is_empty() || !name.starts_with(|c: char| c.is_alphabetic()) {
        return None;
    }
    // After the name: nothing, or a space and attributes.
    let rest = &inside[name.len()..];
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    if html && VOID.contains(&name.to_ascii_lowercase().as_str()) {
        return None;
    }
    Some(name)
}

/// The `<` that opens the tag the end of the text is in: none if a `>` came
/// after it, outside quotes and braces.
fn last_open_bracket(before: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    let mut braces = 0i32;
    let mut open = None;
    for (i, c) in before.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') if open.is_some() => quote = Some(c),
            (None, '{') if open.is_some() => braces += 1,
            (None, '}') if open.is_some() => braces -= 1,
            (None, '<') if braces <= 0 => {
                open = Some(i);
                braces = 0;
            }
            (None, '>') if braces <= 0 => open = None,
            _ => {}
        }
    }
    // A `<` followed by a space or a digit is a comparison, not a tag.
    let open = open?;
    let next = before[open + 1..].chars().next();
    if next.is_some_and(|c| c.is_whitespace() || c.is_ascii_digit() || c == '=') {
        return None;
    }
    // Inside a quoted value or an expression, `>` is text.
    if quote.is_some() || braces > 0 {
        return None;
    }
    Some(open)
}

/// Whether the `<` at `at` follows a name: `Array<string>` is a generic
/// type in TypeScript, not a tag.
fn after_a_name(text: &str, at: usize) -> bool {
    text[..at]
        .chars()
        .next_back()
        .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | ')' | ']'))
}

/// A tag read in a text: where its name is (in bytes), and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Tag {
    name: Range<usize>,
    closing: bool,
    /// The whole tag, from `<` to `>` included.
    whole: Range<usize>,
}

/// The tags of a text that open or close an element, in order (the void
/// elements, the tags closed by `/>`, the comments and the text of the
/// scripts left out). The second value: a script or a style still open at
/// the end, its name.
fn scan(text: &str, html: bool) -> (Vec<Tag>, Option<Range<usize>>) {
    let mut tags = Vec::new();
    let mut from = 0;
    while let Some(found) = text[from..].find('<') {
        let at = from + found;
        from = at + 1;
        if !html && after_a_name(text, at) {
            continue;
        }
        let rest = &text[from..];
        if let Some(after) = rest.strip_prefix("!--") {
            match after.find("-->") {
                Some(end) => from += 3 + end + 3,
                None => break,
            }
            continue;
        }
        let closing = rest.starts_with('/');
        let start = from + usize::from(closing);
        let body = &text[start..];
        let len: usize = body
            .chars()
            .take_while(|c| name_char(*c))
            .map(char::len_utf8)
            .sum();
        let name = &body[..len];
        if name.is_empty() || !name.starts_with(|c: char| c.is_alphabetic()) {
            continue;
        }
        // The end of the tag, past its attributes; a tag being typed ends
        // the text.
        let Some(end) = tag_end(&body[len..]) else {
            break;
        };
        let inside = &body[..len + end];
        from = start + len + end + 1;
        let lower = name.to_ascii_lowercase();
        if closing {
            tags.push(Tag {
                name: start..start + len,
                closing: true,
                whole: at..from,
            });
        } else if !inside.ends_with('/') && !(html && VOID.contains(&lower.as_str())) {
            tags.push(Tag {
                name: start..start + len,
                closing: false,
                whole: at..from,
            });
            // The text of a script or a style is not HTML.
            if html && (lower == "script" || lower == "style") {
                let close = format!("</{lower}");
                match text[from..].to_ascii_lowercase().find(&close) {
                    Some(i) => from += i,
                    None => return (tags, Some(start..start + len)),
                }
            }
        }
    }
    (tags, None)
}

/// The closest tag left open in `before`, to finish when `</` is typed.
pub fn unclosed(before: &str, html: bool) -> Option<String> {
    let (tags, script) = scan(before, html);
    if let Some(name) = script {
        return Some(before[name].to_owned());
    }
    let mut stack: Vec<&str> = Vec::new();
    for tag in &tags {
        let name = &before[tag.name.clone()];
        if !tag.closing {
            stack.push(name);
        } else if let Some(i) = stack.iter().rposition(|n| *n == name) {
            stack.truncate(i);
        }
    }
    stack.pop().map(str::to_owned)
}

/// The name of the tag at `at` (a byte of `text`: in the name, or just
/// after it), and the name of the tag it pairs with: the closing tag of an
/// opening one, or the other way round.
pub fn partner(text: &str, at: usize, html: bool) -> Option<(Range<usize>, Range<usize>)> {
    let (tags, _) = scan(text, html);
    let here = tags
        .iter()
        .position(|t| t.name.start <= at && at <= t.name.end)?;
    // Each opening tag with its closing one, the names the same.
    let mut stack: Vec<usize> = Vec::new();
    for (i, tag) in tags.iter().enumerate() {
        if !tag.closing {
            stack.push(i);
            continue;
        }
        let name = &text[tag.name.clone()];
        let Some(k) = stack
            .iter()
            .rposition(|&o| &text[tags[o].name.clone()] == name)
        else {
            continue;
        };
        let open = stack[k];
        stack.truncate(k);
        if open == here || i == here {
            let other = if open == here { i } else { open };
            return Some((tags[here].name.clone(), tags[other].name.clone()));
        }
    }
    None
}

/// An element of a text: its opening tag and its closing tag, whole (from
/// `<` to `>`), in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    /// The opening tag.
    pub open: Range<usize>,
    /// The closing tag.
    pub close: Range<usize>,
}

/// Each element of a text with its two tags, in the order they close.
fn elements(text: &str, html: bool) -> Vec<Element> {
    let (tags, _) = scan(text, html);
    let mut stack: Vec<usize> = Vec::new();
    let mut out = Vec::new();
    for (i, tag) in tags.iter().enumerate() {
        if !tag.closing {
            stack.push(i);
            continue;
        }
        let name = &text[tag.name.clone()];
        if let Some(k) = stack
            .iter()
            .rposition(|&o| &text[tags[o].name.clone()] == name)
        {
            out.push(Element {
                open: tags[stack[k]].whole.clone(),
                close: tags[i].whole.clone(),
            });
            stack.truncate(k);
        }
    }
    out
}

/// The closest element around `at` (a byte of `text`), its tags included.
pub fn element_around(text: &str, at: usize, html: bool) -> Option<Element> {
    elements(text, html)
        .into_iter()
        .filter(|e| e.open.start <= at && at <= e.close.end)
        .min_by_key(|e| e.close.end - e.open.start)
}

/// Where the caret goes to reach the other tag of a pair: from inside or
/// beside a tag, the name of its partner; from the text of an element, the
/// name of its opening tag. A byte of `text`.
pub fn matching_tag(text: &str, at: usize, html: bool) -> Option<usize> {
    let all = elements(text, html);
    let name = |r: &Range<usize>| r.start + 1 + usize::from(text[r.clone()].starts_with("</"));
    // On a tag (or just after it): its partner. The closest pair wins.
    let on = |r: &Range<usize>| r.start < at && at <= r.end || r.start == at;
    let mut best: Option<(usize, usize)> = None;
    for e in &all {
        let target = if on(&e.open) {
            Some(name(&e.close))
        } else if on(&e.close) {
            Some(name(&e.open))
        } else {
            None
        };
        if let Some(t) = target {
            let size = e.close.end - e.open.start;
            if best.is_none_or(|(s, _)| size < s) {
                best = Some((size, t));
            }
        }
    }
    if let Some((_, t)) = best {
        return Some(t);
    }
    element_around(text, at, html).map(|e| name(&e.open))
}

/// Where the `>` that ends a tag is, past quoted values and braces.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    let mut braces = 0i32;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '{') => braces += 1,
            (None, '}') => braces -= 1,
            (None, '>') if braces <= 0 => return Some(i),
            (None, '<') if braces <= 0 => return None,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_element_around_and_the_tag_that_matches() {
        let text = "<ul>\n  <li class=\"a\">Nora <b>Petit</b></li>\n</ul>";
        let at = text.find("Nora").unwrap();
        let e = element_around(text, at, true).unwrap();
        assert_eq!(&text[e.open.clone()], "<li class=\"a\">");
        assert_eq!(&text[e.close.clone()], "</li>");
        // In <b>: the closest one.
        let e = element_around(text, text.find("Petit").unwrap(), true).unwrap();
        assert_eq!(&text[e.open], "<b>");
        // From the name of a tag to the name of its partner, and back.
        let li = text.find("li").unwrap();
        let close = matching_tag(text, li + 1, true).unwrap();
        assert_eq!(&text[close..close + 2], "li");
        assert_eq!(&text[close - 2..close], "</");
        assert_eq!(matching_tag(text, close, true), Some(li));
        // From the text of an element: its opening tag; just after a tag,
        // its partner.
        assert_eq!(matching_tag(text, at + 2, true), Some(li));
        assert_eq!(matching_tag(text, at, true), Some(close));
        // Void elements and tags closed by `/>` pair with nothing.
        assert_eq!(element_around("<br><img src=a/>", 2, true), None);
    }

    #[test]
    fn the_tag_a_greater_than_sign_ends() {
        assert_eq!(opening_at_end("<div", true).as_deref(), Some("div"));
        assert_eq!(
            opening_at_end("x <a href=\"/a>b\" class='c'", true).as_deref(),
            Some("a")
        );
        assert_eq!(
            opening_at_end("<Button onClick={() => go(a > b)}", false).as_deref(),
            Some("Button")
        );
        assert_eq!(opening_at_end("<my-card", true).as_deref(), Some("my-card"));
        assert_eq!(opening_at_end("<br", true), None);
        assert_eq!(opening_at_end("<br", false).as_deref(), Some("br"));
        assert_eq!(opening_at_end("<img src=\"a\" /", true), None);
        assert_eq!(opening_at_end("</div", true), None);
        assert_eq!(opening_at_end("<!-- a", true), None);
        assert_eq!(opening_at_end("<div>", true), None);
        assert_eq!(opening_at_end("if (a < b", false), None);
        assert_eq!(opening_at_end("a <b", false).as_deref(), Some("b"));
        assert_eq!(opening_at_end("x <= y", false), None);
        assert_eq!(opening_at_end("<div class=\"a", true), None);
        assert_eq!(opening_at_end("<B x={a", false), None);
        assert_eq!(opening_at_end("let a: Array<string", false), None);
        assert_eq!(
            opening_at_end("return <Card", false).as_deref(),
            Some("Card")
        );
    }

    #[test]
    fn a_tag_and_its_pair() {
        let text = "<div>\n  <div class=\"a\"><br>x</div>\n  <!-- <div> -->\n</div>";
        let p =
            |at: usize| partner(text, at, true).map(|(a, b)| (&text[a], &text[b.clone()], b.start));
        // The caret in the first name, at its start or its end.
        let last = text.rfind("</div>").unwrap() + 2;
        assert_eq!(p(1), Some(("div", "div", last)));
        assert_eq!(p(4), Some(("div", "div", last)));
        // From the closing tag, back to its opening one.
        assert_eq!(p(last + 1), Some(("div", "div", 1)));
        let inner = text.find("</div>").unwrap() + 2;
        assert_eq!(p(9).map(|x| x.2), Some(inner));
        // Not in a name.
        assert_eq!(p(0), None);
        assert_eq!(partner("<p>a", 1, true), None);
        let jsx = "<Card>{list.map(x => <Item key={x} />)}</Card>";
        let (a, b) = partner(jsx, 3, false).unwrap();
        assert_eq!((&jsx[a], &jsx[b.clone()]), ("Card", "Card"));
        assert_eq!(b.start, jsx.rfind("Card").unwrap());
    }

    #[test]
    fn the_tag_left_open_is_finished() {
        assert_eq!(unclosed("<ul>\n  <li>One", true).as_deref(), Some("li"));
        assert_eq!(
            unclosed("<ul>\n  <li>One</li>\n", true).as_deref(),
            Some("ul")
        );
        assert_eq!(
            unclosed("<div><br><img src=\"a\"><input/>", true).as_deref(),
            Some("div")
        );
        assert_eq!(
            unclosed("<p a=\"x>y\">t<!-- <b> --><i>", true).as_deref(),
            Some("i")
        );
        assert_eq!(
            unclosed("<body><script>if (a<b && c>d) {}</script>", true).as_deref(),
            Some("body")
        );
        assert_eq!(
            unclosed("<View><Text>{a > b}", false).as_deref(),
            Some("Text")
        );
        assert_eq!(unclosed("<a></a>", true), None);
        assert_eq!(
            unclosed("<List>{useState<number>(0)}<Map<string, number>>", false).as_deref(),
            Some("List")
        );
        assert_eq!(unclosed("text", true), None);
    }
}
