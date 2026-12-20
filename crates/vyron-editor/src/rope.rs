//! The rope of VYRON: the text of a document, as a balanced tree of small
//! pieces.
//!
//! - Inserting or removing text costs `O(log n)`, whatever the size of the
//!   document, so a file of a million lines stays as fast as a small one.
//! - Finding a line, or the line of a position, costs `O(log n)` too: every
//!   node knows how many bytes, characters and line breaks it holds.
//! - The tree is persistent: a copy shares every piece with the original
//!   (`Arc`), so keeping the text of each step for undo costs almost nothing.
//!
//! Positions are counted in characters (Unicode scalar values). Lines are
//! separated by `\n` only: line endings are made uniform when a file is read.

use std::fmt;
use std::sync::Arc;

/// The largest piece of text in a leaf, in bytes.
const MAX_LEAF: usize = 1024;

/// What a node holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Info {
    bytes: usize,
    chars: usize,
    newlines: usize,
    leaves: usize,
}

impl Info {
    fn of(text: &str) -> Info {
        Info {
            bytes: text.len(),
            chars: text.chars().count(),
            newlines: text.bytes().filter(|b| *b == b'\n').count(),
            leaves: 1,
        }
    }

    fn join(self, other: Info) -> Info {
        Info {
            bytes: self.bytes + other.bytes,
            chars: self.chars + other.chars,
            newlines: self.newlines + other.newlines,
            leaves: self.leaves + other.leaves,
        }
    }
}

#[derive(Debug)]
enum Node {
    Leaf {
        text: String,
        info: Info,
    },
    Branch {
        left: Arc<Node>,
        right: Arc<Node>,
        info: Info,
        height: u32,
    },
}

impl Node {
    fn info(&self) -> Info {
        match self {
            Node::Leaf { info, .. } | Node::Branch { info, .. } => *info,
        }
    }

    fn height(&self) -> u32 {
        match self {
            Node::Leaf { .. } => 0,
            Node::Branch { height, .. } => *height,
        }
    }

    fn chars(&self) -> usize {
        self.info().chars
    }
}

fn leaf(text: String) -> Arc<Node> {
    let info = Info::of(&text);
    Arc::new(Node::Leaf { text, info })
}

fn branch(left: Arc<Node>, right: Arc<Node>) -> Arc<Node> {
    let info = left.info().join(right.info());
    let height = left.height().max(right.height()) + 1;
    Arc::new(Node::Branch {
        left,
        right,
        info,
        height,
    })
}

/// The byte index of the character `char_idx` of `text` (or its length).
fn byte_of(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map_or(text.len(), |(b, _)| b)
}

/// [`byte_of`] in a leaf: at once when each of its characters is one byte,
/// as in most code.
fn byte_in(text: &str, info: &Info, char_idx: usize) -> usize {
    if info.bytes == info.chars {
        char_idx.min(text.len())
    } else {
        byte_of(text, char_idx)
    }
}

/// The characters of a leaf before one of its bytes.
fn chars_before(text: &str, info: &Info, byte: usize) -> usize {
    if info.bytes == info.chars {
        byte
    } else {
        text.as_bytes()[..byte]
            .iter()
            .filter(|b| (**b & 0xC0) != 0x80)
            .count()
    }
}

/// Cuts a text into leaves of at most `MAX_LEAF` bytes, on character boundaries.
fn leaves_of(text: &str) -> Vec<Arc<Node>> {
    let mut leaves = Vec::with_capacity(text.len() / MAX_LEAF + 1);
    let mut rest = text;
    while rest.len() > MAX_LEAF {
        let mut cut = MAX_LEAF;
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        leaves.push(leaf(rest[..cut].to_owned()));
        rest = &rest[cut..];
    }
    if !rest.is_empty() || leaves.is_empty() {
        leaves.push(leaf(rest.to_owned()));
    }
    leaves
}

