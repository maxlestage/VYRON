//! Folding: a block of code hidden under its first line.
//!
//! A block is what is indented under a line: the body of a function, of a
//! class, of a loop… With braces, the line that closes it folds with it, so
//! `fn main() { ⋯ }` stays on one line. The folds follow the text as it
//! changes: the blocks after an edit move with it, a block whose first line
//! was taken away opens.
//!
//! The editor shows rows; a row is a line that is not hidden. `row_of` and
//! `line_of` go from one to the other in `O(log n)` of the folds.

use vyron_editor::Rope;

/// How far a line looks ahead for the start of its block.
const LOOK_AHEAD: usize = 64;

/// The columns of indentation at the start of a line; `None` if it is blank.
pub fn indentation(text: &str, tab_size: usize) -> Option<usize> {
    let mut col = 0;
    for c in text.chars() {
        match c {
            ' ' => col += 1,
            '\t' => col += tab_size - col % tab_size.max(1),
            '\n' | '\r' => return None,
            _ => return Some(col),
        }
    }
    None
}

/// The guide of the block the caret is in: its column, and the first and
/// last lines it runs along. A line that opens a block (the next line goes
/// deeper) takes the guide of that block. `indent_of(l)` gives the
/// indentation of line `l`, `None` when it is blank.
pub fn active_guide(
    indent_of: impl Fn(usize) -> Option<usize>,
    lines: usize,
    caret: usize,
    tab: usize,
) -> Option<(usize, usize, usize)> {
    /// How far the block is looked for, each way.
    const REACH: usize = 2_000;
    let tab = tab.max(1);
    if caret >= lines {
        return None;
    }
    let own = indent_of(caret);
    // A blank line takes the indentation of the line before.
    let here = own.or_else(|| (0..caret).rev().take(REACH).find_map(&indent_of))?;
    let next = (caret + 1..lines).take(REACH).find_map(&indent_of);
    let (col, from) = match next {
        Some(n) if own.is_some() && n > here => (here / tab * tab, caret + 1),
        _ if here > 0 => ((here - 1) / tab * tab, caret),
        _ => return None,
    };
    let deeper = |l: usize| indent_of(l).is_none_or(|i| i > col);
    if !deeper(from) {
        return None;
    }
    let mut top = from;
    while top > 0 && from - top < REACH && deeper(top - 1) {
        top -= 1;
    }
    let mut bottom = from;
    while bottom + 1 < lines && bottom - from < REACH && deeper(bottom + 1) {
        bottom += 1;
    }
    // Not along the blank lines at its ends.
    while top < bottom && indent_of(top).is_none() {
        top += 1;
    }
    while bottom > top && indent_of(bottom).is_none() {
        bottom -= 1;
    }
    Some((col, top, bottom))
}

/// Whether a line opens a block that a bracket closes.
fn opens(text: &str) -> bool {
    text.trim_end().ends_with(['{', '[', '('])
}

/// Whether a line starts by closing a bracket.
fn closes(text: &str) -> bool {
    text.trim_start().starts_with(['}', ']', ')'])
}

/// Whether a line starts a block: the next line that is not blank is more
/// indented.
pub fn foldable(rope: &Rope, line: usize, tab: usize) -> bool {
    let Some(own) = indentation(&rope.line(line), tab) else {
        return false;
    };
    let lines = rope.len_lines();
    for next in line + 1..lines.min(line + 1 + LOOK_AHEAD) {
        if let Some(cols) = indentation(&rope.line(next), tab) {
            return cols > own;
        }
    }
    false
}

/// The last line of the block a line starts, if it starts one: the lines
/// indented under it, and the line that closes it with a bracket.
pub fn block(rope: &Rope, line: usize, tab: usize) -> Option<usize> {
    if !foldable(rope, line, tab) {
        return None;
    }
    let head = rope.line(line);
    let own = indentation(&head, tab)?;
    let mut end = None;
    for next in line + 1..rope.len_lines() {
        let text = rope.line(next);
        match indentation(&text, tab) {
            None => {}
            Some(cols) if cols > own => end = Some(next),
            Some(_) => {
                if end.is_some() && opens(&head) && closes(&text) {
                    end = Some(next);
                }
                break;
            }
        }
    }
    end
}

