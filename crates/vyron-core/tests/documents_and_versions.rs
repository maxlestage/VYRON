//! Which document it is, and which text it has, are two types: `DocumentId`
//! and `TextVersion`. The compiler refuses one for the other, and refuses to
//! say that a version comes before another. It cannot see a new number written
//! `u64`: this test reads the sources, and refuses it.
//!
//! It failed on your change? A document is a `DocumentId`, the version of its
//! text a `TextVersion`, both together a `DocumentAt`, from
//! `vyron_filesystem`. Another number with the same name goes in [`OTHERS`],
//! with what it counts.
//!
//! It reads names: a number called `n`, or in a pair without a name, is not
//! seen. It finds what was forgotten, not what somebody hides.

// This one looks at names, never at a whole function.
#[allow(dead_code)]
mod reading;

use reading::{bare, find, in_import, is_word, places, sources};
use std::collections::BTreeSet;

/// The names that say a document, or the version of its text.
const NAMES: &[&str] = &["doc", "document", "doc_id", "version", "saving"];

/// The numbers with these names that are something else: the file, the name,
/// what is counted.
const OTHERS: &[(&str, &str, &str)] = &[
    ("vyron-nvim/src/screen.rs", "version", "the screens drawn"),
    (
        "vyron-panels/src/live.rs",
        "version",
        "what the pages of Live Preview load",
    ),
    (
        "vyron-ui/src/domains/online/accounts.rs",
        "version",
        "the lists of accounts read",
    ),
];

/// The only place that gives a document its number, and the type that does.
const GIVES: &str = "vyron-ui/src/workbench.rs";
const GIVER: &[&str] = &[
    "vyron-platform-core/src/document_id.rs",
    "vyron-ui/src/domains/documents.rs",
];

/// The type written from `from`, to where it ends.
fn written(text: &[char], from: usize) -> String {
    let mut depth = 0;
    let end = (from..text.len()).find(|&i| {
        match text[i] {
            '<' | '(' | '[' => depth += 1,
            '>' if text[i - 1] == '-' => {}
            '>' | ')' | ']' if depth > 0 => depth -= 1,
            ',' if depth > 0 => {}
            '>' | ')' | ']' | ',' | ';' | '=' | '{' | '}' | '|' => return true,
            _ => {}
        }
        false
    });
    text[from..end.unwrap_or(text.len())].iter().collect()
}

/// Whether a type has a plain number in it.
fn plain(kind: &str) -> bool {
    kind.split(|c| !is_word(c)).any(|word| word == "u64")
}

/// What is wrong in a file: the name, and why. `seen` gets the exceptions met.
fn faults(file: &str, source: &str, seen: &mut BTreeSet<(String, String)>) -> Vec<String> {
    let text: Vec<char> = bare(source).chars().collect();
    let mut found = Vec::new();
    let mut plain_named = |name: &str| {
        if OTHERS.iter().any(|(f, n, _)| (*f, *n) == (file, name)) {
            seen.insert((file.to_owned(), name.to_owned()));
        } else {
            found.push(format!("{file}: `{name}` is a plain number"));
        }
    };
    for name in NAMES {
        for at in places(&text, name) {
            let after = at + name.len();
            let colon = (after..text.len()).find(|&i| !text[i].is_whitespace());
            let Some(colon) = colon.filter(|&i| text[i] == ':' && text.get(i + 1) != Some(&':'))
            else {
                continue;
            };
            if plain(&written(&text, colon + 1)) {
                plain_named(name);
            }
        }
    }
    let mut from = 0;
    while let Some(at) = find(&text, "fn ", from) {
        from = at + 3;
        let name: String = text[from..].iter().take_while(|&&c| is_word(c)).collect();
        if !name.contains("version") {
            continue;
        }
        let end = (from..text.len()).find(|&i| matches!(text[i], '{' | ';'));
        let head: String = text[from..end.unwrap_or(text.len())].iter().collect();
        if head
            .rsplit_once("->")
            .is_some_and(|(_, gives)| plain(gives))
        {
            plain_named(&name);
        }
    }
    if !places(&text, "TextVersion::for_tests").is_empty() {
        found.push(format!("{file}: a version made up"));
    }
    let named = places(&text, "DocumentIds");
    if !GIVER.contains(&file) && named.iter().any(|&at| !in_import(&text, at)) {
        found.push(format!(
            "{file}: something else gives documents their number"
        ));
    }
    if file != GIVES && !places(&text, "ids.give").is_empty() {
        found.push(format!("{file}: ask `new_id` for the number of a document"));
    }
    found
}

#[test]
fn documents_and_versions_have_their_types() {
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    let mut gives = 0;
    for (file, source) in sources() {
        found.extend(faults(&file, &source, &mut seen));
        if file == GIVES {
            let text: Vec<char> = bare(&source).chars().collect();
            gives = places(&text, "ids.give").len();
        }
    }
    assert!(found.is_empty(), "\n{}", found.join("\n"));
    assert_eq!(gives, 1, "a number is given in `new_id` only");
    for (file, name, what) in OTHERS {
        assert!(
            seen.contains(&((*file).to_owned(), (*name).to_owned())),
            "no longer needed in OTHERS: {file}, `{name}` ({what})"
        );
    }
}

/// What this test says of a file that is not in the lists.
fn said(source: &str) -> usize {
    faults("tool.rs", source, &mut BTreeSet::new()).len()
}

#[test]
fn a_plain_number_is_caught() {
    for source in [
        "struct Kept { doc: u64 }",
        "struct Kept { pub(crate) version : Option<u64>, at: usize }",
        "struct Kept { document: Option<(usize, u64)>, at: usize }",
        "enum Asked { Save { doc_id: HashMap<PathBuf, u64> } }",
        "fn go(&mut self, doc: u64, line: usize) {}",
        "fn go(line: usize, version: u64) -> bool { true }",
        "fn go() { let version: u64 = 3; }",
        "fn go(saving: &[u64]) {}",
        "fn version(&self) -> u64 { 0 }",
        "trait Host { fn document_version(&self, path: &Path) -> Option<(u64, u64)>; }",
        "fn go() { let v = TextVersion::for_tests(3); }",
        "fn go() { let mut mine = DocumentIds::default(); }",
        "fn go(files: &mut Files) { files.ids.give(); }",
    ] {
        assert_eq!(said(source), 1, "{source}");
    }
}

#[test]
fn what_is_right_is_left_alone() {
    for source in [
        "struct Kept { doc: DocumentId, version: TextVersion, count: u64 }",
        "struct Kept { versions: HashMap<DocumentId, TextVersion>, size: u64 }",
        "fn go(doc: DocumentId, seed: u64) -> u64 { seed }",
        "fn go(doc: &Document) -> u64 { doc::size(doc) as u64 }",
        "fn version(&self) -> TextVersion { self.version }",
        "fn version_of(path: &Path, most: u64) -> Option<String> { None }",
        "fn go() { let at = DocumentAt { id: d.id, version: d.version() }; let n: u64 = 1; }",
        "use vyron_filesystem::DocumentIds;",
        "// doc: u64\nconst SAID: &str = \"version: u64\";",
        "#[cfg(test)]\nmod tests { fn go() { TextVersion::for_tests(3); } }",
    ] {
        assert_eq!(said(source), 0, "{source}");
    }
}
