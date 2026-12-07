//! The lines that changed between two texts, as the margin of the editor
//! shows them: added, modified, deleted.
//!
//! It is Myers' algorithm, after the lines alike at both ends are set
//! aside; a change too large to compare line by line counts as one block.

use std::ops::Range;

/// What a block of lines is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HunkKind {
    /// New lines.
    Added,
    /// Lines that are not the same any more.
    Modified,
    /// Lines that were removed: the block is between two lines.
    Deleted,
}

/// A block of lines that changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    /// What it is.
    pub kind: HunkKind,
    /// The lines of the old text, from 0.
    pub old: Range<usize>,
    /// The lines of the new text, from 0; empty for deleted lines, which
    /// were before `new.start`.
    pub new: Range<usize>,
}

/// The lines of `base` with the blocks of `now` that touch `lines` (lines of
/// `now`) taken in, and no other: to stage one change of a file. `None` when
/// no block touches them.
pub fn take_blocks<T: PartialEq + Clone>(
    base: &[T],
    now: &[T],
    lines: Range<usize>,
) -> Option<Vec<T>> {
    let touches = |h: &Hunk| {
        if h.new.is_empty() || lines.is_empty() {
            // Lines removed sit between two lines: touching is enough.
            h.new.start <= lines.end.max(lines.start) && lines.start <= h.new.end
        } else {
            h.new.start < lines.end && lines.start < h.new.end
        }
    };
    let taken: Vec<Hunk> = diff_lines(base, now).into_iter().filter(touches).collect();
    if taken.is_empty() {
        return None;
    }
    let mut out = base.to_vec();
    for h in taken.iter().rev() {
        out.splice(h.old.clone(), now[h.new.clone()].iter().cloned());
    }
    Some(out)
}

/// The most edits looked for line by line; past that, one block.
const MAX_EDITS: usize = 1200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Same,
    Delete,
    Insert,
}

/// The edits from `a` to `b`, or `None` past `MAX_EDITS`.
fn myers<T: PartialEq>(a: &[T], b: &[T]) -> Option<Vec<Op>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = (n + m) as usize;
    let off = max as isize + 1;
    let mut v = vec![0isize; 2 * max + 3];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    for d in 0..=(max.min(MAX_EDITS) as isize) {
        trace.push(v[(off - d) as usize..=(off + d) as usize].to_vec());
        let mut k = -d;
        while k <= d {
            let i = (off + k) as usize;
            let mut x = if k == -d || (k != d && v[i - 1] < v[i + 1]) {
                v[i + 1]
            } else {
                v[i - 1] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[i] = x;
            if x >= n && y >= m {
                return Some(backtrack(&trace, n, m, d));
            }
            k += 2;
        }
    }
    None
}

fn backtrack(trace: &[Vec<isize>], n: isize, m: isize, last: isize) -> Vec<Op> {
    let mut ops = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (0..=last).rev() {
        if d == 0 {
            while x > 0 && y > 0 {
                ops.push(Op::Same);
                x -= 1;
                y -= 1;
            }
            break;
        }
        let v = &trace[d as usize];
        let at = |k: isize| v[(k + d) as usize];
        let k = x - y;
        let prev_k = if k == -d || (k != d && at(k - 1) < at(k + 1)) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = at(prev_k);
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            ops.push(Op::Same);
            x -= 1;
            y -= 1;
        }
        ops.push(if x == prev_x { Op::Insert } else { Op::Delete });
        x = prev_x;
        y = prev_y;
    }
    ops.reverse();
    ops
}

