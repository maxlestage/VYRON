//! Toggle the value at the caret: `true` becomes `false`, `yes` `no`,
//! `left` `right`, `&&` `||`, `==` `!=`… and back again, in the case it
//! was written in (`True`, `TRUE`).

use crate::workbench::Workbench;
use vyron_core::log::Level;

/// Words and their opposite; each goes both ways.
const WORDS: &[(&str, &str)] = &[
    ("true", "false"),
    ("yes", "no"),
    ("on", "off"),
    ("enable", "disable"),
    ("enabled", "disabled"),
    ("show", "hide"),
    ("shown", "hidden"),
    ("visible", "invisible"),
    ("open", "close"),
    ("opened", "closed"),
    ("start", "stop"),
    ("first", "last"),
    ("left", "right"),
    ("top", "bottom"),
    ("up", "down"),
    ("min", "max"),
    ("minimum", "maximum"),
    ("public", "private"),
    ("let", "const"),
    ("and", "or"),
    ("before", "after"),
    ("width", "height"),
    ("get", "set"),
    ("add", "remove"),
    ("push", "pop"),
    ("in", "out"),
    ("inner", "outer"),
    ("horizontal", "vertical"),
    ("row", "column"),
    ("light", "dark"),
    ("asc", "desc"),
    ("increase", "decrease"),
    ("prev", "next"),
    ("previous", "following"),
    ("success", "failure"),
    ("allow", "deny"),
    ("read", "write"),
    ("lock", "unlock"),
    ("valid", "invalid"),
];

/// Operators and their opposite, the longest first.
const OPERATORS: &[(&str, &str)] = &[
    ("===", "!=="),
    ("==", "!="),
    ("&&", "||"),
    ("<=", ">="),
    ("+=", "-="),
    ("++", "--"),
];

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The opposite of a word, written in its case: `true`, `True`, `TRUE`.
fn opposite_word(word: &str) -> Option<String> {
    let lower = word.to_lowercase();
    let other = WORDS.iter().find_map(|(a, b)| {
        if *a == lower {
            Some(*b)
        } else if *b == lower {
            Some(*a)
        } else {
            None
        }
    })?;
    let mut chars = word.chars();
    let first = chars.next()?;
    let rest: String = chars.collect();
    if word == lower {
        Some(other.to_owned())
    } else if word.chars().count() > 1 && word == word.to_uppercase() {
        Some(other.to_uppercase())
    } else if first.is_uppercase() && rest == rest.to_lowercase() {
        let mut o = other.chars();
        let head: String = o.next()?.to_uppercase().collect();
        Some(head + o.as_str())
    } else {
        // `tRUE`: no case to follow.
        None
    }
}

fn opposite_operator(op: &str) -> Option<&'static str> {
    OPERATORS.iter().find_map(|(a, b)| {
        if *a == op {
            Some(*b)
        } else if *b == op {
            Some(*a)
        } else {
            None
        }
    })
}

/// What to replace in a line, for a caret at column `at` or the columns
/// `selected`: the columns and the new text.
pub fn toggled(
    line: &[char],
    at: usize,
    selected: Option<(usize, usize)>,
) -> Option<(usize, usize, String)> {
    if let Some((a, b)) = selected {
        let text: String = line[a..b].iter().collect();
        let new = opposite_word(&text).or_else(|| opposite_operator(&text).map(str::to_owned))?;
        return Some((a, b, new));
    }
    // The word around the caret, or the one that ends at it.
    let mut start = at.min(line.len());
    while start > 0 && is_word(line[start - 1]) {
        start -= 1;
    }
    let mut end = at.min(line.len());
    while end < line.len() && is_word(line[end]) {
        end += 1;
    }
    if start < end {
        let word: String = line[start..end].iter().collect();
        if let Some(new) = opposite_word(&word) {
            return Some((start, end, new));
        }
    }
    // An operator the caret touches, the longest first.
    for (a, b) in OPERATORS {
        for op in [a, b] {
            let n = op.chars().count();
            let from = at.saturating_sub(n);
            for s in from..=at.min(line.len().saturating_sub(n)) {
                let here: String = line[s..s + n].iter().collect();
                if here == **op {
                    // Not a piece of a longer operator: `!=` of `!==`.
                    let longer = |c: Option<&char>| c.is_some_and(|c| "=!&|<>+-".contains(*c));
                    if longer(s.checked_sub(1).and_then(|i| line.get(i))) || longer(line.get(s + n))
                    {
                        continue;
                    }
                    let new = opposite_operator(op)?;
                    return Some((s, s + n, new.to_owned()));
                }
            }
        }
    }
    None
}

impl Workbench {
    /// Toggles the value at each caret: `true`/`false`, `&&`/`||`…
    pub(crate) fn toggle_value(&mut self) {
        let t = self.strings();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        if d.buffer.rewrite_at_carets(&toggled) == 0 {
            self.say(Level::Info, t.toggle_nothing.to_owned());
            return;
        }
        d.view.scroll_to_caret = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> String {
        let at = text.find('|').expect("a caret");
        let line: Vec<char> = text.replace('|', "").chars().collect();
        let at = text[..at].chars().count();
        match toggled(&line, at, None) {
            Some((a, b, new)) => {
                let mut out: String = line[..a].iter().collect();
                out.push_str(&new);
                out.extend(&line[b..]);
                out
            }
            None => String::new(),
        }
    }

    #[test]
    fn words_go_to_their_opposite_in_their_case() {
        assert_eq!(run("debug = tr|ue;"), "debug = false;");
        assert_eq!(run("DEBUG=False|"), "DEBUG=True");
        assert_eq!(run("align: |LEFT"), "align: RIGHT");
        assert_eq!(run("ok: yes|"), "ok: no");
        assert_eq!(run("let| x = 1;"), "const x = 1;");
        // Not a whole word of the list, nor a case to follow.
        assert_eq!(run("isVis|ible"), "");
        assert_eq!(run("tR|UE"), "");
    }

    #[test]
    fn operators_too() {
        assert_eq!(run("if a =|= b"), "if a != b");
        assert_eq!(run("if a !=|= b"), "if a === b");
        assert_eq!(run("a &|& b"), "a || b");
        assert_eq!(run("a |>= b"), "a <= b");
        assert_eq!(run("i++|;"), "i--;");
        assert_eq!(run("x | y"), "");
    }

    #[test]
    fn a_selection_is_toggled_whole() {
        let line: Vec<char> = "a == b".chars().collect();
        assert_eq!(
            toggled(&line, 4, Some((2, 4))),
            Some((2, 4, "!=".to_owned()))
        );
        let line: Vec<char> = "Nora".chars().collect();
        assert_eq!(toggled(&line, 4, Some((0, 4))), None);
    }
}
