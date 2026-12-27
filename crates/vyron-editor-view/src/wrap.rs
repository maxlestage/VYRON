//! Word wrap: a line longer than the editor is wide goes on over several
//! rows, cut after a space when it can be, the rows after the first
//! indented like the line.
//!
//! The editor shows rows: a line that is not hidden by a fold, or a piece
//! of a long line. [`Rows`] goes from lines to rows and back, folds and
//! wraps together; the font is monospaced, so where a line is cut depends
//! only on its characters and the width in columns.

use crate::fold::Folds;
use std::sync::Arc;
use vyron_editor::{Rope, TextVersion};

/// The fewest columns a row has: narrower, the text is not wrapped.
pub const MIN_COLUMNS: usize = 16;

/// Past this many characters, a text is not wrapped: working its rows out
/// at each change would cost too much.
const MAX_CHARS: usize = 8_000_000;

/// The width of a character on screen, in columns, at column `col`.
fn width(c: char, col: usize, tab: usize) -> usize {
    if c == '\t' { tab - col % tab } else { 1 }
}

/// Where the rows of a line after its first one start (indices of its
/// characters), and how many columns the rows after the first are
/// indented by. `cols` is the width of a row.
pub fn breaks(text: &[char], tab: usize, cols: usize) -> (Vec<usize>, usize) {
    let tab = tab.max(1);
    let len = text
        .iter()
        .rposition(|c| *c != '\n' && *c != '\r')
        .map_or(0, |i| i + 1);
    let text = &text[..len];
    let mut out = Vec::new();
    if cols < MIN_COLUMNS {
        return (out, 0);
    }
    // The rows after the first are indented like the line, but keep at
    // least half of the width.
    let mut indent = 0;
    for &c in text.iter().take_while(|c| c.is_whitespace()) {
        indent += width(c, indent, tab);
    }
    let indent = if indent <= cols / 2 { indent } else { 0 };
    let mut room = cols;
    let mut col = 0;
    let mut row_start = 0;
    let mut row_col = 0;
    // After the last space of the row that follows something else: where
    // the row can be cut, and the column there.
    let mut cut: Option<(usize, usize)> = None;
    let mut seen = false;
    for (i, &c) in text.iter().enumerate() {
        let w = width(c, col, tab);
        // Spaces may hang past the edge: the cut comes after them.
        if col + w - row_col > room && i > row_start && !c.is_whitespace() {
            let (at, at_col) = cut.unwrap_or((i, col));
            out.push(at);
            row_start = at;
            row_col = at_col;
            room = cols - indent;
            cut = None;
            seen = (at..i).any(|k| !text[k].is_whitespace());
        }
        col += w;
        if c.is_whitespace() {
            if seen {
                cut = Some((i + 1, col));
            }
        } else {
            seen = true;
        }
    }
    (out, indent)
}

/// How many more rows than one each line takes, for a text, a width and a
/// size of tabs.
#[derive(Debug, Clone, Default)]
pub struct Wrap {
    /// What it was worked out for: the version of the text, the columns,
    /// the size of a tab.
    key: Option<(TextVersion, usize, usize)>,
    /// `before[i]`: the rows more than one of the lines before `i`; one more
    /// entry for all of them. Empty when nothing is wrapped.
    before: Arc<Vec<usize>>,
}

impl Wrap {
    /// Works the rows out again if the text, the width or the tabs changed;
    /// with `cols` None, nothing is wrapped.
    pub fn update(&mut self, rope: &Rope, version: TextVersion, cols: Option<usize>, tab: usize) {
        let Some(cols) = cols.filter(|c| *c >= MIN_COLUMNS) else {
            self.key = None;
            self.before = Arc::default();
            return;
        };
        let key = (version, cols, tab);
        if self.key == Some(key) {
            return;
        }
        if rope.len_chars() > MAX_CHARS {
            self.key = None;
            self.before = Arc::default();
            return;
        }
        self.key = Some(key);
        let mut before = Vec::with_capacity(rope.len_lines() + 1);
        let mut sum = 0;
        let mut chars = Vec::new();
        before.push(0);
        let mut any = false;
        for line in 0..rope.len_lines() {
            // Most lines are short: no need to look at them closely.
            if rope.line_len(line) > cols {
                chars.clear();
                chars.extend(rope.line(line).chars());
                let n = breaks(&chars, tab, cols).0.len();
                sum += n;
                any |= n > 0;
            }
            before.push(sum);
        }
        self.before = Arc::new(if any { before } else { Vec::new() });
    }

