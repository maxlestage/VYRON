//! Where a file of Rust is in its package: what Cargo calls the program, the
//! library or the tests it is a part of. The agent, the debugger and the
//! clicks at the end of a line look for it here.

use std::path::{Path, PathBuf};

/// What a file is a part of, by the name Cargo gives it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Target {
    /// The library of the package, or its main program.
    Main,
    /// Another program: `--bin`.
    Bin(String),
    /// An example: `--example`.
    Example(String),
    /// Tests of their own: `--test`.
    Test(String),
    /// Measures: `--bench`.
    Bench(String),
    /// None that is known: a build script, what several tests share.
    #[default]
    Unknown,
}

/// The place of a file in its package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The folder of the package.
    pub folder: PathBuf,
    /// Its name.
    pub package: String,
    /// What the file is a part of.
    pub target: Target,
    /// The modules the file is in, there: none for the first file.
    pub module: Vec<String>,
    /// Whether its tests are run by the harness of Rust, whose options are
    /// known; a target may have its own (`harness = false`).
    pub harness: bool,
}

/// Whether a line is the mark of a test, `#[test]` or that of a package,
/// `#[tokio::test(…)]`.
pub fn is_test_mark(line: &str) -> bool {
    line.trim_start().strip_prefix("#[").is_some_and(|mark| {
        let end = mark.find([']', '(']).unwrap_or(mark.len());
        mark[..end].split("::").last() == Some("test")
    })
}

/// Whether a file has tests.
pub fn has_tests(text: &str) -> bool {
    code(text).lines().any(is_test_mark)
}

/// A text of Rust without what is in its comments, its texts and its
/// characters: spaces take their place, so that a word or a brace that is
/// left is of the code, on its own line.
pub fn code(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    // Whether the character before is of a name: the `r` of `for` starts no
    // raw text.
    let mut in_name = false;
    while let Some(c) = rest.chars().next() {
        let hidden = match c {
            '/' if rest.starts_with("//") => rest.find('\n').unwrap_or(rest.len()),
            '/' if rest.starts_with("/*") => comment(rest),
            '"' => quoted(rest, '"'),
            '\'' => character(rest),
            'r' | 'b' | 'c' if !in_name => raw(rest),
            _ => 0,
        };
        if hidden == 0 {
            out.push(c);
            in_name = c.is_alphanumeric() || c == '_';
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let blank = |c: char| if c == '\n' { '\n' } else { ' ' };
        out.extend(rest[..hidden].chars().map(blank));
        in_name = false;
        rest = &rest[hidden..];
    }
    out
}

/// How long the comment is that `text` starts with: one may hold others.
fn comment(text: &str) -> usize {
    let mut depth = 0usize;
    let mut at = 0;
    while let Some(next) = text[at..].find(['/', '*']) {
        at += next;
        let step = match text.get(at..at + 2) {
            Some("/*") => {
                depth += 1;
                2
            }
            Some("*/") => {
                depth -= 1;
                2
            }
            _ => 1,
        };
        at += step;
        if depth == 0 {
            return at;
        }
    }
    text.len()
}

/// How long the text between quotes is that `text` starts with.
fn quoted(text: &str, quote: char) -> usize {
    let mut chars = text.char_indices().skip(1);
    while let Some((at, c)) = chars.next() {
        if c == '\\' {
            chars.next();
        } else if c == quote {
            return at + quote.len_utf8();
        }
    }
    text.len()
}

/// How long the character is that `text` starts with; 0 for a lifetime,
/// `'a`.
fn character(text: &str) -> usize {
    let mut chars = text.chars().skip(1);
    match (chars.next(), chars.next()) {
        (Some('\\'), _) => quoted(text, '\''),
        (Some(c), Some('\'')) => 2 + c.len_utf8(),
        _ => 0,
    }
}

/// How long the raw text is that `text` starts with (`r"…"`, `br#"…"#`); 0
/// when it is another word.
fn raw(text: &str) -> usize {
    let Some(rest) = text.trim_start_matches(['b', 'c']).strip_prefix('r') else {
        return 0;
    };
    let marks = rest.len() - rest.trim_start_matches('#').len();
    let Some(inside) = rest[marks..].strip_prefix('"') else {
        return 0;
    };
    let end = format!("\"{}", &rest[..marks]);
    let start = text.len() - inside.len();
    inside
        .find(&end)
        .map_or(text.len(), |at| start + at + end.len())
}

/// The place of `file`: its package is the nearest one above it, inside
/// `top`. None when it has none: Cargo does not know the file.
pub fn place(file: &Path, top: Option<&Path>) -> Option<Place> {
    let above = file.ancestors().skip(1);
    let mut inside = above.take_while(|dir| top.is_none_or(|top| dir.starts_with(top)));
    let (folder, package, manifest) = inside.find_map(|dir| {
        let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).ok()?;
        Some((dir, package_name(&manifest)?, manifest))
    })?;
    let rel = file.strip_prefix(folder).ok()?;
    let (target, module) =
        named(&manifest, rel).unwrap_or_else(|| usual(folder, rel).unwrap_or_default());
    let own = targets(&manifest).into_iter().any(|t| {
        let named = match &target {
            Target::Main => t.kind == "[lib]",
            Target::Bin(name) => t.kind == "[[bin]]" && t.name.as_ref() == Some(name),
            Target::Example(name) => t.kind == "[[example]]" && t.name.as_ref() == Some(name),
            Target::Test(name) => t.kind == "[[test]]" && t.name.as_ref() == Some(name),
            Target::Bench(name) => t.kind == "[[bench]]" && t.name.as_ref() == Some(name),
            Target::Unknown => false,
        };
        named && t.own_harness
    });
    Some(Place {
        harness: !own,
        folder: folder.to_path_buf(),
        package,
        target,
        module,
    })
}