/// A balanced tree over leaves, in order.
fn build(leaves: &[Arc<Node>]) -> Arc<Node> {
    match leaves {
        [] => leaf(String::new()),
        [one] => one.clone(),
        _ => {
            let mid = leaves.len() / 2;
            branch(build(&leaves[..mid]), build(&leaves[mid..]))
        }
    }
}

/// Puts two balanced trees side by side and keeps the result balanced.
fn join(a: Arc<Node>, b: Arc<Node>) -> Arc<Node> {
    if a.chars() == 0 {
        return b;
    }
    if b.chars() == 0 {
        return a;
    }
    let (ha, hb) = (a.height(), b.height());
    if ha > hb + 1
        && let Node::Branch { left, right, .. } = &*a
    {
        let joined = join(right.clone(), b);
        return balance(left.clone(), joined);
    }
    if hb > ha + 1
        && let Node::Branch { left, right, .. } = &*b
    {
        let joined = join(a, left.clone());
        return balance(joined, right.clone());
    }
    if let (Node::Leaf { text: ta, .. }, Node::Leaf { text: tb, .. }) = (&*a, &*b)
        && ta.len() + tb.len() <= MAX_LEAF
    {
        let mut text = String::with_capacity(ta.len() + tb.len());
        text.push_str(ta);
        text.push_str(tb);
        return leaf(text);
    }
    branch(a, b)
}

/// A branch over `l` and `r`, rotated when one side is two levels higher.
fn balance(l: Arc<Node>, r: Arc<Node>) -> Arc<Node> {
    let (hl, hr) = (l.height(), r.height());
    if hl > hr + 1
        && let Node::Branch {
            left: ll,
            right: lr,
            ..
        } = &*l
    {
        if ll.height() >= lr.height() {
            return branch(ll.clone(), branch(lr.clone(), r));
        }
        if let Node::Branch {
            left: lrl,
            right: lrr,
            ..
        } = &**lr
        {
            return branch(branch(ll.clone(), lrl.clone()), branch(lrr.clone(), r));
        }
    }
    if hr > hl + 1
        && let Node::Branch {
            left: rl,
            right: rr,
            ..
        } = &*r
    {
        if rr.height() >= rl.height() {
            return branch(branch(l, rl.clone()), rr.clone());
        }
        if let Node::Branch {
            left: rll,
            right: rlr,
            ..
        } = &**rl
        {
            return branch(branch(l, rll.clone()), branch(rlr.clone(), rr.clone()));
        }
    }
    branch(l, r)
}

fn insert(node: &Arc<Node>, at: usize, text: &str) -> Arc<Node> {
    match &**node {
        Node::Leaf { text: own, info } => {
            let b = byte_in(own, info, at);
            if own.len() + text.len() <= MAX_LEAF {
                let mut s = String::with_capacity(own.len() + text.len());
                s.push_str(&own[..b]);
                s.push_str(text);
                s.push_str(&own[b..]);
                leaf(s)
            } else {
                let left = build(&leaves_of(&own[..b]));
                let middle = build(&leaves_of(text));
                let right = build(&leaves_of(&own[b..]));
                join(join(left, middle), right)
            }
        }
        Node::Branch { left, right, .. } => {
            let lc = left.chars();
            if at <= lc {
                join(insert(left, at, text), right.clone())
            } else {
                join(left.clone(), insert(right, at - lc, text))
            }
        }
    }
}

fn remove(node: &Arc<Node>, start: usize, end: usize) -> Arc<Node> {
    if start >= end {
        return node.clone();
    }
    match &**node {
        Node::Leaf { text, info } => {
            let (bs, be) = (byte_in(text, info, start), byte_in(text, info, end));
            let mut s = String::with_capacity(text.len() - (be - bs));
            s.push_str(&text[..bs]);
            s.push_str(&text[be..]);
            leaf(s)
        }
        Node::Branch { left, right, .. } => {
            let lc = left.chars();
            if end <= lc {
                join(remove(left, start, end), right.clone())
            } else if start >= lc {
                join(left.clone(), remove(right, start - lc, end - lc))
            } else {
                join(remove(left, start, lc), remove(right, 0, end - lc))
            }
        }
    }
}