    /// The width the lines are cut to, when they are.
    pub fn columns(&self) -> Option<usize> {
        self.key.map(|(_, cols, _)| cols)
    }

    /// Whether some line takes more than one row.
    pub fn is_empty(&self) -> bool {
        self.before.is_empty()
    }

    /// The rows more than one of the lines before `line`.
    fn before(&self, line: usize) -> usize {
        match self.before.get(line) {
            Some(n) => *n,
            None => self.before.last().copied().unwrap_or(0),
        }
    }

    /// The rows more than one of a line.
    pub fn extra(&self, line: usize) -> usize {
        self.before(line + 1) - self.before(line)
    }
}

/// The rows of the editor: the lines not hidden by a fold, cut where they
/// are wrapped. It is the folds for all else.
#[derive(Debug, Clone, Default)]
pub struct Rows {
    folds: Folds,
    wrap: Wrap,
    lines: usize,
    /// For each hidden range, the rows more than one its lines would take
    /// were they shown, added up with those before it.
    hidden_extra: Vec<usize>,
}

impl std::ops::Deref for Rows {
    type Target = Folds;

    fn deref(&self) -> &Folds {
        &self.folds
    }
}

impl Rows {
    /// The rows of a text of `lines` lines, folded and wrapped.
    pub fn new(folds: Folds, wrap: Wrap, lines: usize) -> Rows {
        let mut hidden_extra = Vec::new();
        if !wrap.is_empty() {
            let mut sum = 0;
            for &(first, last) in folds.hidden() {
                sum += wrap.before(last + 1) - wrap.before(first);
                hidden_extra.push(sum);
            }
        }
        Rows {
            folds,
            wrap,
            lines,
            hidden_extra,
        }
    }

    /// The folds.
    pub fn folds(&self) -> &Folds {
        &self.folds
    }

    /// The rows more than one of the hidden lines before a line.
    fn hidden_before(&self, line: usize) -> usize {
        if self.hidden_extra.is_empty() {
            return 0;
        }
        let k = self
            .folds
            .hidden()
            .partition_point(|&(_, last)| last < line);
        if k == 0 { 0 } else { self.hidden_extra[k - 1] }
    }

    /// The number of rows.
    pub fn rows(&self, lines: usize) -> usize {
        self.folds.rows(lines) + self.wrap.before(lines)
            - self.hidden_extra.last().copied().unwrap_or(0)
    }

    /// The first row of a line; a hidden line is on the rows of its block.
    pub fn row_of(&self, line: usize) -> usize {
        if self.wrap.is_empty() {
            return self.folds.row_of(line);
        }
        if let Some((first, _)) = self.folds.hidden_range(line) {
            return self.row_of(first - 1);
        }
        self.folds.row_of(line) + self.wrap.before(line) - self.hidden_before(line)
    }

