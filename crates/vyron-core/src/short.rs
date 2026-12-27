//! A long text cut to be shown, or sent: its start and its end.

/// A text of at most `max` characters: its start and, mostly, its end.
pub fn shorten(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_owned();
    }
    ends(text, text, count, max)
}

/// The start of `first` and the end of `last`, in `max` characters, for a
/// text of `count` that has both.
pub fn ends(first: &str, last: &str, count: usize, max: usize) -> String {
    let head = max * 3 / 10;
    let start: String = first.chars().take(head).collect();
    let skipped = last.chars().count().saturating_sub(max - head);
    let end: String = last.chars().skip(skipped).collect();
    let left = count.saturating_sub(start.chars().count() + end.chars().count());
    format!("{start}\n… ({left} characters left out) …\n{end}")
}
