//! What is said to a model of a definition: what uses it, the tests that try
//! it, what it uses. In English, as all that a model reads.

use super::{Code, Link};
use crate::symbols;

/// How many definitions of a name are told.
const DEFINITIONS: usize = 5;
/// How many lines a list has at most.
const LINES: usize = 40;
/// What is added after a link that may be another.
const DOUBT: &str = " (?)";

/// What the project knows of the definitions of a name (`total`, or
/// `Cart.total`), in the files `under` accepts; none when there are none.
pub fn told(code: &Code, name: &str, under: impl Fn(&str) -> bool) -> Option<String> {
    // `Cart::total` and `Cart.total` say the same.
    let name = name.trim().replace("::", ".");
    let last = name.rsplit('.').next().unwrap_or(&name);
    let owner = name.strip_suffix(last).unwrap_or("").trim_end_matches('.');
    let query = symbols::Query::new(last);
    let rank = |n: &usize| {
        let item = &code.items[*n];
        let known = item.kind != "file" && !item.test && under(&code.path_of(*n));
        query.rank(&item.name).filter(|r| known && *r <= 1)
    };
    let all: Vec<usize> = (0..code.items.len())
        .filter(|n| rank(n).is_some())
        .collect();
    let best = all.iter().filter_map(rank).min();
    let mut found: Vec<usize> = all.into_iter().filter(|n| rank(n) == best).collect();
    // What stands before the name may be a module: then it says nothing.
    let owned = |n: &usize| code.items[*n].owner == owner;
    if !owner.is_empty() && found.iter().any(owned) {
        found.retain(owned);
    }
    if found.is_empty() {
        return None;
    }
    let mut out: Vec<String> = found
        .iter()
        .take(DEFINITIONS)
        .map(|n| one(code, *n))
        .collect();
    if found.len() > DEFINITIONS {
        out.push(format!(
            "… ({} definitions in all: give the path of the file)",
            found.len()
        ));
    }
    let mut text = out.join("\n\n");
    if text.contains(DOUBT) {
        text.push_str(
            "\n\n(?) may be another of the same name: read the line before relying on it.",
        );
    }
    if code.left_out > 0 {
        text.push_str(&format!(
            "\n\nThe project is too large to be read whole: {} files were left out, and may use it too.",
            code.left_out
        ));
    }
    Some(text)
}

/// One definition.
fn one(code: &Code, n: usize) -> String {
    let doubt = |sure: bool| if sure { "" } else { DOUBT };
    let mut users: Vec<&Link> = code.users(n).collect();
    users.sort_by_key(|l| !l.sure);
    let users = users.iter().map(|l| {
        let line = format!("{}:{}", code.path_of(l.from), l.line);
        format!("{line}: {}{}", code.named(l.from), doubt(l.sure))
    });
    let tests = code.tests_of(n);
    let tests = tests.iter().map(|t| {
        let steps = match t.steps {
            1 => String::new(),
            n => format!(", in {n} steps"),
        };
        format!("{}{steps}{}", code.named_at(t.item), doubt(t.sure))
    });
    let mut uses: Vec<&Link> = code.uses(n).iter().collect();
    uses.sort_by_key(|l| !l.sure);
    let uses = uses
        .iter()
        .map(|l| format!("{}{}", code.named_at(l.to), doubt(l.sure)));
    format!(
        "{}\n{}\n{}\n{}",
        code.named_at(n),
        list("Used by", "Nothing found that uses it", users),
        list("Tests that try it", "No test found that tries it", tests),
        list("Uses", "Uses nothing of the project", uses),
    )
}

/// A title and its lines, or that there are none.
fn list(title: &str, none: &str, lines: impl ExactSizeIterator<Item = String>) -> String {
    let count = lines.len();
    if count == 0 {
        return format!("{none}.");
    }
    let mut out = vec![format!("{title} ({count}):")];
    out.extend(lines.take(LINES).map(|l| format!("- {l}")));
    if count > LINES {
        out.push(format!("- … and {} more", count - LINES));
    }
    out.join("\n")
}

impl Code {
    /// The file of a definition, as the tools write it.
    fn path_of(&self, item: usize) -> String {
        let file = &self.files[self.items[item].file];
        file.to_string_lossy().replace('\\', "/")
    }

    /// `fn Cart.total`, `test "adds"`, `the file itself`.
    fn named(&self, item: usize) -> String {
        let item = &self.items[item];
        match item.kind.as_str() {
            "file" => "outside of any function".to_owned(),
            _ if item.test => format!("test {}", item.full_name()),
            kind => format!("{kind} {}", item.full_name()),
        }
    }

    /// Its place, then its name.
    fn named_at(&self, item: usize) -> String {
        let line = self.items[item].line;
        format!("{}:{line}: {}", self.path_of(item), self.named(item))
    }
}