/// The first lines of the blocks a line is in, from the outside in (the
/// line itself not included): the lines above it, each less indented than
/// the one after, and the one a closing bracket closes.
pub fn enclosing(rope: &Rope, line: usize, tab: usize) -> Vec<usize> {
    let lines = rope.len_lines();
    let indent = |l: usize| indentation(&rope.line(l), tab);
    // A blank line is in the block of the next line that is not.
    let Some(mut own) = (line..lines.min(line + LOOK_AHEAD))
        .find_map(indent)
        .or_else(|| indent(line))
    else {
        return Vec::new();
    };
    let mut chain = Vec::new();
    let mut at = line;
    let text = rope.line(line);
    if closes(&text)
        && let Some(above) = (0..line).rev().find(|&l| indent(l).is_some())
        && indent(above).is_some_and(|c| c > own)
        && let Some(head) = (0..above)
            .rev()
            .find(|&l| indent(l).is_some_and(|c| c <= own))
        && indent(head) == Some(own)
        && opens(&rope.line(head))
    {
        chain.push(head);
        at = head;
    }
    // The end of a head written on several lines (`) -> Output {`): its
    // first line (`pub fn show(`).
    let first_of = |mut head: usize| {
        while closes(&rope.line(head))
            && let Some(cols) = indent(head)
            && let Some(up) = (0..head)
                .rev()
                .find(|&l| indent(l).is_some_and(|c| c <= cols))
            && indent(up) == Some(cols)
            && opens(&rope.line(up))
        {
            head = up;
        }
        head
    };
    while own > 0 {
        let Some(head) = (0..at).rev().find(|&l| indent(l).is_some_and(|c| c < own)) else {
            break;
        };
        own = indent(head).unwrap_or(0);
        let head = first_of(head);
        chain.push(head);
        at = head;
    }
    chain.reverse();
    chain
}

/// The folds of a document.
#[derive(Debug, Clone, Default)]
pub struct Folds {
    /// The first lines of the folded blocks, in order. One inside another
    /// that is folded is kept: it is folded again when the other opens.
    heads: Vec<usize>,
    /// The lines hidden, as (first, last), in order, without overlap.
    hidden: Vec<(usize, usize)>,
    /// `before[k]`: how many lines the ranges before `hidden[k]` hide; one
    /// more entry for all of them.
    before: Vec<usize>,
    /// The text the folds were placed in.
    rope: Option<Rope>,
    /// Its version.
    version: u64,
}

impl Folds {
    /// Whether nothing is folded.
    pub fn is_empty(&self) -> bool {
        self.heads.is_empty()
    }

    /// The number of rows of a text of `lines` lines.
    pub fn rows(&self, lines: usize) -> usize {
        lines - self.before.last().copied().unwrap_or(0)
    }

    /// The row of a line; a hidden line is on the row of its block.
    pub fn row_of(&self, line: usize) -> usize {
        let k = self.hidden.partition_point(|&(first, _)| first <= line);
        if k > 0 {
            let (first, last) = self.hidden[k - 1];
            if line <= last {
                return first - 1 - self.before[k - 1];
            }
            return line - self.before[k];
        }
        line
    }