/// The text of a document.
#[derive(Clone)]
pub struct Rope {
    root: Arc<Node>,
}

impl Rope {
    /// An empty text.
    pub fn new() -> Rope {
        Rope {
            root: leaf(String::new()),
        }
    }

    /// The number of characters.
    pub fn len_chars(&self) -> usize {
        self.root.info().chars
    }

    /// The number of bytes, in UTF-8.
    pub fn len_bytes(&self) -> usize {
        self.root.info().bytes
    }

    /// The whole text, in one string made at its size at once: grown by
    /// doubling, a copy of a big file would leave blocks of its sizes
    /// behind it in the memory of the program.
    pub fn text(&self) -> String {
        let mut text = String::with_capacity(self.len_bytes());
        for chunk in self.chunks() {
            text.push_str(chunk);
        }
        text
    }

    /// The number of lines: one more than the line breaks.
    pub fn len_lines(&self) -> usize {
        self.root.info().newlines + 1
    }

    /// Whether the text is empty.
    pub fn is_empty(&self) -> bool {
        self.len_chars() == 0
    }

    /// Inserts `text` before the character `at` (clamped to the end).
    pub fn insert(&mut self, at: usize, text: &str) {
        if text.is_empty() {
            return;
        }
        let at = at.min(self.len_chars());
        self.root = insert(&self.root, at, text);
        self.compact_if_fragmented();
    }

    /// Removes the characters from `start` to `end` (clamped).
    pub fn remove(&mut self, start: usize, end: usize) {
        let end = end.min(self.len_chars());
        if start >= end {
            return;
        }
        self.root = remove(&self.root, start, end);
        self.compact_if_fragmented();
    }

    /// Many small edits leave small leaves behind: when there are far more
    /// leaves than needed, the tree is built again from its text.
    fn compact_if_fragmented(&mut self) {
        let info = self.root.info();
        if info.leaves > 32 + 4 * (info.bytes / MAX_LEAF) {
            self.root = build(&leaves_of(&self.to_string()));
        }
    }