    /// The line on a row.
    pub fn line_of(&self, row: usize) -> usize {
        if self.wrap.is_empty() {
            return self.folds.line_of(row);
        }
        // The last line that starts at or before the row.
        let (mut lo, mut hi) = (0, self.lines.max(1));
        while lo + 1 < hi {
            let mid = (lo + hi) / 2;
            if self.row_of(mid) <= row {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        match self.folds.hidden_range(lo) {
            Some((first, _)) => first - 1,
            None => lo,
        }
    }

    /// The width the lines are cut to, when they are.
    pub fn columns(&self) -> Option<usize> {
        self.wrap.columns()
    }

    /// How many rows a line takes.
    pub fn count(&self, line: usize) -> usize {
        1 + self.wrap.extra(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(text: &str, cols: usize) -> (Vec<String>, usize) {
        let chars: Vec<char> = text.chars().collect();
        let (at, indent) = breaks(&chars, 4, cols);
        let mut pieces = Vec::new();
        let mut from = 0;
        for &b in at.iter().chain([chars.len()].iter()) {
            pieces.push(chars[from..b].iter().collect());
            from = b;
        }
        (pieces, indent)
    }

    #[test]
    fn long_lines_are_cut_after_a_space() {
        let (rows, indent) = cut("Nora Petit wrote the first lines of the guide.\n", 20);
        assert_eq!(
            rows,
            ["Nora Petit wrote the ", "first lines of the ", "guide.\n"]
        );
        assert_eq!(indent, 0);
        // A word longer than a row is cut where the row ends.
        let (rows, _) = cut("abcdefghijklmnopqrstuvwxyz", 16);
        assert_eq!(rows, ["abcdefghijklmnop", "qrstuvwxyz"]);
        // Short lines, and rows too narrow, are not cut.
        assert_eq!(cut("short", 20).0, ["short"]);
        assert_eq!(cut("a b c d e f g h i j k l m", 8).0.len(), 1);
    }

    #[test]
    fn the_rows_after_the_first_are_indented() {
        let (rows, indent) = cut("    let total = first + second + third;", 24);
        assert_eq!(indent, 4);
        assert_eq!(rows, ["    let total = first + ", "second + third;"]);
        // Tabs count to their stop.
        let (rows, indent) = cut("\tlet total = first + second + third;", 24);
        assert_eq!(indent, 4);
        assert_eq!(rows[0], "\tlet total = first + ");
        // Spaces at the edge stay on their row.
        let (rows, _) = cut("aaaaaaaaaaaaaaa      b", 16);
        assert_eq!(rows, ["aaaaaaaaaaaaaaa      ", "b"]);
    }

    #[test]
    fn rows_and_lines_with_folds_and_wraps() {
        let long = "word ".repeat(10);
        // Line 1 takes 4 rows at 16 columns, line 3 five; line 3 is folded
        // under line 2.
        let text = format!("a\n{long}\nfn x() {{\n    {long}\n}}\nb\n");
        let rope = Rope::from(text.as_str());
        let lines = rope.len_lines();
        let mut wrap = Wrap::default();
        wrap.update(&rope, TextVersion::for_tests(1), Some(16), 4);
        assert_eq!(wrap.extra(1), 3);
        assert_eq!(wrap.extra(3), 4);
        let plain = Rows::new(Folds::default(), wrap.clone(), lines);
        assert_eq!(plain.rows(lines), lines + 7);
        assert_eq!(plain.row_of(2), 5);
        assert_eq!(plain.line_of(3), 1);
        assert_eq!(plain.line_of(5), 2);
        assert_eq!(plain.line_of(9), 3);
        assert_eq!(plain.row_of(4), 11);
        let mut folds = Folds::default();
        assert!(folds.fold(&rope, TextVersion::for_tests(1), 4, 2));
        let rows = Rows::new(folds, wrap, lines);
        // The folded block hides line 3 and its rows: `}` folds with it.
        assert_eq!(rows.rows(lines), lines - 2 + 3);
        assert_eq!(rows.row_of(3), 5);
        assert_eq!(rows.row_of(5), 6);
        assert_eq!(rows.line_of(6), 5);
        assert_eq!(rows.line_of(5), 2);
        assert_eq!(rows.count(1), 4);
        // Nothing wrapped: the folds alone.
        let mut none = Wrap::default();
        none.update(&rope, TextVersion::for_tests(1), None, 4);
        assert!(none.is_empty());
    }
}
