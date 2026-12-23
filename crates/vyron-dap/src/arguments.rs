//! The arguments the person types for the program to debug, on one line,
//! cut the same way on every system. No shell reads them: `*`, `$` and `~`
//! stay as they are typed.

/// A quote is open and never closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unclosed(pub char);

/// Cuts a line into arguments, at its spaces.
///
/// What is between `'…'` is kept as it is, and what is between `"…"` too,
/// spaces included. A backslash is a backslash, as the paths of Windows
/// need, except before a `"`: `\"` is a quote to give to the program, and
/// `\\"` a backslash, then a quote that opens or closes.
pub fn split(line: &str) -> Result<Vec<String>, Unclosed> {
    let mut out = Vec::new();
    // The argument being read; `""` is one, though empty.
    let mut current: Option<String> = None;
    let mut open: Option<char> = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, open) {
            ('\\', None | Some('"')) => {
                let mut count = 1;
                while chars.next_if_eq(&'\\').is_some() {
                    count += 1;
                }
                let text = current.get_or_insert_default();
                if chars.peek() == Some(&'"') {
                    text.extend(std::iter::repeat_n('\\', count / 2));
                    if count % 2 == 1 {
                        text.push('"');
                        chars.next();
                    }
                } else {
                    text.extend(std::iter::repeat_n('\\', count));
                }
            }
            ('"' | '\'', None) => {
                open = Some(c);
                current.get_or_insert_default();
            }
            (c, Some(quote)) if c == quote => open = None,
            (c, None) if c.is_whitespace() => out.extend(current.take()),
            (c, _) => current.get_or_insert_default().push(c),
        }
    }
    if let Some(quote) = open {
        return Err(Unclosed(quote));
    }
    out.extend(current);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_cut_at_their_spaces_and_quotes_hold_them() {
        let cut = |line: &str| split(line).unwrap();
        assert_eq!(cut(""), Vec::<String>::new());
        assert_eq!(cut("   "), Vec::<String>::new());
        assert_eq!(cut("  --port 8080\t-v "), ["--port", "8080", "-v"]);
        assert_eq!(
            cut("\"two words\" 'and three more'"),
            ["two words", "and three more"]
        );
        assert_eq!(cut("--name=\"Nora Petit\""), ["--name=Nora Petit"]);
        // An empty argument is one.
        assert_eq!(cut("a \"\" ''"), ["a", "", ""]);
        // A quote inside of the others is text.
        assert_eq!(cut(r#""it's" 'say "hi"'"#), ["it's", r#"say "hi""#]);
        // No shell: these are not replaced.
        assert_eq!(cut("*.txt $HOME ~ `ls`"), ["*.txt", "$HOME", "~", "`ls`"]);
        assert_eq!(cut("café 日本"), ["café", "日本"]);
    }

    #[test]
    fn a_backslash_is_text_except_before_a_quote() {
        let cut = |line: &str| split(line).unwrap();
        assert_eq!(
            cut(r"C:\data\new \\server\share"),
            [r"C:\data\new", r"\\server\share"]
        );
        assert_eq!(cut(r#""C:\My files\a.txt""#), [r"C:\My files\a.txt"]);
        assert_eq!(
            cut(r#"\"a \"b\" "x \"y\" z""#),
            ["\"a", "\"b\"", "x \"y\" z"]
        );
        // A folder that ends with a backslash, in quotes.
        assert_eq!(cut(r#""C:\My files\\" b"#), [r"C:\My files\", "b"]);
        assert_eq!(cut(r"'a\' b\"), [r"a\", r"b\"]);
    }

    #[test]
    fn a_quote_left_open_is_told() {
        assert_eq!(split("a \"b c"), Err(Unclosed('"')));
        assert_eq!(split("it's"), Err(Unclosed('\'')));
        assert_eq!(split(r#""C:\My files\""#), Err(Unclosed('"')));
    }
}
