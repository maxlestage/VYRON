//! Pasting a web address over words in Markdown.

/// Whether a text is a web address.
pub fn is_url(s: &str) -> bool {
    (s.starts_with("https://") || s.starts_with("http://"))
        && s.len() > 8
        && !s.contains(char::is_whitespace)
}

/// What pasting `pasted` over `selected` gives in Markdown: a link, when
/// an address is pasted over words.
pub fn paste_link(selected: &str, pasted: &str) -> Option<String> {
    let url = pasted.trim();
    (!selected.is_empty() && !selected.contains('\n') && !is_url(selected) && is_url(url))
        .then(|| format!("[{selected}]({url})"))
}
