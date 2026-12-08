//! The path of a file being typed in the code: in a string
//! (`"./assets/lo`), a Markdown link (`](docs/gu`) or a CSS `url(img/`.
//! The editor lists the files of its folder as one types.

/// The path typed just before the caret, from the text of the line
/// before it: what follows the opening quote, `](` or `url(`. Only what
/// looks like a path of the disk: `./x`, `../x`, `/x` or `dir/x`, with no
/// space and no address (`https://`, `//cdn`).
pub fn typed(before: &str) -> Option<&str> {
    let start = opened_at(before)?;
    let path = &before[start..];
    if path.is_empty()
        || path.contains(char::is_whitespace)
        || path.contains("://")
        || path.starts_with("//")
        || path.contains([
            '"', '\'', '`', '(', ')', '<', '>', '{', '}', '$', '*', '?', '|',
        ])
    {
        return None;
    }
    let looks_like = path.starts_with("./")
        || path.starts_with("../")
        || path.starts_with('/')
        || path.contains('/');
    looks_like.then_some(path)
}

/// Where the text of the string, link or `url(` open at the end of the
/// line starts, in bytes.
fn opened_at(before: &str) -> Option<usize> {
    let mut open: Option<(char, usize)> = None;
    let mut escaped = false;
    for (i, c) in before.char_indices() {
        match open {
            Some((q, _)) => {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == q {
                    open = None;
                }
            }
            None if matches!(c, '"' | '\'' | '`') => open = Some((c, i + 1)),
            None => {}
        }
    }
    if let Some((_, at)) = open {
        return Some(at);
    }
    // A Markdown link or a CSS url( left open.
    let link = before.rfind("](").map(|i| i + 2);
    let url = before.rfind("url(").map(|i| i + 4);
    let at = link.max(url)?;
    (!before[at..].contains(')')).then_some(at)
}

/// The folder part of a typed path and the name begun in it:
/// `assets/im` → (`assets/`, `im`).
pub fn split(path: &str) -> (&str, &str) {
    match path.rfind('/') {
        Some(i) => (&path[..=i], &path[i + 1..]),
        None => ("", path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_found_in_strings_links_and_urls() {
        assert_eq!(typed(r#"<img src="assets/lo"#), Some("assets/lo"));
        assert_eq!(typed(r#"import x from './comp"#), Some("./comp"));
        assert_eq!(typed(r#"open("../data/"#), Some("../data/"));
        assert_eq!(typed(r#"x = "/static/"#), Some("/static/"));
        assert_eq!(typed("See [the guide](docs/gu"), Some("docs/gu"));
        assert_eq!(typed("background: url(img/b"), Some("img/b"));
        assert_eq!(typed(r#"a = `./src/"#), Some("./src/"));
    }

    #[test]
    fn other_text_is_not_a_path() {
        assert_eq!(typed(r#"say("hello"#), None);
        assert_eq!(typed(r#"x = "a b/c"#), None);
        assert_eq!(typed(r#"href="https://example.com/"#), None);
        assert_eq!(typed(r#"src="//cdn.example.com/"#), None);
        assert_eq!(typed(r#"done("a/b") + c/d"#), None);
        assert_eq!(typed("x = a / b"), None);
        assert_eq!(typed(r#"s = "it\"s/"#), None);
        assert_eq!(typed("[x](a/b) and c/"), None);
    }

    #[test]
    fn a_path_splits_into_its_folder_and_name() {
        assert_eq!(split("assets/im"), ("assets/", "im"));
        assert_eq!(split("./"), ("./", ""));
        assert_eq!(split("../a/b/c.p"), ("../a/b/", "c.p"));
        assert_eq!(split("x"), ("", "x"));
    }
}
