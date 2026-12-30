//! The files and the lines an answer of a model names, looked for in the
//! project: a model can name one that was never there, with the same
//! assurance as the others.

use crate::semantic::text_of;
use crate::symbols;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_filesystem::{Away, Exclude};

/// The most names looked for in one answer.
const MOST: usize = 40;

/// How the name of a server ends, most often: `example.com:8080`.
const HOSTS: [&str; 8] = ["com", "org", "net", "io", "dev", "app", "local", "test"];

/// A file named in an answer, with the last line said of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cited {
    /// Its path, as the answer writes it, with `/`.
    pub path: String,
    /// The line, counted from 1.
    pub line: Option<usize>,
}

/// What an answer names and the project has not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Absent {
    /// No file has this path, nor ends with it.
    File(String),
    /// The file is there, and shorter.
    Line {
        /// The file, as the answer writes it.
        path: String,
        /// The line it names.
        line: usize,
        /// How many the file has.
        of: usize,
    },
}

impl Absent {
    /// It, for the agent that named it.
    pub(crate) fn said(&self) -> String {
        match self {
            Absent::File(path) => path.clone(),
            Absent::Line { path, line, of } => format!("{path}:{line} (it has {of} lines)"),
        }
    }
}

/// Where what an answer names is looked for.
pub struct Place<'a> {
    /// The folder of the project.
    pub root: &'a Path,
    /// The files left out of its list.
    pub exclude: &'a Exclude,
    /// Those that are only online.
    pub away: Option<&'a Away>,
    /// The files that are there without being on the disk, or no longer are,
    /// with their text when it is known: what is open and not saved, what the
    /// agent proposes, made or deleted. By path from the root, with `/`.
    pub besides: &'a [(String, Option<String>)],
}

