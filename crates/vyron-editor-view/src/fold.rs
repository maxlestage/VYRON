//! Folding: a block of code hidden under its first line.
//!
//! A block is what is indented under a line: the body of a function, of a
//! class, of a loop… With braces or `end`, the line that closes it folds with it, so
//! `fn main() { ⋯ }` stays on one line. The folds follow the text as it
//! changes: the blocks after an edit move with it, a block whose first line
//! was taken away opens.
//!
//! The editor shows rows; a row is a line that is not hidden. `row_of` and
//! `line_of` go from one to the other in `O(log n)` of the folds.

use vyron_editor::{Rope, TextVersion};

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

/// Whether a line is the word that closes a block in Rythme, Ruby, Lua…;
/// not a name that starts so.
pub(crate) fn is_end(text: &str) -> bool {
    let rest = text.trim().strip_prefix("end");
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with([')', ']', '}', ',', ';']))
}

/// The word of a shell that closes a block at the start of a line (`fi`,
/// `done < list`, `esac`); not a name of another language that starts so.
pub(crate) fn shell_end(text: &str) -> Option<&'static str> {
    let text = text.trim();
    ["fi", "done", "esac"].into_iter().find(|word| {
        let Some(rest) = text.strip_prefix(word) else {
            return false;
        };
        // What may follow: another command, or where its output goes.
        let after = rest.trim_start();
        after.is_empty()
            || after.starts_with([';', '|', '&', '<', '>', ')'])
            || after.len() < rest.len() && after.starts_with(['#', '1', '2'])
    })
}

/// Whether the line `head` opens the block that `word` closes in a shell.
fn opens_for(head: &str, word: &str) -> bool {
    let code = head.split(" #").next().unwrap_or_default();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let first = code.trim_start().split(|c| !is_word(c)).next();
    let last = code.trim_end().rsplit([' ', '\t', ';']).next();
    let any = |of: Option<&str>, words: &[&str]| of.is_some_and(|w| words.contains(&w));
    match word {
        "fi" => any(first, &["if", "elif", "else", "then"]) || any(last, &["then"]),
        "done" => any(first, &["for", "while", "until", "select", "do"]) || any(last, &["do"]),
        _ => any(first, &["case"]) || any(last, &["in"]),
    }
}