/// The blocks of lines that differ from `old` to `new`.
pub fn diff_lines<T: PartialEq>(old: &[T], new: &[T]) -> Vec<Hunk> {
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old[head..]
        .iter()
        .rev()
        .zip(new[head..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (a, b) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    let block = |old: Range<usize>, new: Range<usize>| Hunk {
        kind: match (old.is_empty(), new.is_empty()) {
            (true, _) => HunkKind::Added,
            (_, true) => HunkKind::Deleted,
            _ => HunkKind::Modified,
        },
        old,
        new,
    };
    if a.is_empty() && b.is_empty() {
        return Vec::new();
    }
    let Some(ops) = myers(a, b) else {
        return vec![block(head..head + a.len(), head..head + b.len())];
    };
    let mut hunks = Vec::new();
    let (mut i, mut j) = (head, head);
    let mut start: Option<(usize, usize)> = None;
    for op in ops {
        match op {
            Op::Same => {
                if let Some((si, sj)) = start.take() {
                    hunks.push(block(si..i, sj..j));
                }
                i += 1;
                j += 1;
            }
            Op::Delete => {
                start.get_or_insert((i, j));
                i += 1;
            }
            Op::Insert => {
                start.get_or_insert((i, j));
                j += 1;
            }
        }
    }
    if let Some((si, sj)) = start {
        hunks.push(block(si..i, sj..j));
    }
    hunks
}

/// One line of a diff to show: from the old text, the new, or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffLine {
    /// The same in both: its numbers in the old and the new text.
    Same(usize, usize),
    /// Only in the old text.
    Removed(usize),
    /// Only in the new text.
    Added(usize),
    /// Lines left out between two blocks: how many.
    Skipped(usize),
}

/// The lines of a unified diff, with `context` lines around each block.
pub fn unified(hunks: &[Hunk], old_len: usize, new_len: usize, context: usize) -> Vec<DiffLine> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    for (k, h) in hunks.iter().enumerate() {
        // The lines alike before this block: some at the end of the
        // previous one, some at the start of this one.
        let same = h.old.start - i;
        let after_prev = if k == 0 { 0 } else { context.min(same) };
        let before = context.min(same - after_prev);
        for d in 0..after_prev {
            out.push(DiffLine::Same(i + d, j + d));
        }
        let skipped = same - after_prev - before;
        if skipped > 0 {
            out.push(DiffLine::Skipped(skipped));
        }
        for d in same - before..same {
            out.push(DiffLine::Same(i + d, j + d));
        }
        out.extend(h.old.clone().map(DiffLine::Removed));
        out.extend(h.new.clone().map(DiffLine::Added));
        i = h.old.end;
        j = h.new.end;
    }
    let rest = old_len.saturating_sub(i).min(new_len.saturating_sub(j));
    let shown = if hunks.is_empty() {
        0
    } else {
        context.min(rest)
    };
    for d in 0..shown {
        out.push(DiffLine::Same(i + d, j + d));
    }
    if rest > shown {
        out.push(DiffLine::Skipped(rest - shown));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<&str> {
        s.lines().collect()
    }

    #[test]
    fn finds_added_modified_and_deleted_lines() {
        let old = lines("a\nb\nc\nd\ne");
        let new = lines("a\nB\nc\nnew\nd");
        let h = diff_lines(&old, &new);
        assert_eq!(
            h,
            [
                Hunk {
                    kind: HunkKind::Modified,
                    old: 1..2,
                    new: 1..2
                },
                Hunk {
                    kind: HunkKind::Added,
                    old: 3..3,
                    new: 3..4
                },
                Hunk {
                    kind: HunkKind::Deleted,
                    old: 4..5,
                    new: 5..5
                },
            ]
        );
        assert!(diff_lines(&old, &old).is_empty());
        assert_eq!(diff_lines(&[] as &[&str], &old)[0].kind, HunkKind::Added);
    }

    #[test]
    fn a_huge_change_is_one_block() {
        let old: Vec<usize> = (0..5000).collect();
        let new: Vec<usize> = (0..5000).map(|i| i + 100_000).collect();
        let h = diff_lines(&old, &new);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].kind, HunkKind::Modified);
    }

    #[test]
    fn shows_a_unified_diff_with_context() {
        let old = lines("1\n2\n3\n4\n5\n6\n7\n8\n9");
        let new = lines("1\n2\n3\n4\nfive\n6\n7\n8\n9");
        let h = diff_lines(&old, &new);
        let u = unified(&h, old.len(), new.len(), 2);
        assert_eq!(
            u,
            [
                DiffLine::Skipped(2),
                DiffLine::Same(2, 2),
                DiffLine::Same(3, 3),
                DiffLine::Removed(4),
                DiffLine::Added(4),
                DiffLine::Same(5, 5),
                DiffLine::Same(6, 6),
                DiffLine::Skipped(2),
            ]
        );
    }

    #[test]
    fn takes_one_block_and_leaves_the_others() {
        let base = ["a", "b", "c", "d", "e"];
        let now = ["a", "B", "c", "d", "e", "f"];
        // Only the line changed at 1: the one added at the end stays out.
        assert_eq!(
            take_blocks(&base, &now, 1..2).unwrap(),
            ["a", "B", "c", "d", "e"]
        );
        assert_eq!(
            take_blocks(&base, &now, 5..6).unwrap(),
            ["a", "b", "c", "d", "e", "f"]
        );
        assert_eq!(
            take_blocks(&base, &now, 3..4),
            None,
            "nothing changed there"
        );
        // Removed lines, between two lines.
        let gone = ["a", "b", "e"];
        assert_eq!(take_blocks(&base, &gone, 2..2).unwrap(), ["a", "b", "e"]);
    }
}