    /// The line on a row.
    pub fn line_of(&self, row: usize) -> usize {
        // The ranges whose first line would be at or before the row, were
        // it shown, are all before it.
        let (mut lo, mut hi) = (0, self.hidden.len());
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.hidden[mid].0 - self.before[mid] <= row {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        row + self.before.get(lo).copied().unwrap_or(0)
    }

    /// The lines hidden, as (first, last), in order.
    pub fn hidden(&self) -> &[(usize, usize)] {
        &self.hidden
    }

    /// Whether a line is hidden.
    pub fn is_hidden(&self, line: usize) -> bool {
        self.range_of(line).is_some()
    }

    /// The hidden lines (first, last) a line is among, if it is hidden.
    pub fn hidden_range(&self, line: usize) -> Option<(usize, usize)> {
        self.range_of(line)
    }

    /// The hidden range a line is in.
    fn range_of(&self, line: usize) -> Option<(usize, usize)> {
        let k = self.hidden.partition_point(|&(first, _)| first <= line);
        (k > 0 && line <= self.hidden[k - 1].1).then(|| self.hidden[k - 1])
    }

    /// The last line hidden under a line, if its block is folded and shown.
    pub fn folded_at(&self, line: usize) -> Option<usize> {
        let k = self.hidden.partition_point(|&(first, _)| first <= line);
        self.hidden
            .get(k)
            .filter(|&&(first, _)| first == line + 1)
            .map(|&(_, last)| last)
    }

    /// Folds the block a line starts. Returns whether it folded.
    pub fn fold(&mut self, rope: &Rope, version: u64, tab: usize, line: usize) -> bool {
        self.follow(rope, version, tab);
        if self.heads.contains(&line) || block(rope, line, tab).is_none() {
            return false;
        }
        let at = self.heads.partition_point(|&h| h < line);
        self.heads.insert(at, line);
        self.place(rope, tab);
        true
    }

    /// Folds the innermost block the line is in (or starts), that is not
    /// folded yet. Returns whether it folded.
    pub fn fold_around(&mut self, rope: &Rope, version: u64, tab: usize, line: usize) -> bool {
        self.follow(rope, version, tab);
        let mut head = line;
        // A closing bracket belongs to the block above it, as indented.
        let text = rope.line(line);
        if closes(&text)
            && let Some(own) = indentation(&text, tab)
            && let Some(above) = (0..line)
                .rev()
                .find(|&l| indentation(&rope.line(l), tab).is_some_and(|c| c <= own))
            && block(rope, above, tab).is_some_and(|end| end >= line)
        {
            head = above;
        }
        loop {
            if !self.heads.contains(&head) && block(rope, head, tab).is_some_and(|end| end >= line)
            {
                return self.fold(rope, version, tab, head);
            }
            // The line above that is less indented starts the block around.
            let own = (0..=head)
                .rev()
                .find_map(|l| indentation(&rope.line(l), tab))
                .unwrap_or(0);
            match (0..head)
                .rev()
                .find(|&l| indentation(&rope.line(l), tab).is_some_and(|c| c < own))
            {
                Some(above) => head = above,
                None => return false,
            }
        }
    }

    /// Opens the block a line starts, or the folded one it is in. Returns
    /// whether something opened.
    pub fn unfold(&mut self, rope: &Rope, version: u64, tab: usize, line: usize) -> bool {
        self.follow(rope, version, tab);
        if let Some(i) = self.heads.iter().position(|&h| h == line) {
            self.heads.remove(i);
            self.place(rope, tab);
            return true;
        }
        self.reveal(rope, version, tab, line)
    }

    /// Folds or opens the block a line starts.
    pub fn toggle(&mut self, rope: &Rope, version: u64, tab: usize, line: usize) -> bool {
        self.unfold(rope, version, tab, line) || self.fold(rope, version, tab, line)
    }

    /// Opens what hides a line. Returns whether something opened.
    pub fn reveal(&mut self, rope: &Rope, version: u64, tab: usize, line: usize) -> bool {
        self.follow(rope, version, tab);
        let mut opened = false;
        while let Some((first, _)) = self.range_of(line) {
            let head = first - 1;
            self.heads.retain(|&h| h != head);
            self.place(rope, tab);
            opened = true;
        }
        opened
    }

    /// Folds every block of the text (`level`: only those indented less
    /// than this many levels, or all of them).
    pub fn fold_all(&mut self, rope: &Rope, version: u64, tab: usize, level: Option<usize>) {
        self.follow(rope, version, tab);
        self.heads = (0..rope.len_lines())
            .filter(|&l| {
                level.is_none_or(|max| {
                    indentation(&rope.line(l), tab).is_some_and(|c| c / tab.max(1) < max)
                }) && foldable(rope, l, tab)
            })
            .collect();
        self.place(rope, tab);
    }

    /// Folds the blocks at `depth` (0: those not indented), the others
    /// open: the outline of the text down to that depth. The blocks the
    /// line `keep` is inside stay open, so it stays in sight.
    pub fn fold_level(&mut self, rope: &Rope, version: u64, tab: usize, depth: usize, keep: usize) {
        self.follow(rope, version, tab);
        self.heads = (0..rope.len_lines())
            .filter(|&l| {
                indentation(&rope.line(l), tab).is_some_and(|c| c / tab.max(1) == depth)
                    && block(rope, l, tab).is_some_and(|end| !(l < keep && keep <= end))
            })
            .collect();
        self.place(rope, tab);
    }

    /// Opens every block.
    pub fn unfold_all(&mut self) {
        self.heads.clear();
        self.hidden.clear();
        self.before.clear();
    }

    /// Moves the folds with the changes of the text since they were placed.
    pub fn follow(&mut self, rope: &Rope, version: u64, tab: usize) {
        if self.rope.is_some() && self.version == version {
            return;
        }
        if let Some(old) = self.rope.take()
            && !self.heads.is_empty()
        {
            let prefix = old.common_prefix(rope);
            let shortest = old.len_chars().min(rope.len_chars());
            let suffix = old.common_suffix(rope).min(shortest - prefix);
            let from = old.char_to_line(prefix);
            let old_end = old.char_to_line(old.len_chars() - suffix);
            let new_end = rope.char_to_line(rope.len_chars() - suffix);
            self.heads = self
                .heads
                .iter()
                .filter_map(|&h| {
                    if h <= from {
                        Some(h)
                    } else if h <= old_end {
                        None // Its first line changed: it opens.
                    } else {
                        Some(h + new_end - old_end)
                    }
                })
                .collect();
        }
        self.place(rope, tab);
        self.version = version;
    }

    /// Places the folds again in a text: the hidden ranges, from the heads.
    fn place(&mut self, rope: &Rope, tab: usize) {
        self.rope = Some(rope.clone());
        let lines = rope.len_lines();
        self.heads.retain(|&h| h < lines);
        self.hidden.clear();
        self.before.clear();
        let mut total = 0;
        let mut kept = Vec::with_capacity(self.heads.len());
        for &head in &self.heads {
            let inside = self.hidden.last().is_some_and(|&(_, last)| head <= last);
            let Some(end) = block(rope, head, tab) else {
                continue; // No block there any more.
            };
            kept.push(head);
            if inside {
                continue;
            }
            self.hidden.push((head + 1, end));
            self.before.push(total);
            total += end - head;
        }
        self.before.push(total);
        self.heads = kept;
    }
}

impl crate::workbench::Workbench {
    /// Folds or opens blocks of the active document.
    pub(crate) fn fold_command(&mut self, command: vyron_core::CommandId) {
        use vyron_core::CommandId as C;
        let Some(doc) = self.active_document_mut() else {
            return;
        };
        let tab = doc.buffer.indent.tab_size.max(1);
        let version = doc.buffer.version();
        let rope = doc.buffer.rope().clone();
        let line = doc.buffer.caret_position().0;
        let folds = &mut doc.view.folds;
        match command {
            C::Fold => {
                folds.fold_around(&rope, version, tab, line);
            }
            C::Unfold => {
                folds.unfold(&rope, version, tab, line);
            }
            C::FoldAll => folds.fold_all(&rope, version, tab, None),
            C::UnfoldAll => folds.unfold_all(),
            _ => {
                let level = C::FOLD_LEVELS
                    .iter()
                    .position(|c| *c == command)
                    .unwrap_or(0);
                folds.fold_level(&rope, version, tab, level, line);
            }
        }
        crate::editor::carets_out_of_folds(doc);
        self.focus_editor = true;
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_guide_of_the_caret_block() {
        let text = [
            "fn a() {",
            "    if x {",
            "        y();",
            "",
            "        z();",
            "    }",
            "}",
        ];
        let of = |l: usize| indentation(text[l], 4);
        // In the `if`: the guide at column 4, along its two lines.
        assert_eq!(active_guide(of, 7, 2, 4), Some((4, 2, 4)));
        // On the line that opens the `if`: the same block.
        assert_eq!(active_guide(of, 7, 1, 4), Some((4, 2, 4)));
        // On the blank line inside it, too.
        assert_eq!(active_guide(of, 7, 3, 4), Some((4, 2, 4)));
        // On `fn a() {`: the block of the function.
        assert_eq!(active_guide(of, 7, 0, 4), Some((0, 1, 5)));
        // On the last `}`: no block.
        assert_eq!(active_guide(of, 7, 6, 4), None);
    }
    use super::*;

    const CODE: &str = "\
fn main() {
    let a = 1;
    if a > 0 {
        go();
    }

    stop();
}

fn other() {
    x();
}
";