    /// The pieces of the text, in order.
    pub fn chunks(&self) -> Chunks<'_> {
        Chunks {
            stack: vec![&self.root],
        }
    }

    /// The pieces of the text before a position, from the last to the
    /// first: to read the text backwards without going down the tree for
    /// each line.
    pub fn chunks_before(&self, end: usize) -> ChunksBack<'_> {
        let mut end = end.min(self.len_chars());
        let mut stack = Vec::new();
        let mut node = &self.root;
        loop {
            match &**node {
                Node::Branch { left, right, .. } => {
                    let lc = left.chars();
                    if end <= lc {
                        node = left;
                    } else {
                        stack.push(left);
                        end -= lc;
                        node = right;
                    }
                }
                Node::Leaf { text, .. } => {
                    let cut = text.char_indices().nth(end).map_or(text.len(), |(i, _)| i);
                    return ChunksBack {
                        first: Some(&text[..cut]),
                        stack,
                    };
                }
            }
        }
    }

    /// The character at a position.
    pub fn char_at(&self, at: usize) -> Option<char> {
        if at >= self.len_chars() {
            return None;
        }
        let mut node = &self.root;
        let mut at = at;
        loop {
            match &**node {
                Node::Leaf { text, info } => return text[byte_in(text, info, at)..].chars().next(),
                Node::Branch { left, right, .. } => {
                    if at < left.chars() {
                        node = left;
                    } else {
                        at -= left.chars();
                        node = right;
                    }
                }
            }
        }
    }

    /// The text between two positions (clamped).
    pub fn slice(&self, start: usize, end: usize) -> String {
        let end = end.min(self.len_chars());
        let mut out = String::new();
        if start >= end {
            return out;
        }
        fn walk(node: &Node, start: usize, end: usize, out: &mut String) {
            match node {
                Node::Leaf { text, info } => {
                    out.push_str(&text[byte_in(text, info, start)..byte_in(text, info, end)]);
                }
                Node::Branch { left, right, .. } => {
                    let lc = left.chars();
                    if start < lc {
                        walk(left, start, end.min(lc), out);
                    }
                    if end > lc {
                        walk(right, start.saturating_sub(lc), end - lc, out);
                    }
                }
            }
        }
        walk(&self.root, start, end, &mut out);
        out
    }

    /// The position of the first character of a line (clamped to the last line).
    pub fn line_to_char(&self, line: usize) -> usize {
        let line = line.min(self.len_lines() - 1);
        if line == 0 {
            return 0;
        }
        // The position just after the `line`-th line break.
        let mut node = &self.root;
        let mut wanted = line;
        let mut before = 0;
        loop {
            match &**node {
                Node::Leaf { text, info } => {
                    // A line break is one byte, never part of another
                    // character: found among the bytes, not the characters.
                    let mut seen = 0;
                    for (b, byte) in text.bytes().enumerate() {
                        if byte == b'\n' {
                            seen += 1;
                            if seen == wanted {
                                return before + chars_before(text, info, b + 1);
                            }
                        }
                    }
                    return before + info.chars;
                }
                Node::Branch { left, right, .. } => {
                    let ln = left.info().newlines;
                    if wanted <= ln {
                        node = left;
                    } else {
                        wanted -= ln;
                        before += left.chars();
                        node = right;
                    }
                }
            }
        }
    }

    /// The line of a position (clamped to the end).
    pub fn char_to_line(&self, at: usize) -> usize {
        let mut at = at.min(self.len_chars());
        let mut node = &self.root;
        let mut lines = 0;
        loop {
            match &**node {
                Node::Leaf { text, info } => {
                    let b = byte_in(text, info, at);
                    return lines + text.as_bytes()[..b].iter().filter(|c| **c == b'\n').count();
                }
                Node::Branch { left, right, .. } => {
                    if at < left.chars() {
                        node = left;
                    } else {
                        at -= left.chars();
                        lines += left.info().newlines;
                        node = right;
                    }
                }
            }
        }
    }

    /// The number of characters of a line, without its line break.
    pub fn line_len(&self, line: usize) -> usize {
        let start = self.line_to_char(line);
        let end = if line + 1 < self.len_lines() {
            self.line_to_char(line + 1) - 1
        } else {
            self.len_chars()
        };
        end - start
    }

    /// The text of a line, without its line break.
    pub fn line(&self, line: usize) -> String {
        let start = self.line_to_char(line);
        let end = if line + 1 < self.len_lines() {
            self.line_to_char(line + 1) - 1
        } else {
            self.len_chars()
        };
        self.slice(start, end)
    }

    /// The depth of the tree: stays close to `log2` of the number of leaves.
    pub fn depth(&self) -> u32 {
        self.root.height()
    }

    /// How many characters this text and another have in common at their
    /// start. The pieces both share (an edit keeps every piece it does not
    /// touch) are skipped whole, so it costs little after a small edit.
    pub fn common_prefix(&self, other: &Rope) -> usize {
        common(&self.root, &other.root, false)
    }

    /// How many characters this text and another have in common at their end.
    pub fn common_suffix(&self, other: &Rope) -> usize {
        common(&self.root, &other.root, true)
    }
}

