//! Comments, of lines and of blocks.

use super::*;

impl Buffer {
    /// Comments the selected lines with `prefix` (`//`, `#`…), or removes
    /// the comment when every one of them has it. Blank lines are left alone.
    fn toggle_comment_one(&mut self, prefix: &str) {
        let (first, last) = self.selected_lines();
        let lines: Vec<String> = (first..=last).map(|l| self.rope.line(l)).collect();
        let blank = |l: &String| l.trim().is_empty();
        let indent_of = |l: &String| l.chars().take_while(|c| *c == ' ' || *c == '\t').count();
        let Some(column) = lines.iter().filter(|l| !blank(l)).map(indent_of).min() else {
            return;
        };
        let uncomment = lines
            .iter()
            .filter(|l| !blank(l))
            .all(|l| l.trim_start().starts_with(prefix));
        let plen = prefix.chars().count();
        // For each line: where its text moved, and by how much.
        let mut shifts: Vec<Option<(usize, isize)>> = Vec::new();
        let mut out = Vec::new();
        for l in &lines {
            if blank(l) {
                out.push(l.clone());
                shifts.push(None);
                continue;
            }
            let chars: Vec<char> = l.chars().collect();
            if uncomment {
                let at = indent_of(l);
                let space = chars.get(at + plen) == Some(&' ');
                let removed = plen + usize::from(space);
                let mut c = chars.clone();
                c.drain(at..at + removed);
                out.push(c.into_iter().collect());
                shifts.push(Some((at, -(removed as isize))));
            } else {
                let mut c = chars.clone();
                let insert: Vec<char> = format!("{prefix} ").chars().collect();
                c.splice(column..column, insert);
                out.push(c.into_iter().collect());
                shifts.push(Some((column, plen as isize + 1)));
            }
        }
        let place = |(line, col): (usize, usize)| {
            let shifted = match shifts.get(line.wrapping_sub(first)).copied().flatten() {
                Some((at, d)) if col >= at => {
                    if d >= 0 {
                        col + d as usize
                    } else {
                        at.max(col.saturating_sub(d.unsigned_abs()))
                    }
                }
                _ => col,
            };
            (line, shifted)
        };
        let s = self.selection;
        let (anchor, head) = (
            place(self.position_of(s.anchor)),
            place(self.position_of(s.head)),
        );
        self.rewrite_lines(first, last, &out, anchor, head);
    }

    /// Comments the selected lines with `prefix` (`//`, `#`…), or removes
    /// the comment when every one of them has it. Blank lines are left alone.
    pub fn toggle_comment(&mut self, prefix: &str) {
        if self.refuse() {
            return;
        }
        self.each(true, |b, _| b.toggle_comment_one(prefix));
    }

    /// Puts each selection (or the line of each caret) between `open` and
    /// `close`, or takes them away when it is between them already.
    pub fn toggle_block_comment(&mut self, open: &str, close: &str) {
        if self.refuse() {
            return;
        }
        self.each(false, |b, _| b.toggle_block_comment_one(open, close));
    }

    fn toggle_block_comment_one(&mut self, open: &str, close: &str) {
        let (o, c) = (open.chars().count(), close.chars().count());
        let mut r = self.selection.range();
        if r.is_empty() {
            // The line, without its indentation and its spaces at the end.
            let line = self.rope.char_to_line(r.start);
            let start = self.rope.line_to_char(line);
            let text: Vec<char> = self.rope.line(line).chars().collect();
            let from = text.iter().take_while(|c| c.is_whitespace()).count();
            let to = text.len() - text.iter().rev().take_while(|c| c.is_whitespace()).count();
            if from >= to {
                return;
            }
            r = start + from..start + to;
        }
        let text = self.rope.slice(r.start, r.end);
        let len = self.rope.len_chars();
        // The comment in the selection, or just around it.
        let inside =
            text.starts_with(open) && text.ends_with(close) && text.chars().count() >= o + c;
        let around = |gap: usize| {
            r.start >= o + gap
                && r.end + gap + c <= len
                && self.rope.slice(r.start - o - gap, r.start)
                    == format!("{open}{}", " ".repeat(gap))
                && self.rope.slice(r.end, r.end + gap + c) == format!("{}{close}", " ".repeat(gap))
        };
        let (start, end, new) = if inside {
            let mut body: String = text
                .chars()
                .skip(o)
                .take(text.chars().count() - o - c)
                .collect();
            if body.starts_with(' ') && body.ends_with(' ') && body.len() >= 2 {
                body = body[1..body.len() - 1].to_owned();
            }
            (r.start, r.end, body)
        } else if around(1) {
            (r.start - o - 1, r.end + 1 + c, text)
        } else if around(0) {
            (r.start - o, r.end + c, text)
        } else {
            let pad = o + 1;
            let new = format!("{open} {text} {close}");
            self.remember(Kind::Other);
            self.rope.remove(r.start, r.end);
            self.rope.insert(r.start, &new);
            let n = text.chars().count();
            self.selection = Selection {
                anchor: r.start + pad,
                head: r.start + pad + n,
            };
            self.preferred_column = None;
            return;
        };
        self.remember(Kind::Other);
        self.rope.remove(start, end);
        self.rope.insert(start, &new);
        let n = new.chars().count();
        self.selection = Selection {
            anchor: start,
            head: start + n,
        };
        self.preferred_column = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::testing::{show, with_caret};

    #[test]
    fn comments_and_uncomments_lines() {
        let mut b = with_caret("fn a() {\n    let x = 1;|\n\n    y();\n}");
        b.select(9, b.text().len() - 2);
        b.toggle_comment("//");
        assert_eq!(b.text(), "fn a() {\n    // let x = 1;\n\n    // y();\n}");
        b.toggle_comment("//");
        assert_eq!(b.text(), "fn a() {\n    let x = 1;\n\n    y();\n}");
        let mut b = with_caret("x = |1");
        b.toggle_comment("#");
        assert_eq!(show(&b), "# x = |1");
        b.toggle_comment("#");
        assert_eq!(show(&b), "x = |1");
        b.undo();
        assert_eq!(b.text(), "# x = 1");
    }

    #[test]
    fn block_comments_come_and_go() {
        let mut b = with_caret("  let a| = 1;  ");
        b.toggle_block_comment("/*", "*/");
        assert_eq!(
            show(&b),
            "  /* [let a = 1;] */  ",
            "the line, when nothing is selected"
        );
        b.toggle_block_comment("/*", "*/");
        assert_eq!(show(&b), "  [let a = 1;]  ");
        let mut b = Buffer::new("<p>x</p>");
        b.select_all();
        b.toggle_block_comment("<!--", "-->");
        assert_eq!(show(&b), "<!-- [<p>x</p>] -->");
        // The comment selected with its marks.
        b.select_all();
        b.toggle_block_comment("<!--", "-->");
        assert_eq!(show(&b), "[<p>x</p>]");
    }
}