    fn rope() -> Rope {
        Rope::from(CODE)
    }

    #[test]
    fn blocks_by_indentation_with_their_closing_bracket() {
        let r = rope();
        assert_eq!(block(&r, 0, 4), Some(7));
        assert_eq!(block(&r, 2, 4), Some(4));
        assert_eq!(block(&r, 1, 4), None);
        assert_eq!(block(&r, 5, 4), None, "a blank line");
        assert_eq!(block(&r, 9, 4), Some(11));
        let python = Rope::from("def f():\n    a()\n\n    b()\n\nc()\n");
        assert_eq!(block(&python, 0, 4), Some(3), "not the blank lines after");
    }

    #[test]
    fn the_blocks_around_a_line() {
        let r = rope();
        assert_eq!(enclosing(&r, 3, 4), [0, 2]);
        assert_eq!(enclosing(&r, 4, 4), [0, 2], "the brace of the `if`");
        assert_eq!(enclosing(&r, 5, 4), [0], "a blank line in the block");
        assert_eq!(enclosing(&r, 7, 4), [0], "the brace of `main`");
        assert_eq!(enclosing(&r, 0, 4), Vec::<usize>::new());
        assert_eq!(enclosing(&r, 8, 4), Vec::<usize>::new());
        assert_eq!(enclosing(&r, 10, 4), [9]);
        let long = Rope::from("pub fn show(\n    a: u8,\n    b: u8,\n) -> u8 {\n    a\n}\n");
        assert_eq!(enclosing(&long, 4, 4), [0], "the first line of the head");
    }

