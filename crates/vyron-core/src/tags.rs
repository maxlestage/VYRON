//! The tags of HTML, XML and JSX as they are typed: `>` after `<div class="a"`
//! writes `</div>` after the caret, `</` finishes the closest tag left open.

/// The elements of HTML that never close.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr", "!doctype",
];

/// Whether a character can be in the name of a tag.
fn name_char(c: char) -> bool {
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

/// The closest tag left open in `before`, to finish when `</` is typed.
pub fn unclosed(before: &str, html: bool) -> Option<String> {
    let mut stack: Vec<String> = Vec::new();
    let mut rest = before;
    while let Some(at) = rest.find('<') {
        let generic = !html && after_a_name(rest, at);
        rest = &rest[at + 1..];
        if generic {
            continue;
        }
        if let Some(after) = rest.strip_prefix("!--") {
            let end = after.find("-->")?;
            rest = &after[end + 3..];
            continue;
        }
        let closing = rest.starts_with('/');
        let body = rest.trim_start_matches('/');
        let name: String = body.chars().take_while(|c| name_char(*c)).collect();
        if name.is_empty() || !name.starts_with(|c: char| c.is_alphabetic()) {
            continue;
        }
        // The end of the tag, past its attributes.
        let Some(end) = tag_end(&body[name.len()..]) else {
            // The tag being typed (`</` is at the very end).
            break;
        };
        let tag = &body[..name.len() + end];
        rest = &body[name.len() + end + 1..];
        let lower = name.to_ascii_lowercase();
        if closing {
            if let Some(i) = stack.iter().rposition(|n| *n == name) {
                stack.truncate(i);
            }
        } else if !tag.ends_with('/') && !(html && VOID.contains(&lower.as_str())) {
            // The text of a script or a style is not HTML.
            if html && (lower == "script" || lower == "style") {
                let close = format!("</{lower}");
                match rest.to_ascii_lowercase().find(&close) {
                    Some(i) => {
                        rest = &rest[i..];
                        stack.push(name);
                        continue;
                    }
                    None => return Some(name),
                }
            }
            stack.push(name);
        }
    }
    stack.pop()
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
