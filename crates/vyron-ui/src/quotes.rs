//! Toggle Quotes: the string at the caret written again with the next
//! kind of quote its language allows, `"…"` → `'…'` → `` `…` ``, its
//! escapes moved with it.

use crate::workbench::Workbench;
use vyron_core::Language;
use vyron_core::log::Level;

/// The quotes a language takes for its strings, in the order they turn.
/// None where a quote means something else (a character in Rust, C or
/// Java), or where a string has one kind only (Rythme, JSON).
pub fn quotes_of(language: Language) -> &'static [char] {
    use Language as L;
    match language {
        L::JavaScript | L::TypeScript | L::Vue | L::Svelte | L::Astro => &['"', '\'', '`'],
        L::Go => &['"', '`'],
        L::Rust
        | L::Cpp
        | L::CSharp
        | L::Java
        | L::Swift
        | L::Kotlin
        | L::Zig
        | L::ObjectiveC
        | L::OCaml
        | L::FSharp
        | L::Haskell
        | L::Scala
        | L::Elm
        | L::Gleam
        | L::Odin
        | L::Crystal
        | L::Julia
        | L::Nim
        | L::Glsl
        | L::Hlsl
        | L::Wgsl
        | L::Erlang
        | L::Clojure
        | L::Lisp
        | L::Pascal
        | L::Ada
        | L::Rythme
        | L::Json => &[],
        _ => &['"', '\''],
    }
}

/// A string found on a line: where its quotes are, and which.
#[derive(Debug, PartialEq, Eq)]
pub struct Quoted {
    pub open: usize,
    pub close: usize,
    pub quote: char,
}

/// The string of `line` around `caret` (on a quote counts), quoted with
/// one of `quotes`. Strings of three quotes are left: their quotes do not
/// turn one by one.
pub fn string_at(line: &[char], caret: usize, quotes: &[char]) -> Option<Quoted> {
    let mut i = 0;
    while i < line.len() {
        let c = line[i];
        if !quotes.contains(&c) {
            i += 1;
            continue;
        }
        let triple = line.get(i + 1) == Some(&c) && line.get(i + 2) == Some(&c);
        let mut j = if triple { i + 3 } else { i + 1 };
        let mut close = None;
        while j < line.len() {
            if line[j] == '\\' {
                j += 2;
                continue;
            }
            if line[j] == c {
                let ends = !triple || (line.get(j + 1) == Some(&c) && line.get(j + 2) == Some(&c));
                if ends {
                    close = Some(if triple { j + 2 } else { j });
                    break;
                }
            }
            j += 1;
        }
        // Not closed on the line: nothing after it is a string we know.
        let close = close?;
        if (i..=close + 1).contains(&caret) && !(caret == close + 1 && line.get(caret) == Some(&c))
        {
            return (!triple).then_some(Quoted {
                open: i,
                close,
                quote: c,
            });
        }
        i = close + 1;
    }
    None
}

/// The inside of a string quoted with `from`, to be quoted with `to`:
/// `\from` needs its backslash no more, `to` needs one now.
pub fn requoted(inner: &[char], from: char, to: char) -> String {
    let mut out = String::with_capacity(inner.len() + 2);
    let mut i = 0;
    while i < inner.len() {
        let c = inner[i];
        if c == '\\' && i + 1 < inner.len() {
            let next = inner[i + 1];
            if next == from && from != to {
                out.push(next);
            } else {
                out.push(c);
                out.push(next);
            }
            i += 2;
            continue;
        }
        if c == to {
            out.push('\\');
        }
        out.push(c);
        i += 1;
    }
    out
}

impl Workbench {
    /// Turns the quotes of the string at the caret to the next kind.
    pub(crate) fn toggle_quotes(&mut self) {
        let t = self.strings();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        let quotes = quotes_of(d.language);
        if quotes.len() < 2 {
            self.say(Level::Info, t.quotes_not_here.to_owned());
            return;
        }
        let at = d.buffer.selection().head;
        let rope = d.buffer.rope();
        let line_start = rope.line_to_char(rope.char_to_line(at));
        let line: Vec<char> = rope
            .line(rope.char_to_line(at))
            .chars()
            .take_while(|c| *c != '\n' && *c != '\r')
            .collect();
        let Some(q) = string_at(&line, at - line_start, quotes) else {
            self.say(Level::Info, t.quotes_none.to_owned());
            return;
        };
        let next = quotes
            .iter()
            .position(|c| *c == q.quote)
            .map_or(quotes[0], |k| quotes[(k + 1) % quotes.len()]);
        let inner = requoted(&line[q.open + 1..q.close], q.quote, next);
        let new = format!("{next}{inner}{next}");
        let (start, end) = (line_start + q.open, line_start + q.close + 1);
        // The caret stays where it was in the string, or on its end.
        let caret = at.min(start + new.chars().count());
        d.buffer.replace_with_caret(start..end, &new, caret - start);
        d.view.scroll_to_caret = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    const JS: &[char] = &['"', '\'', '`'];

    #[test]
    fn the_string_around_the_caret() {
        let line = chars(r#"call("a", 'b\'c', x)"#);
        let at = |n| string_at(&line, n, JS);
        assert_eq!(
            at(6),
            Some(Quoted {
                open: 5,
                close: 7,
                quote: '"'
            })
        );
        assert_eq!(at(5).map(|q| q.open), Some(5), "on the opening quote");
        assert_eq!(at(8).map(|q| q.open), Some(5), "just after the closing one");
        assert_eq!(
            at(12).map(|q| (q.open, q.close)),
            Some((10, 15)),
            "escape kept inside"
        );
        assert_eq!(at(18), None, "outside");
        assert_eq!(at(1), None);
        // Three quotes: left alone; unclosed: nothing.
        assert_eq!(string_at(&chars(r#"x = """doc""""#), 6, &['"', '\'']), None);
        assert_eq!(string_at(&chars("say('hi"), 5, JS), None);
    }

    #[test]
    fn escapes_move_with_the_quotes() {
        assert_eq!(
            requoted(&chars(r#"it's "Nora""#), '"', '\''),
            r#"it\'s "Nora""#
        );
        assert_eq!(requoted(&chars(r#"it\'s"#), '\'', '`'), "it's");
        assert_eq!(requoted(&chars(r#"a\nb"#), '"', '\''), r#"a\nb"#);
        assert_eq!(requoted(&chars(r#"say \"hi\""#), '"', '\''), r#"say "hi""#);
    }

    #[test]
    fn languages_have_their_quotes() {
        assert_eq!(quotes_of(Language::TypeScript), JS);
        assert_eq!(quotes_of(Language::Python), &['"', '\'']);
        assert!(quotes_of(Language::Rust).is_empty());
        assert!(quotes_of(Language::Rythme).is_empty());
        assert!(quotes_of(Language::Json).is_empty());
    }
}
