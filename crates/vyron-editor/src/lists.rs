//! The lists of Markdown: what a new line after an item starts with.

/// An item of a list, read from the start of its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The spaces before the marker.
    pub indent: String,
    /// Whether nothing follows the marker.
    pub empty: bool,
    /// What the next line starts with: the same marker, the next number,
    /// an unchecked box.
    pub next: String,
}

/// The item that `line` starts, if it does: `- `, `* `, `+ `, `1. `, `1) `,
/// each with a task box `[ ] ` or not, and quotes `> `.
pub fn item(line: &str) -> Option<Item> {
    let indent: String = line
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let rest = &line[indent.len()..];
    let (marker, after) = if let Some(after) = rest
        .strip_prefix("- ")
        .or_else(|| rest.strip_prefix("* "))
        .or_else(|| rest.strip_prefix("+ "))
    {
        (rest[..2].to_owned(), after)
    } else if let Some(after) = rest.strip_prefix("> ") {
        ("> ".to_owned(), after)
    } else {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() || digits.len() > 9 {
            return None;
        }
        let tail = &rest[digits.len()..];
        let sign = tail.chars().next().filter(|c| matches!(c, '.' | ')'))?;
        let after = tail[1..].strip_prefix(' ')?;
        let n: u64 = digits.parse().ok()?;
        (format!("{}{sign} ", n + 1), after)
    };
    let task = ["[ ] ", "[x] ", "[X] "]
        .iter()
        .find_map(|b| after.strip_prefix(b));
    let (next, content) = match task {
        Some(content) => (format!("{indent}{marker}[ ] "), content),
        None => (format!("{indent}{marker}"), after),
    };
    Some(Item {
        empty: content.trim().is_empty(),
        indent,
        next,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_item_follows_the_list() {
        assert_eq!(item("- milk").unwrap().next, "- ");
        assert_eq!(item("  * eggs").unwrap().next, "  * ");
        assert_eq!(item("9. nine").unwrap().next, "10. ");
        assert_eq!(item("3) three").unwrap().next, "4) ");
        assert_eq!(item("- [x] done").unwrap().next, "- [ ] ");
        assert_eq!(item("> quoted").unwrap().next, "> ");
        assert!(item("- ").unwrap().empty);
        assert!(item("1. [ ] ").unwrap().empty);
        assert!(!item("- a").unwrap().empty);
        assert_eq!(item("    - deep").unwrap().indent, "    ");
        for not in ["plain text", "-dash", "2024 was", "1.5 times", "", "#"] {
            assert!(item(not).is_none(), "{not}");
        }
    }
}
