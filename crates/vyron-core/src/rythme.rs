//! What a file of Rythme runs, read from its text: its program and its
//! tests. The clicks at the end of a line and the debugger look for it here.

/// What the lines of a file run, from 0.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Runs {
    /// The first line of its program; none for a file that only defines.
    pub program: Option<usize>,
    /// The line of each test, with its name when it can be given to
    /// `rythme test --filter`.
    pub tests: Vec<(usize, Option<String>)>,
}

/// Reads what a file runs. `rythme fmt` writes what it defines at the start
/// of a line; the first line there that defines nothing is of the program.
pub fn runs(text: &str) -> Runs {
    let mut out = Runs::default();
    let mut in_text = false;
    for (at, line) in text.lines().enumerate() {
        // A text over several lines may show code.
        let inside = in_text;
        in_text ^= line.matches("\"\"\"").count() % 2 == 1;
        if inside {
            continue;
        }
        if let Some(rest) = line.strip_prefix("test \"") {
            out.tests.push((at, name(rest)));
            continue;
        }
        let end = line.find(|c: char| !c.is_alphanumeric() && c != '_');
        let word = &line[..end.unwrap_or(line.len())];
        let known = ["fn", "type", "use", "test", "end", "else", "and", "or"].contains(&word);
        // Or it starts with a value: `[1 2] |> print`, `"Hello" |> print`.
        let runs = !word.is_empty() || line.starts_with(['[', '"', '(', '{', '-']);
        if out.program.is_none() && runs && !known && !gives(line) {
            out.program = Some(at);
        }
    }
    out
}

/// The name of a test up to its closing quote.
fn name(rest: &str) -> Option<String> {
    let mut name = String::new();
    let mut chars = rest.chars();
    loop {
        match chars.next()? {
            '"' => return Some(name),
            '\\' => match chars.next()? {
                c @ ('"' | '\\' | '{' | '}') => name.push(c),
                _ => return None,
            },
            // It would press a key in the terminal.
            c if c.is_control() => return None,
            c => name.push(c),
        }
    }
}

/// Whether a line gives a value to a name: `total = 3`, `add(a b) = a + b`.
fn gives(line: &str) -> bool {
    let mut quoted = false;
    let mut depth = 0i32;
    let bytes = line.as_bytes();
    let at = |i: Option<usize>| i.and_then(|i| bytes.get(i)).copied().unwrap_or(b' ');
    for (i, b) in bytes.iter().enumerate() {
        match b {
            b'"' if at(i.checked_sub(1)) != b'\\' => quoted = !quoted,
            _ if quoted => {}
            b'#' => return false,
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'=' if depth == 0 => {
                let compared = matches!(at(i.checked_sub(1)), b'=' | b'!' | b'<' | b'>');
                return !compared && at(Some(i + 1)) != b'=';
            }
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_may_start_with_a_value() {
        let program = |line: &str| {
            let text = format!("fn f(x) = x * 2\ntest \"f\" = assert(true)\n{line}\n");
            runs(&text).program
        };
        for line in [
            "[1 2 3] |> map(f) |> print",
            "\"a = b\" |> print",
            "\"\"\"\nHello\n\"\"\" |> print",
            "(1 + 2) |> print",
            "{a: 1} |> print",
            "-3 |> print",
        ] {
            assert_eq!(program(line), Some(2), "{line}");
        }
        // It names values, or ends what is above.
        for line in ["[a b] = [1 2]", "{a b} = {a: 1 b: 2}", "]", ")", "}"] {
            assert_eq!(program(line), None, "{line}");
        }
    }

    #[test]
    fn a_file_has_a_program_when_it_does_more_than_define() {
        let program = |text: &str| runs(text).program;
        assert_eq!(program("use price\nlimit = 3\nfn f(x) = x\n"), None);
        assert_eq!(program("fn f(x)\n  print(x)\nend\n\nf(1)\n"), Some(4));
        assert_eq!(program("total = 3\nprint(total == 3)\n"), Some(1));
        assert_eq!(program("add(a b) = a + b # print(1)\n# print(1)\n"), None);
        assert_eq!(program("doc = \"\"\"\nprint(1)\n\"\"\"\n"), None);
        assert_eq!(program("app(\"Shop\")\n  |> on_get(\"/\" home)\n"), Some(0));
        let tests =
            runs("test \"free\" = assert(true)\r\ntest \"a \\\"b\\\"\"\r\n  x()\r\nend\r\n");
        let names: Vec<_> = tests.tests.iter().map(|(_, n)| n.as_deref()).collect();
        assert_eq!(names, [Some("free"), Some("a \"b\"")]);
        assert_eq!(tests.program, None);
    }
}