/// The name of the main program of a package, when Cargo has to be told
/// which one to run: it has others.
pub fn main_program(folder: &Path, package: &str) -> Option<String> {
    let manifest = std::fs::read_to_string(folder.join("Cargo.toml")).unwrap_or_default();
    let tables = targets(&manifest);
    let mut bins = tables.iter().filter(|t| t.kind == "[[bin]]");
    let own = bins
        .clone()
        .find(|t| t.path.as_deref() == Some("src/main.rs"));
    let several = bins.next().is_some() || folder.join("src").join("bin").is_dir();
    several.then(|| {
        own.and_then(|t| t.name.clone())
            .unwrap_or_else(|| package.to_owned())
    })
}

/// Whether the manifest of a package names programs.
pub fn has_programs(folder: &Path) -> bool {
    std::fs::read_to_string(folder.join("Cargo.toml"))
        .is_ok_and(|text| targets(&text).iter().any(|t| t.kind == "[[bin]]"))
}

/// The value of `key = "…"`.
fn value(line: &str, key: &str) -> Option<String> {
    let (name, value) = line.split_once('=')?;
    let value = value.trim();
    let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let end = value[1..].find(quote)?;
    (name.trim() == key && end > 0).then(|| value[1..=end].to_owned())
}

/// The name in the `[package]` table of a manifest.
fn package_name(manifest: &str) -> Option<String> {
    let mut lines = manifest.lines().map(str::trim);
    lines.find(|line| *line == "[package]")?;
    lines
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| value(line, "name"))
}

/// A target that the manifest describes.
struct Named {
    kind: String,
    name: Option<String>,
    path: Option<String>,
    own_harness: bool,
}

fn targets(manifest: &str) -> Vec<Named> {
    let mut out: Vec<Named> = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            out.push(Named {
                kind: line.to_owned(),
                name: None,
                path: None,
                own_harness: false,
            });
        } else if let Some(table) = out.last_mut() {
            table.name = table.name.take().or_else(|| value(line, "name"));
            table.path = table.path.take().or_else(|| value(line, "path"));
            let words: String = line
                .split('#')
                .next()
                .unwrap_or_default()
                .split(' ')
                .collect();
            table.own_harness |= words == "harness=false";
        }
    }
    let known = ["[lib]", "[[bin]]", "[[example]]", "[[test]]", "[[bench]]"];
    out.retain(|t| known.contains(&t.kind.as_str()));
    out
}

/// The first file of a target that the manifest names by its path.
fn named(manifest: &str, rel: &Path) -> Option<(Target, Vec<String>)> {
    let shown = rel.to_string_lossy().replace('\\', "/");
    let table = targets(manifest)
        .into_iter()
        .find(|t| t.path.as_deref() == Some(shown.as_str()))?;
    let target = match (table.kind.as_str(), table.name) {
        ("[lib]", _) => Target::Main,
        ("[[bin]]", _) if shown == "src/main.rs" => Target::Main,
        ("[[bin]]", Some(name)) => Target::Bin(name),
        ("[[example]]", Some(name)) => Target::Example(name),
        ("[[test]]", Some(name)) => Target::Test(name),
        ("[[bench]]", Some(name)) => Target::Bench(name),
        _ => Target::Unknown,
    };
    Some((target, Vec::new()))
}