/// Whether the block of a line is opened by a colon, as in Python: no word
/// closes it, and `end` is a name there.
fn opens_with_colon(text: &str) -> bool {
    let code = text.split(" #").next().unwrap_or_default();
    [text, code].iter().any(|t| t.trim_end().ends_with(':'))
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
/// indented under it, and the line that closes it: a bracket, `end`, or the
/// word of a shell.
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
            Some(cols) => {
                let word = is_end(&text) || shell_end(&text).is_some_and(|w| opens_for(&head, w));
                let word = word && cols == own && !opens_with_colon(&head);
                let closed = opens(&head) && closes(&text) || word;
                if end.is_some() && closed {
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
    match own_indent(rope, line, tab) {
        Some(own) => enclosing_at(rope, line, own, tab),
        None => Vec::new(),
    }
}

/// The indentation of the block a line is in: its own, or for a blank line
/// that of the next line that is not.
fn own_indent(rope: &Rope, line: usize, tab: usize) -> Option<usize> {
    let lines = rope.len_lines();
    let indent = |l: usize| indentation(&rope.line(l), tab);
    (line..lines.min(line + LOOK_AHEAD))
        .find_map(indent)
        .or_else(|| indent(line))
}

/// The last line before `before` whose indentation (`None` when blank)
/// suits `wanted`. The text is read backwards once, piece by piece: in a
/// block of a million lines, its head is found without going down the tree
/// for each line.
fn up(
    rope: &Rope,
    before: usize,
    tab: usize,
    wanted: impl Fn(Option<usize>) -> bool,
) -> Option<usize> {
    if before == 0 {
        return None;
    }
    let tab = tab.max(1);
    // Read backwards, a line is seen from its end: the spaces seen since the
    // last other character, and that character, give its indentation once
    // its start is reached.
    let indent_of = |spaces: &[char], first: Option<char>| match first {
        None | Some('\r') => None,
        Some(_) => {
            let mut col = 0;
            for c in spaces.iter().rev() {
                col += if *c == '\t' { tab - col % tab } else { 1 };
            }
            Some(col)
        }
    };
    let mut line = before - 1;
    let mut spaces: Vec<char> = Vec::new();
    let mut first = None;
    // The break that ends the line just before `before`.
    let mut skip = true;
    for piece in rope.chunks_before(rope.line_to_char(before)) {
        for c in piece.chars().rev() {
            if std::mem::take(&mut skip) && c == '\n' {
                continue;
            }
            match c {
                '\n' => {
                    if wanted(indent_of(&spaces, first)) {
                        return Some(line);
                    }
                    line -= 1;
                    spaces.clear();
                    first = None;
                }
                ' ' | '\t' => spaces.push(c),
                _ => {
                    spaces.clear();
                    first = Some(c);
                }
            }
        }
    }
    wanted(indent_of(&spaces, first)).then_some(line)
}

/// The blocks around `line`, whose block is indented by `own`.
fn enclosing_at(rope: &Rope, line: usize, mut own: usize, tab: usize) -> Vec<usize> {
    let indent = |l: usize| indentation(&rope.line(l), tab);
    let mut chain = Vec::new();
    let mut at = line;
    let text = rope.line(line);
    if closes(&text)
        && let Some(above) = up(rope, line, tab, |i| i.is_some())
        && indent(above).is_some_and(|c| c > own)
        && let Some(head) = up(rope, above, tab, |i| i.is_some_and(|c| c <= own))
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
            && let Some(up) = up(rope, head, tab, |i| i.is_some_and(|c| c <= cols))
            && indent(up) == Some(cols)
            && opens(&rope.line(up))
        {
            head = up;
        }
        head
    };
    while own > 0 {
        let Some(head) = up(rope, at, tab, |i| i.is_some_and(|c| c < own)) else {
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

/// The blocks `enclosing` found, kept while the line asked about and those
/// above it stay the same: typing under the sticky lines does not make them
/// look for the head of their block again, all the way up. Kept for spans
/// of lines of the same block: scrolling through a block of a million lines
/// reads the few lines between the span and the line asked about, not the
/// block back to its head.
#[derive(Debug, Clone, Default)]
pub struct Enclosing {
    /// The text they were found in, and its tab size.
    rope: Option<(Rope, usize)>,
    /// The spans of lines found, most recent last.
    found: Vec<Span>,
    /// How many times the blocks were looked for.
    pub looked: usize,
}

/// Lines `from..=to` whose block is indented by `own`, with no line less
/// indented between them: they are in the same blocks, `chain`. A line that
/// closes a bracket has blocks of its own: kept alone, never grown.
#[derive(Debug, Clone)]
struct Span {
    from: usize,
    to: usize,
    own: usize,
    alone: bool,
    chain: Vec<usize>,
}

impl Enclosing {
    /// How many spans are remembered.
    const KEPT: usize = 16;
    /// How many lines are read to grow a span, at most.
    const REACH: usize = 4096;

    /// What `enclosing(rope, line, tab)` gives.
    pub fn of(&mut self, rope: &Rope, line: usize, tab: usize) -> Vec<usize> {
        match &self.rope {
            Some((old, t)) if *t == tab => {
                let same = old.common_prefix(rope);
                if same < old.len_chars().max(rope.len_chars()) {
                    // The lines before the one the change starts in are the
                    // same, with their breaks: their blocks too.
                    let changed = rope.char_to_line(same);
                    self.found.retain_mut(|s| {
                        s.to = s.to.min(changed.saturating_sub(1));
                        s.from < changed && s.from <= s.to
                    });
                }
            }
            _ => self.found.clear(),
        }
        self.rope = Some((rope.clone(), tab));
        // The lines under it give the indentation of its block (a few).
        let Some(own) = own_indent(rope, line, tab) else {
            return Vec::new();
        };
        let alone = closes(&rope.line(line));
        let inside = |l: usize| indentation(&rope.line(l), tab).is_none_or(|c| c >= own);
        for s in &mut self.found {
            if s.own != own || s.alone != alone {
                continue;
            }
            if (s.from..=s.to).contains(&line) {
                return s.chain.clone();
            }
            if alone {
                continue;
            }
            // The lines between the span and this one: none less indented,
            // the same blocks.
            let (lo, hi) = if line > s.to {
                (s.to + 1, line)
            } else {
                (line, s.from - 1)
            };
            if hi - lo < Self::REACH && (lo..=hi).all(inside) {
                s.from = s.from.min(line);
                s.to = s.to.max(line);
                return s.chain.clone();
            }
        }
        self.looked += 1;
        let chain = enclosing_at(rope, line, own, tab);
        if self.found.len() >= Self::KEPT {
            self.found.remove(0);
        }
        self.found.push(Span {
            from: line,
            to: line,
            own,
            alone,
            chain: chain.clone(),
        });
        chain
    }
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
    version: TextVersion,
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
    pub fn fold(&mut self, rope: &Rope, version: TextVersion, tab: usize, line: usize) -> bool {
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
    pub fn fold_around(
        &mut self,
        rope: &Rope,
        version: TextVersion,
        tab: usize,
        line: usize,
    ) -> bool {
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
    pub fn unfold(&mut self, rope: &Rope, version: TextVersion, tab: usize, line: usize) -> bool {
        self.follow(rope, version, tab);
        if let Some(i) = self.heads.iter().position(|&h| h == line) {
            self.heads.remove(i);
            self.place(rope, tab);
            return true;
        }
        self.reveal(rope, version, tab, line)
    }

    /// Folds or opens the block a line starts.
    pub fn toggle(&mut self, rope: &Rope, version: TextVersion, tab: usize, line: usize) -> bool {
        self.unfold(rope, version, tab, line) || self.fold(rope, version, tab, line)
    }

    /// Opens what hides a line. Returns whether something opened.
    pub fn reveal(&mut self, rope: &Rope, version: TextVersion, tab: usize, line: usize) -> bool {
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
    pub fn fold_all(
        &mut self,
        rope: &Rope,
        version: TextVersion,
        tab: usize,
        level: Option<usize>,
    ) {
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
    pub fn fold_level(
        &mut self,
        rope: &Rope,
        version: TextVersion,
        tab: usize,
        depth: usize,
        keep: usize,
    ) {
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
    pub fn follow(&mut self, rope: &Rope, version: TextVersion, tab: usize) {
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

#[cfg(test)]
mod tests {

    fn v(n: u64) -> TextVersion {
        TextVersion::for_tests(n)
    }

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

    /// Rythme, Ruby, Lua… close their blocks with a word.
    #[test]
    fn the_end_of_a_block_folds_with_it() {
        let r = Rope::from("fn a(x)\n  if x then\n    1\n  else\n    2\n  end\nend\n\nb = 1\n");
        assert_eq!(block(&r, 0, 2), Some(6));
        assert_eq!(block(&r, 1, 2), Some(2), "`else` stays");
        assert_eq!(block(&r, 3, 2), Some(5));
        let lua = Rope::from("each(function()\n  go()\nend)\n");
        assert_eq!(block(&lua, 0, 2), Some(2));
        let python = Rope::from("def f():\n    a()\nend = 1\nendless()\n");
        assert_eq!(block(&python, 0, 4), Some(1), "a name is not a closing");
        for text in [
            "for x in y:\n    a()\nend, start = 1, 2\n",
            "for x in y:  # all\n    a()\nend\n",
        ] {
            assert_eq!(block(&Rope::from(text), 0, 4), Some(1), "{text}");
        }
        let table = Rope::from("on(\n  function()\n    go()\n  end, 3)\n");
        assert_eq!(block(&table, 1, 2), Some(3));
    }

    #[test]
    fn the_words_of_a_shell_close_their_blocks() {
        let last = |text: &str, line| block(&Rope::from(text), line, 2);
        let text = "if a; then\n  b\nelse\n  c\nfi\n";
        assert_eq!(last(text, 0), Some(1), "`else` stays");
        assert_eq!(last(text, 2), Some(4));
        assert_eq!(last("if a\nthen\n  b\nfi >&2\n", 1), Some(3));
        assert_eq!(
            last("while read -r l; do\n  a\ndone < list\nb\n", 0),
            Some(2)
        );
        assert_eq!(last("ls | while read -r l; do\n  a\ndone\n", 0), Some(2));
        assert_eq!(last("case $1 in\n  a) b ;;\nesac\n", 0), Some(2));
        assert_eq!(last("for a in b # all\ndo\n  c\ndone | sort\n", 1), Some(3));
        assert_eq!(last("total() {\n  a\n} >&2\n", 0), Some(2));
        // The word of another block, and names.
        assert_eq!(last("if a; then\n  b\ndone\n", 0), Some(1));
        assert_eq!(last("while a:\n  b\ndone = 1\n", 0), Some(1));
        assert_eq!(last("while a:\n  b\ndone\n", 0), Some(1));
        assert_eq!(last("for (a in b)\n  c()\ndone(a)\n", 0), Some(1));
        assert_eq!(last("if (a)\n  b();\nfile = 1;\n", 0), Some(1));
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
    fn a_line_above_is_found_reading_backwards_as_line_by_line() {
        // Tabs, blank lines, line breaks of Windows, characters of several
        // bytes, over many pieces of the text.
        let parts = [
            "fn a() {", "    b();", "", "  \t", "\tc();", "    \r", "  é😀", "}\r", "\t\td", "x",
        ];
        let mut text = String::new();
        for i in 0..1_200 {
            text.push_str(parts[(i * 7 + i / 13) % parts.len()]);
            text.push('\n');
        }
        let r = Rope::from(text.as_str());
        let lines = r.len_lines();
        for tab in [1, 4, 8] {
            let indent = |l: usize| indentation(&r.line(l), tab);
            for before in (0..lines).step_by(53).chain([0, 1, 2, lines - 1]) {
                for limit in 0..6 {
                    let naive = (0..before)
                        .rev()
                        .find(|&l| indent(l).is_some_and(|c| c < limit));
                    assert_eq!(
                        up(&r, before, tab, |i| i.is_some_and(|c| c < limit)),
                        naive,
                        "before {before}, under {limit}, tab {tab}"
                    );
                }
                let blank = (0..before).rev().find(|&l| indent(l).is_none());
                assert_eq!(up(&r, before, tab, |i| i.is_none()), blank);
            }
        }
        assert_eq!(up(&Rope::from("a\nb"), 1, 4, |_| true), Some(0));
        assert_eq!(up(&Rope::from(""), 0, 4, |_| true), None);
    }

    #[test]
    fn the_blocks_are_looked_for_again_only_when_the_lines_they_read_change() {
        // A long block: its head is far above the line asked about.
        let mut text = String::from("fn main() {\n    if a {\n");
        for _ in 0..500 {
            text.push_str("        b();\n");
        }
        text.push_str("    }\n}\n");
        let mut r = Rope::from(text.as_str());
        let mut kept = Enclosing::default();
        assert_eq!(kept.of(&r, 300, 4), [0, 1]);
        assert_eq!(kept.of(&r, 300, 4), [0, 1]);
        assert_eq!(kept.looked, 1, "the same text");
        // Typing below, near or far: the head is not looked for again.
        for line in [450, 301] {
            let below = r.line_to_char(line + 1) - 1;
            r.insert(below, "x");
            assert_eq!(kept.of(&r, 300, 4), enclosing(&r, 300, 4));
            assert_eq!(kept.looked, 1, "a change at line {line}");
        }
        // A blank line below, in the same block: the two lines between are
        // read, not the block up to its head.
        let blank = r.line_to_char(302);
        r.insert(blank, "\n");
        assert_eq!(kept.of(&r, 302, 4), [0, 1]);
        assert_eq!(kept.of(&r, 302, 4), enclosing(&r, 302, 4));
        assert_eq!(kept.looked, 1, "the same block");
        // Under the blank line, a change of the indentation of its block:
        // looked for again.
        let next = r.line_to_char(303);
        r.remove(next, next + 4);
        assert_eq!(kept.of(&r, 302, 4), enclosing(&r, 302, 4));
        assert_eq!(kept.of(&r, 302, 4), [0]);
        assert_eq!(kept.looked, 2);
        // The line itself, or one above: looked for again, and right.
        let on = r.line_to_char(301) - 1;
        r.insert(on, "y");
        assert_eq!(kept.of(&r, 300, 4), enclosing(&r, 300, 4));
        assert_eq!(kept.looked, 3, "a change on the line");
        let above = r.line_to_char(1);
        r.remove(above, r.line_to_char(2));
        assert_eq!(kept.of(&r, 300, 4), enclosing(&r, 300, 4));
        assert_eq!(kept.of(&r, 300, 4), [0]);
        assert_eq!(kept.looked, 4, "a change above");
        // Another tab size: looked for again.
        kept.of(&r, 300, 8);
        assert_eq!(kept.looked, 5);
    }

    #[test]
    fn scrolling_through_a_long_block_reads_only_the_lines_scrolled() {
        // The sticky lines of a block of 200 000 lines: its head was looked
        // for back up the whole block at each new line at the top.
        let mut text = String::from("fn main() {\n    if a {\n");
        for i in 0..200_000 {
            text.push_str(if i % 7 == 3 { "\n" } else { "        b();\n" });
        }
        text.push_str("    }\n}\n");
        let r = Rope::from(text.as_str());
        let mut kept = Enclosing::default();
        for line in (150_000..150_400).chain((149_000..150_000).rev()) {
            assert_eq!(kept.of(&r, line, 4), [0, 1], "line {line}");
        }
        assert_eq!(kept.looked, 1);
        // Out of the block, past its end: its own blocks.
        let end = r.len_lines() - 3;
        assert_eq!(kept.of(&r, end, 4), enclosing(&r, end, 4));
        assert_eq!(kept.of(&r, end + 1, 4), enclosing(&r, end + 1, 4));
    }

    #[test]
    fn the_blocks_kept_are_those_found_afresh_in_any_order() {
        // Blocks in blocks, braces, blank lines and heads on several lines,
        // asked about in a shuffled order.
        let parts = [
            "fn a() {",
            "    if b {",
            "        c();",
            "",
            "        d();",
            "    }",
            "    e(",
            "        f,",
            "    ) {",
            "        g();",
            "    }",
            "}",
            "h:",
            "    i",
            "        j",
            "    k",
        ];
        let mut text = String::new();
        for i in 0..2_000 {
            text.push_str(parts[(i * 5 + i / 17) % parts.len()]);
            text.push('\n');
        }
        let r = Rope::from(text.as_str());
        let lines = r.len_lines();
        let mut kept = Enclosing::default();
        let mut line = 7;
        for _ in 0..3_000 {
            line = (line * 31 + 17) % lines;
            let near = (line + lines - 2) % lines;
            for l in [line, near, (near + 3) % lines] {
                assert_eq!(kept.of(&r, l, 4), enclosing(&r, l, 4), "line {l}");
            }
        }
    }

    #[test]
    fn rows_and_lines() {
        let r = rope();
        let mut f = Folds::default();
        assert!(f.fold(&r, v(1), 4, 2));
        // Lines 3 and 4 are hidden.
        assert_eq!(f.rows(r.len_lines()), r.len_lines() - 2);
        assert_eq!(f.row_of(2), 2);
        assert_eq!(f.row_of(3), 2);
        assert_eq!(f.row_of(5), 3);
        assert_eq!(f.line_of(2), 2);
        assert_eq!(f.line_of(3), 5);
        assert_eq!(f.folded_at(2), Some(4));
        assert!(f.is_hidden(4) && !f.is_hidden(5));
        assert!(f.fold(&r, v(1), 4, 9));
        assert_eq!(f.line_of(7), 9);
        assert_eq!(f.line_of(8), 12);
        assert_eq!(f.row_of(12), 8);
        for row in 0..f.rows(r.len_lines()) {
            assert_eq!(f.row_of(f.line_of(row)), row);
        }
        // The outer block hides the inner one, which is kept.
        assert!(f.fold(&r, v(1), 4, 0));
        assert_eq!(f.line_of(1), 8);
        assert!(f.unfold(&r, v(1), 4, 0));
        assert_eq!(f.folded_at(2), Some(4), "the inner one is folded again");
    }

    #[test]
    fn folds_follow_the_text() {
        let mut r = rope();
        let mut f = Folds::default();
        f.fold(&r, v(1), 4, 2);
        f.fold(&r, v(1), 4, 9);
        // Two lines above: both move down.
        r.insert(0, "// a\n// b\n");
        f.follow(&r, v(2), 4);
        assert_eq!(f.folded_at(4), Some(6));
        assert_eq!(f.folded_at(11), Some(13));
        // Typing on the first line of a fold keeps it.
        let at = r.line_to_char(4) + 8;
        r.insert(at, "!");
        f.follow(&r, v(3), 4);
        assert_eq!(f.folded_at(4), Some(6));
        // Taking away the line of the second fold opens it.
        let (a, b) = (r.line_to_char(10), r.line_to_char(12));
        r.remove(a, b);
        f.follow(&r, v(4), 4);
        assert_eq!(f.folded_at(4), Some(6));
        assert!(f.heads.len() == 1);
    }

    #[test]
    fn revealing_a_line_and_folding_around() {
        let r = rope();
        let mut f = Folds::default();
        f.fold_all(&r, v(1), 4, None);
        assert_eq!(f.heads, [0, 2, 9]);
        assert!(f.reveal(&r, v(1), 4, 3));
        assert!(!f.is_hidden(3));
        f.unfold_all();
        assert!(f.fold_around(&r, v(1), 4, 6), "the block of `main`");
        assert_eq!(f.folded_at(0), Some(7));
        f.unfold_all();
        assert!(f.fold_around(&r, v(1), 4, 3), "the block of the `if`");
        assert_eq!(f.folded_at(2), Some(4));
        assert!(f.fold_around(&r, v(1), 4, 2), "then the one around it");
        f.unfold_all();
        assert!(f.fold_around(&r, v(1), 4, 7), "a closing brace: its block");
        assert_eq!(f.folded_at(0), Some(7));
        f.unfold_all();
        assert!(f.fold_around(&r, v(1), 4, 4), "the brace of the `if`");
        assert_eq!(f.folded_at(2), Some(4));
        f.fold_around(&r, v(1), 4, 2);
        assert_eq!(f.folded_at(0), Some(7));
        f.unfold_all();
        f.fold_all(&r, v(1), 4, Some(1));
        assert_eq!(f.heads, [0, 9], "only the first level");
    }

    #[test]
    fn folding_to_a_level() {
        let r = rope();
        let mut f = Folds::default();
        f.fold_level(&r, v(1), 4, 0, 0);
        assert_eq!(f.heads, [0, 9], "level 1: the functions");
        f.fold_level(&r, v(1), 4, 1, 0);
        assert_eq!(f.heads, [2], "level 2: the `if`, the functions open");
        assert!(!f.is_hidden(1) && f.is_hidden(3));
        // The caret inside `other`: its block stays open.
        f.fold_level(&r, v(1), 4, 0, 10);
        assert_eq!(f.heads, [0]);
        f.fold_level(&r, v(1), 4, 3, 0);
        assert!(f.heads.is_empty(), "nothing that deep");
    }
}