/// The characters two trees have in common at their start (or their end,
/// `back`): two walks over their leaves, side by side.
fn common(a: &Arc<Node>, b: &Arc<Node>, back: bool) -> usize {
    let (mut sa, mut sb) = (vec![a], vec![b]);
    // In the leaf each walk is in, the characters already compared.
    let (mut oa, mut ob) = (0, 0);
    let mut count = 0;
    let open = |stack: &mut Vec<&Arc<Node>>| {
        if let Some(node) = stack.pop()
            && let Node::Branch { left, right, .. } = &**node
        {
            if back {
                stack.extend([left, right]);
            } else {
                stack.extend([right, left]);
            }
        }
    };
    loop {
        let (Some(&x), Some(&y)) = (sa.last(), sb.last()) else {
            return count;
        };
        if oa == 0 && ob == 0 && Arc::ptr_eq(x, y) {
            count += x.chars();
            sa.pop();
            sb.pop();
            continue;
        }
        match (&**x, &**y) {
            (Node::Branch { .. }, Node::Leaf { .. }) => open(&mut sa),
            (Node::Leaf { .. }, Node::Branch { .. }) => open(&mut sb),
            (Node::Branch { .. }, Node::Branch { .. }) => {
                if x.chars() >= y.chars() {
                    open(&mut sa);
                } else {
                    open(&mut sb);
                }
            }
            (Node::Leaf { text: tx, info: ix }, Node::Leaf { text: ty, info: iy }) => {
                let same = if back {
                    tx.chars()
                        .rev()
                        .skip(oa)
                        .zip(ty.chars().rev().skip(ob))
                        .take_while(|(p, q)| p == q)
                        .count()
                } else {
                    tx.chars()
                        .skip(oa)
                        .zip(ty.chars().skip(ob))
                        .take_while(|(p, q)| p == q)
                        .count()
                };
                count += same;
                oa += same;
                ob += same;
                let (ends_a, ends_b) = (oa == ix.chars, ob == iy.chars);
                if !ends_a && !ends_b {
                    return count;
                }
                if ends_a {
                    sa.pop();
                    oa = 0;
                }
                if ends_b {
                    sb.pop();
                    ob = 0;
                }
            }
        }
    }
}

impl Default for Rope {
    fn default() -> Self {
        Rope::new()
    }
}

impl From<&str> for Rope {
    fn from(text: &str) -> Rope {
        Rope {
            root: build(&leaves_of(text)),
        }
    }
}

impl fmt::Display for Rope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for chunk in self.chunks() {
            f.write_str(chunk)?;
        }
        Ok(())
    }
}

impl fmt::Debug for Rope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Rope({} chars, {} lines)",
            self.len_chars(),
            self.len_lines()
        )
    }
}

/// The pieces of a rope, in order.
pub struct Chunks<'a> {
    stack: Vec<&'a Arc<Node>>,
}

impl<'a> Iterator for Chunks<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        while let Some(node) = self.stack.pop() {
            match &**node {
                Node::Leaf { text, .. } => {
                    if !text.is_empty() {
                        return Some(text);
                    }
                }
                Node::Branch { left, right, .. } => {
                    self.stack.push(right);
                    self.stack.push(left);
                }
            }
        }
        None
    }
}

/// The pieces of a text before a position, from the last (see
/// [`Rope::chunks_before`]).
pub struct ChunksBack<'a> {
    /// The end of the piece the position is in.
    first: Option<&'a str>,
    /// The trees before it, the last one on top.
    stack: Vec<&'a Arc<Node>>,
}