/// What a file is after its place, where Cargo looks by itself.
fn usual(folder: &Path, rel: &Path) -> Option<(Target, Vec<String>)> {
    let whole = rel.with_extension("");
    let parts: Vec<&str> = whole
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .collect();
    let modules = |parts: &[&str]| {
        let mut module: Vec<String> = parts.iter().map(|p| (*p).to_owned()).collect();
        if module.last().is_some_and(|m| m == "mod") {
            module.pop();
        }
        module
    };
    let (kind, rest): (fn(String) -> Target, &[&str]) = match parts.as_slice() {
        ["src", "bin", rest @ ..] => (Target::Bin, rest),
        ["src", "lib" | "main"] => return Some((Target::Main, Vec::new())),
        ["src", rest @ ..] => return Some((Target::Main, modules(rest))),
        ["examples", rest @ ..] => (Target::Example, rest),
        ["tests", rest @ ..] => (Target::Test, rest),
        ["benches", rest @ ..] => (Target::Bench, rest),
        _ => return None,
    };
    match rest {
        [one] => Some((kind((*one).to_owned()), Vec::new())),
        [name, "main"] => Some((kind((*name).to_owned()), Vec::new())),
        // `tests/shop/cart.rs` is a module of `tests/shop/main.rs`; without
        // it, of a file that nothing says.
        [name, inside @ ..] => {
            let mut above = rel.ancestors();
            let dir = above.nth(inside.len())?;
            let main = folder.join(dir).join("main.rs").is_file();
            main.then(|| (kind((*name).to_owned()), modules(inside)))
        }
        [] => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_code_is_left() {
        let is = |text: &str, wanted: &str| {
            let left = code(text);
            let words: Vec<_> = left.split_whitespace().collect();
            assert_eq!(words.join(" "), wanted, "{text}");
            assert_eq!(left.matches('\n').count(), text.matches('\n').count());
        };
        is("a // } \"\nb", "a b");
        is("a /* } /* \" */ é */ b /*/ c */ d", "a b d");
        is("a /* /", "a");
        is(r#"a "}\"é\\" b"#, "a b");
        is("a \"\n}\n", "a");
        is(r##"a r"\" b br#"}" "# c r#fn d cr"}" e"##, "a b c r#fn d e");
        is("for\"}\" b\"}\" x", "for b x");
        is(
            r"a '}' '\'' '\\' '\u{7d}' 'é' b'}' f<'a>(&'a x)",
            "a b f<'a>(&'a x)",
        );
    }

    #[test]
    fn a_file_has_its_place_in_its_package() {
        let top = std::env::temp_dir().join(format!("vyron-rust-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let shop = top.join("crates").join("shop");
        for file in ["tests/all/main.rs", "src/main.rs"] {
            let file = shop.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        }
        std::fs::write(
            shop.join("Cargo.toml"),
            "[package]\nname = \"shop\" # ours\n\n[[test]]\nname = \"slow\"\npath = \"checks/slow.rs\"\nharness = false\n\n\
             [dependencies]\nname = \"x\"\n",
        )
        .unwrap();
        let at = |file: &str| place(&shop.join(file), Some(&top)).unwrap();
        let is = |file: &str, target: Target, module: &[&str]| {
            let place = at(file);
            assert_eq!(
                (place.target, place.module.join("::")),
                (target, module.join("::"))
            );
        };
        assert_eq!(at("src/cart.rs").package, "shop");
        assert_eq!(at("src/cart.rs").folder, shop);
        is("src/cart.rs", Target::Main, &["cart"]);
        is("src/money/mod.rs", Target::Main, &["money"]);
        is("src/money/euro.rs", Target::Main, &["money", "euro"]);
        is("src/lib.rs", Target::Main, &[]);
        is("src/bin/till.rs", Target::Bin("till".into()), &[]);
        is("examples/try.rs", Target::Example("try".into()), &[]);
        is("tests/checkout.rs", Target::Test("checkout".into()), &[]);
        is("tests/all/cart.rs", Target::Test("all".into()), &["cart"]);
        is("tests/common/mod.rs", Target::Unknown, &[]);
        is("checks/slow.rs", Target::Test("slow".into()), &[]);
        is("build.rs", Target::Unknown, &[]);
        assert!(at("tests/checkout.rs").harness && !at("checks/slow.rs").harness);
        assert!(has_tests(
            "fn a() {}\n    #[tokio::test(start_paused = true)]\n"
        ));
        assert!(!has_tests("// #[test]\n#[cfg(test)]\n#[test_only]\n"));
        assert!(!has_tests("const A: &str = r##\"\n#[test]\n\"##;\n"));
        assert_eq!(place(&top.join("alone.rs"), Some(&top)), None);

        assert_eq!(main_program(&shop, "shop"), None, "the only one");
        std::fs::create_dir_all(shop.join("src/bin")).unwrap();
        assert_eq!(main_program(&shop, "shop").as_deref(), Some("shop"));
        std::fs::write(
            shop.join("Cargo.toml"),
            "[package]\nname = \"shop\"\n[[bin]]\nname = \"till\"\npath = \"src/main.rs\"\n",
        )
        .unwrap();
        assert_eq!(main_program(&shop, "shop").as_deref(), Some("till"));
        is("src/main.rs", Target::Main, &[]);
        std::fs::remove_dir_all(&top).unwrap();
    }
}