    #[test]
    fn rows_and_lines() {
        let r = rope();
        let mut f = Folds::default();
        assert!(f.fold(&r, 1, 4, 2));
        // Lines 3 and 4 are hidden.
        assert_eq!(f.rows(r.len_lines()), r.len_lines() - 2);
        assert_eq!(f.row_of(2), 2);
        assert_eq!(f.row_of(3), 2);
        assert_eq!(f.row_of(5), 3);
        assert_eq!(f.line_of(2), 2);
        assert_eq!(f.line_of(3), 5);
        assert_eq!(f.folded_at(2), Some(4));
        assert!(f.is_hidden(4) && !f.is_hidden(5));
        assert!(f.fold(&r, 1, 4, 9));
        assert_eq!(f.line_of(7), 9);
        assert_eq!(f.line_of(8), 12);
        assert_eq!(f.row_of(12), 8);
        for row in 0..f.rows(r.len_lines()) {
            assert_eq!(f.row_of(f.line_of(row)), row);
        }
        // The outer block hides the inner one, which is kept.
        assert!(f.fold(&r, 1, 4, 0));
        assert_eq!(f.line_of(1), 8);
        assert!(f.unfold(&r, 1, 4, 0));
        assert_eq!(f.folded_at(2), Some(4), "the inner one is folded again");
    }

    #[test]
    fn folds_follow_the_text() {
        let mut r = rope();
        let mut f = Folds::default();
        f.fold(&r, 1, 4, 2);
        f.fold(&r, 1, 4, 9);
        // Two lines above: both move down.
        r.insert(0, "// a\n// b\n");
        f.follow(&r, 2, 4);
        assert_eq!(f.folded_at(4), Some(6));
        assert_eq!(f.folded_at(11), Some(13));
        // Typing on the first line of a fold keeps it.
        let at = r.line_to_char(4) + 8;
        r.insert(at, "!");
        f.follow(&r, 3, 4);
        assert_eq!(f.folded_at(4), Some(6));
        // Taking away the line of the second fold opens it.
        let (a, b) = (r.line_to_char(10), r.line_to_char(12));
        r.remove(a, b);
        f.follow(&r, 4, 4);
        assert_eq!(f.folded_at(4), Some(6));
        assert!(f.heads.len() == 1);
    }

    #[test]
    fn revealing_a_line_and_folding_around() {
        let r = rope();
        let mut f = Folds::default();
        f.fold_all(&r, 1, 4, None);
        assert_eq!(f.heads, [0, 2, 9]);
        assert!(f.reveal(&r, 1, 4, 3));
        assert!(!f.is_hidden(3));
        f.unfold_all();
        assert!(f.fold_around(&r, 1, 4, 6), "the block of `main`");
        assert_eq!(f.folded_at(0), Some(7));
        f.unfold_all();
        assert!(f.fold_around(&r, 1, 4, 3), "the block of the `if`");
        assert_eq!(f.folded_at(2), Some(4));
        assert!(f.fold_around(&r, 1, 4, 2), "then the one around it");
        f.unfold_all();
        assert!(f.fold_around(&r, 1, 4, 7), "a closing brace: its block");
        assert_eq!(f.folded_at(0), Some(7));
        f.unfold_all();
        assert!(f.fold_around(&r, 1, 4, 4), "the brace of the `if`");
        assert_eq!(f.folded_at(2), Some(4));
        f.fold_around(&r, 1, 4, 2);
        assert_eq!(f.folded_at(0), Some(7));
        f.unfold_all();
        f.fold_all(&r, 1, 4, Some(1));
        assert_eq!(f.heads, [0, 9], "only the first level");
    }

    #[test]
    fn folding_to_a_level() {
        let r = rope();
        let mut f = Folds::default();
        f.fold_level(&r, 1, 4, 0, 0);
        assert_eq!(f.heads, [0, 9], "level 1: the functions");
        f.fold_level(&r, 1, 4, 1, 0);
        assert_eq!(f.heads, [2], "level 2: the `if`, the functions open");
        assert!(!f.is_hidden(1) && f.is_hidden(3));
        // The caret inside `other`: its block stays open.
        f.fold_level(&r, 1, 4, 0, 10);
        assert_eq!(f.heads, [0]);
        f.fold_level(&r, 1, 4, 3, 0);
        assert!(f.heads.is_empty(), "nothing that deep");
    }
}