impl<'a> Iterator for ChunksBack<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        if let Some(first) = self.first.take()
            && !first.is_empty()
        {
            return Some(first);
        }
        while let Some(node) = self.stack.pop() {
            match &**node {
                Node::Leaf { text, .. } => {
                    if !text.is_empty() {
                        return Some(text);
                    }
                }
                Node::Branch { left, right, .. } => {
                    self.stack.push(left);
                    self.stack.push(right);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn char_slice(s: &str, start: usize, end: usize) -> String {
        s.chars()
            .skip(start)
            .take(end.saturating_sub(start))
            .collect()
    }

    fn naive_common(a: &str, b: &str, back: bool) -> usize {
        if back {
            a.chars()
                .rev()
                .zip(b.chars().rev())
                .take_while(|(p, q)| p == q)
                .count()
        } else {
            a.chars().zip(b.chars()).take_while(|(p, q)| p == q).count()
        }
    }

    #[test]
    fn what_two_texts_have_in_common() {
        let big: String = (0..3000).map(|i| format!("line {i}\n")).collect();
        let a = Rope::from(big.as_str());
        let mut b = a.clone();
        assert_eq!(a.common_prefix(&b), a.len_chars());
        b.insert(20_000, "é!");
        assert_eq!(a.common_prefix(&b), 20_000);
        assert_eq!(a.common_suffix(&b), a.len_chars() - 20_000);
        b.remove(5, 7);
        assert_eq!(a.common_prefix(&b), 5);
        let c = Rope::from("");
        assert_eq!(a.common_prefix(&c), 0);
        assert_eq!(c.common_suffix(&a), 0);
    }

    #[test]
    fn empty_text_has_one_line() {
        let r = Rope::new();
        assert_eq!(r.len_lines(), 1);
        assert_eq!(r.line(0), "");
        assert_eq!(r.line_to_char(5), 0);
        assert_eq!(r.char_to_line(3), 0);
    }

    #[test]
    fn lines_and_positions() {
        let r = Rope::from("fn main() {\n    println!(\"é\");\n}\n");
        assert_eq!(r.len_lines(), 4);
        assert_eq!(r.line(1), "    println!(\"é\");");
        assert_eq!(r.line(3), "");
        assert_eq!(r.line_to_char(1), 12);
        assert_eq!(r.char_to_line(12), 1);
        assert_eq!(r.char_to_line(11), 0);
        assert_eq!(r.line_len(1), 18);
        assert_eq!(r.char_at(0), Some('f'));
        assert_eq!(r.char_at(r.len_chars()), None);
    }

    #[test]
    fn large_texts_stay_shallow() {
        let line = "let value = compute(index) * 2; // ünïcödé\n";
        let text = line.repeat(50_000);
        let mut r = Rope::from(text.as_str());
        assert_eq!(r.len_lines(), 50_001);
        assert!(r.depth() < 20, "depth {}", r.depth());
        for i in 0..2_000 {
            r.insert((i * 7919) % r.len_chars(), "x");
        }
        assert!(r.depth() < 40, "depth {}", r.depth());
        assert_eq!(r.len_chars(), text.chars().count() + 2_000);
        assert!(r.line_to_char(r.char_to_line(123_456)) <= 123_456);
    }

    #[derive(Debug, Clone)]
    enum Op {
        Insert(usize, String),
        Remove(usize, usize),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            (any::<usize>(), "[a-zé€😀\n ]{0,40}").prop_map(|(at, s)| Op::Insert(at, s)),
            (any::<usize>(), 0usize..60).prop_map(|(at, n)| Op::Remove(at, n)),
        ]
    }

    proptest! {

        #![proptest_config(ProptestConfig::with_cases(200))]

    #[test]
    fn common_parts_match_a_plain_comparison(
        text in "[ab\né]{0,3000}",
        at in 0usize..3000,
        cut in 0usize..40,
        put in "[ab\n]{0,8}",
    ) {
        let a = Rope::from(text.as_str());
        let mut b = a.clone();
        let at = at.min(a.len_chars());
        b.remove(at, at + cut);
        b.insert(at, &put);
        let bs = b.to_string();
        prop_assert_eq!(a.common_prefix(&b), naive_common(&text, &bs, false));
        prop_assert_eq!(a.common_suffix(&b), naive_common(&text, &bs, true));
        let fresh = Rope::from(bs.as_str());
        prop_assert_eq!(a.common_prefix(&fresh), naive_common(&text, &bs, false));
        prop_assert_eq!(fresh.common_suffix(&a), naive_common(&bs, &text, true));
    }

        #[test]
        fn the_pieces_before_a_position_read_backwards_are_the_text_before_it(
            start in "[a-z\né😀]{0,5000}",
            ops in prop::collection::vec(op(), 0..20),
            end in any::<usize>(),
        ) {
            let mut rope = Rope::from(start.as_str());
            for op in ops {
                let len = rope.len_chars();
                match op {
                    Op::Insert(at, s) => rope.insert(at % (len + 1), &s),
                    Op::Remove(at, n) => {
                        let at = at % (len + 1);
                        rope.remove(at, (at + n).min(len));
                    }
                }
            }
            let end = end % (rope.len_chars() + 2);
            let mut pieces: Vec<&str> = rope.chunks_before(end).collect();
            prop_assert!(pieces.iter().all(|p| !p.is_empty()));
            pieces.reverse();
            prop_assert_eq!(pieces.concat(), rope.slice(0, end.min(rope.len_chars())));
        }

        #[test]
        fn behaves_like_a_string_in_ascii(start in "[a-z \n]{0,3000}", ops in prop::collection::vec(op(), 1..80)) {
            // Leaves of one byte a character: what most code is.
            let mut rope = Rope::from(start.as_str());
            let mut model: Vec<char> = start.chars().collect();
            for op in ops {
                match op {
                    Op::Insert(at, s) => {
                        let at = at % (model.len() + 1);
                        let s: String = s.chars().filter(char::is_ascii).collect();
                        rope.insert(at, &s);
                        model.splice(at..at, s.chars());
                    }
                    Op::Remove(at, n) => {
                        let at = at % (model.len() + 1);
                        let end = (at + n).min(model.len());
                        rope.remove(at, end);
                        model.drain(at..end);
                    }
                }
            }
            let model: String = model.into_iter().collect();
            prop_assert_eq!(rope.to_string(), model.clone());
            let lines: Vec<&str> = model.split('\n').collect();
            prop_assert_eq!(rope.len_lines(), lines.len());
            let mut pos = 0;
            for (i, line) in lines.iter().enumerate() {
                prop_assert_eq!(rope.line_to_char(i), pos);
                prop_assert_eq!(rope.line(i), (*line).to_owned());
                prop_assert_eq!(rope.char_to_line(pos), i);
                if !line.is_empty() {
                    prop_assert_eq!(rope.char_at(pos), line.chars().next());
                }
                pos += line.chars().count() + 1;
            }
            let n = model.chars().count();
            prop_assert_eq!(rope.slice(n / 3, n / 2), char_slice(&model, n / 3, n / 2));
        }

        #[test]
        fn behaves_like_a_string(start in "[a-z\né😀]{0,3000}", ops in prop::collection::vec(op(), 1..80)) {
            let mut rope = Rope::from(start.as_str());
            let mut model: Vec<char> = start.chars().collect();
            for op in ops {
                match op {
                    Op::Insert(at, s) => {
                        let at = at % (model.len() + 1);
                        rope.insert(at, &s);
                        model.splice(at..at, s.chars());
                    }
                    Op::Remove(at, n) => {
                        let at = at % (model.len() + 1);
                        let end = (at + n).min(model.len());
                        rope.remove(at, end);
                        model.drain(at..end);
                    }
                }
            }
            let model: String = model.into_iter().collect();
            prop_assert_eq!(rope.to_string(), model.clone());
            prop_assert_eq!(rope.len_chars(), model.chars().count());
            prop_assert_eq!(rope.len_bytes(), model.len());
            let lines: Vec<&str> = model.split('\n').collect();
            prop_assert_eq!(rope.len_lines(), lines.len());
            let mut pos = 0;
            for (i, line) in lines.iter().enumerate() {
                prop_assert_eq!(rope.line_to_char(i), pos);
                prop_assert_eq!(rope.line(i), (*line).to_owned());
                prop_assert_eq!(rope.char_to_line(pos), i);
                pos += line.chars().count() + 1;
            }
            let n = model.chars().count();
            prop_assert_eq!(rope.slice(n / 3, n / 2), char_slice(&model, n / 3, n / 2));
        }
    }
}