/// The files an answer names, each once, in its order. Not those of its blocks
/// of code: what is there is a proposal.
pub fn cited(answer: &str) -> Vec<Cited> {
    let mut out: Vec<Cited> = Vec::new();
    let mut fence: Option<&str> = None;
    for line in answer.lines() {
        let start = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|m| start.starts_with(m));
        match (fence, mark) {
            (Some(open), Some(mark)) if open == mark => fence = None,
            (None, Some(mark)) => fence = Some(mark),
            (None, None) => {
                // One piece in two is between two backquotes.
                for (i, piece) in line.split('`').enumerate() {
                    let code = i % 2 == 1;
                    let words = piece.split(|c: char| {
                        c.is_whitespace() || !code && "()<>\"'«»“”,;|*".contains(c)
                    });
                    // A whole command is not the name of a file.
                    if code && piece.trim().contains(char::is_whitespace) {
                        continue;
                    }
                    for found in words.filter_map(|w| read(w, code)) {
                        if !out.contains(&found) && out.len() < MOST {
                            out.push(found);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The file a word names, if it is the path of one. A name without a folder
/// is one only with a line, or as code (`code`) and in a language known:
/// `Node.js` is not a file.
fn read(word: &str, code: bool) -> Option<Cited> {
    let word = word.trim_end_matches(['.', ':', '!', '?', '…']);
    // The text of a link of Markdown, alone between its brackets.
    let word = (word.strip_prefix('[').and_then(|w| w.strip_suffix(']'))).unwrap_or(word);
    let word = word.trim_start_matches('@');
    let digits = |s: &str| {
        let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        (s[..end].parse::<usize>().ok(), s[end..].to_owned())
    };
    let (path, line) = match word.split_once("#L").or_else(|| word.split_once(':')) {
        Some((path, after)) => {
            let (first, rest) = digits(after);
            // `10-24` ends at 24; in `10:5`, 5 is a column.
            let last = rest.strip_prefix('-').map(|r| r.trim_start_matches('L'));
            let last = last.and_then(|r| digits(r).0);
            (path, Some(last.max(first)?))
        }
        None => (word, None),
    };
    let path = path.replace('\\', "/");
    let path = path.strip_prefix("./").unwrap_or(&path);
    let plain = |c: char| c.is_alphanumeric() || "/._-+@[]()".contains(c);
    if path.starts_with(['/', '-']) || !path.chars().all(plain) {
        return None;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || p.chars().all(|c| c == '.'))
    {
        return None;
    }
    let (stem, ext) = parts.last()?.rsplit_once('.')?;
    let letter = ext.starts_with(|c: char| c.is_ascii_alphabetic());
    let short = ext.len() <= 8 && ext.chars().all(|c| c.is_ascii_alphanumeric());
    if stem.is_empty() || !letter || !short {
        return None;
    }
    let named = match parts.len() {
        1 if code && symbols::knows(path) => !path.contains(['(', '[']),
        // `example.com:8080` is an address.
        1 => line.is_some() && !path.contains('@') && !HOSTS.contains(&ext),
        // `example.com/page.html`, `Node.js/Deno.js`.
        _ => !parts[0].trim_start_matches('.').contains('.'),
    };
    named.then(|| Cited {
        path: path.to_owned(),
        line,
    })
}

/// What this answer names and the project has not, in its order. It reads the
/// disk: never where the window is drawn.
pub fn absent(answer: &str, place: &Place, cancel: &AtomicBool) -> Vec<Absent> {
    let mut listed: Option<Option<Vec<String>>> = None;
    let mut out = Vec::new();
    for c in cited(answer) {
        if cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
        // The project itself can be the first folder of the path.
        let name = place.root.file_name().map(|n| n.to_string_lossy());
        let inner = name
            .and_then(|n| c.path.strip_prefix(&*n)?.strip_prefix('/'))
            .unwrap_or(&c.path);
        let ends = |p: &str, with: &str| {
            p.strip_suffix(with)
                .is_some_and(|before| before.is_empty() || before.ends_with('/'))
        };
        let is_it = |p: &str| ends(p, &c.path) || ends(p, inner);
        let mut places: Vec<String> = [c.path.as_str(), inner]
            .into_iter()
            .filter(|p| place.root.join(p).exists())
            .map(str::to_owned)
            .collect();
        let besides: Vec<_> = place.besides.iter().filter(|(p, _)| is_it(p)).collect();
        if places.is_empty() && besides.is_empty() {
            let files = listed.get_or_insert_with(|| files(place, cancel));
            let Some(files) = files else {
                // The list is not whole: nothing is known to be absent.
                continue;
            };
            places.extend(files.iter().filter(|p| is_it(p)).cloned());
        }
        if places.is_empty() && besides.is_empty() {
            let gone = Absent::File(c.path);
            if !out.contains(&gone) {
                out.push(gone);
            }
            continue;
        }
        let Some(line) = c.line else { continue };
        places.retain(|p| !besides.iter().any(|(b, _)| b == p));
        let long = places.iter().map(|p| lines(place.root, p));
        let long = besides
            .iter()
            .map(|(_, t)| t.as_deref().map(count))
            .chain(long);
        // One whose length is not known may have the line.
        let Some(of) = long.collect::<Option<Vec<usize>>>() else {
            continue;
        };
        let of = of.into_iter().max().unwrap_or(0);
        // The editor numbers an empty last line too.
        if line > of + 1 {
            out.push(Absent::Line {
                path: c.path,
                line,
                of,
            });
        }
    }
    out
}

/// The files of the project, those only online with them; none when the list
/// is not whole.
fn files(place: &Place, cancel: &AtomicBool) -> Option<Vec<String>> {
    let (mut files, cut) = vyron_filesystem::project::list_files(place.root, place.exclude, cancel);
    if cut || cancel.load(Ordering::Relaxed) {
        return None;
    }
    if let Some(away) = place.away {
        let dir = away.folder(place.root)?;
        let online: Vec<PathBuf> = away.files_under(&dir).collect();
        files.extend(online);
    }
    let shown = |f: PathBuf| f.to_string_lossy().replace('\\', "/");
    Some(files.into_iter().map(shown).collect())
}

/// How many lines a file has. Not known for a private one, which is not read,
/// nor for one that is not text, or is only online.
fn lines(root: &Path, rel: &str) -> Option<usize> {
    if !crate::rule::may_read(crate::is_private(rel)) {
        return None;
    }
    text_of(&root.join(rel)).map(|t| count(&t))
}

fn count(text: &str) -> usize {
    text.lines().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(answer: &str) -> Vec<String> {
        cited(answer)
            .into_iter()
            .map(|c| match c.line {
                Some(line) => format!("{}:{line}", c.path),
                None => c.path,
            })
            .collect()
    }

    #[test]
    fn the_files_an_answer_names_are_found() {
        for (answer, want) in [
            (
                "See `src/shop.py:12` and src/cart.py.",
                vec!["src/shop.py:12", "src/cart.py"],
            ),
            (
                "In shop.py:3:9, then shop.py:10-24:",
                vec!["shop.py:3", "shop.py:24"],
            ),
            ("[the cart](src/cart.py#L4-L9)", vec!["src/cart.py:9"]),
            (
                "**./src/cart.py** (`src\\shop.py`)",
                vec!["src/cart.py", "src/shop.py"],
            ),
            (
                "`app/[id]/page.tsx` twice: `app/[id]/page.tsx`",
                vec!["app/[id]/page.tsx"],
            ),
            (
                "`.github/workflows/ci.yml`",
                vec![".github/workflows/ci.yml"],
            ),
            ("`cart.py`", vec!["cart.py"]),
        ] {
            assert_eq!(names(answer), want, "{answer}");
        }
    }

    #[test]
    fn what_is_not_a_file_is_not_taken_for_one() {
        for answer in [
            "Node.js and/or Express.js, e.g. version 1.2/3.4, 10:30.",
            "https://example.com/a/page.html, example.com/page.html:4",
            "`cargo run src/main.rs`, `*.rs`, src/*.rs, `self.price()`, ../out.rs, /etc/hosts.conf",
            "```rust\nmod a; // src/a.rs:12\n```",
            "~~~\nsrc/a.rs\n```\nsrc/b.rs\n~~~",
            "text/html, CI/CD., application/json; user@example.com:4, example.com:8080",
        ] {
            assert_eq!(names(answer), [""; 0], "{answer}");
        }
    }

    fn project(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("vyron-{name}-{}", std::process::id()));
        std::fs::create_dir_all(root.join("src/deep")).unwrap();
        std::fs::write(root.join("src/shop.py"), "a\nb\nc\n").unwrap();
        std::fs::write(root.join("src/deep/cart.py"), "a\n").unwrap();
        std::fs::write(root.join(".env"), "A=1\n").unwrap();
        root
    }

    fn told(root: &Path, besides: &[(String, Option<String>)], answer: &str) -> Vec<Absent> {
        let place = Place {
            root,
            exclude: &Exclude::default(),
            away: None,
            besides,
        };
        absent(answer, &place, &AtomicBool::new(false))
    }

    #[test]
    fn only_what_the_project_has_not_is_told() {
        let root = project("cited-absent");
        let gone = |p: &str| Absent::File(p.to_owned());
        let name = root.file_name().unwrap().to_string_lossy().into_owned();
        let all = format!("src/shop.py:4, `cart.py`, deep/cart.py:1, `{name}/src/shop.py`");
        assert_eq!(told(&root, &[], &all), []);
        // The end of a name is not the name.
        assert_eq!(
            told(&root, &[], "`op.py` in src/op.py:2"),
            [gone("op.py"), gone("src/op.py")]
        );
        let past = Absent::Line {
            path: "shop.py".to_owned(),
            line: 90,
            of: 3,
        };
        assert_eq!(
            told(&root, &[], "shop.py:90 and lib/x.py:1"),
            [past, gone("lib/x.py")]
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn what_is_open_or_proposed_is_there() {
        let root = project("cited-besides");
        let besides = [
            ("src/new.py".to_owned(), None),
            ("src/shop.py".to_owned(), Some("a\n".repeat(95))),
        ];
        assert_eq!(told(&root, &besides, "src/new.py:40, shop.py:90"), []);
        assert_eq!(told(&root, &besides, "shop.py:99").len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
}
