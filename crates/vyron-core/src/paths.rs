//! The path of a file being typed in the code: in a string
//! (`"./assets/lo`), a Markdown link (`](docs/gu`) or a CSS `url(img/`.
//! The editor lists the files of its folder as one types. And what a
//! file dropped from the explorer writes in a document. And a folder as it
//! is shown to the person.

use crate::language::Language;
use crate::process::unmarked;
use std::path::{Component, Path};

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

/// Whether Windows would look for a path on another computer:
/// `//server/share/a.png`, `\\server\share\a.png`. To look at one is to say
/// there who is asking: a path written in a document must not lead to it by
/// itself. The answer is the same on every system.
pub fn on_network(path: &str) -> bool {
    let bar = |c: Option<char>| matches!(c, Some('/' | '\\'));
    let mut chars = path.chars();
    (bar(chars.next()) && bar(chars.next())) || path.starts_with(r"\??\")
}

/// A name made from a title, for a file or a folder: the same, or with
/// `what` it is first when Windows keeps it for a device. `con` is `tour-con`.
pub fn usable(name: String, what: &str) -> String {
    if crate::process::is_reserved(&name) {
        return format!("{what}-{name}");
    }
    name
}

/// The path of `to` from the folder `from`, with `/` between its parts:
/// `../assets/logo.png`. A path on another drive stays whole.
pub fn relative(from: &Path, to: &Path) -> String {
    // The mark of Windows makes no other drive, and has no place in a text.
    let (from, to) = (unmarked(from), unmarked(to));
    let a: Vec<Component> = from.components().collect();
    let b: Vec<Component> = to.components().collect();
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let whole = matches!(b.first(), Some(Component::Prefix(_) | Component::RootDir));
    if same == 0 && whole {
        return to.to_string_lossy().replace('\\', "/");
    }
    let mut parts: Vec<String> = vec!["..".to_owned(); a.len() - same];
    parts.extend(
        b[same..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    parts.join("/")
}

/// A name for the code from the name of a file: `user-card` →
/// `userCard`, or `UserCard` for a component.
fn identifier(stem: &str, component: bool) -> String {
    let mut out = String::new();
    for (i, word) in stem
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .enumerate()
    {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            if i == 0 && !component {
                out.extend(first.to_lowercase());
            } else {
                out.extend(first.to_uppercase());
            }
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

const PICTURES: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "ico", "avif",
];

/// What a file dropped into a document of `language`, in the folder
/// `from`, writes there: a picture in HTML is an `<img>`, in Markdown a
/// `![…](…)`, a module in JavaScript an `import`; elsewhere its path.
pub fn dropped(language: Language, from: &Path, file: &Path) -> String {
    let rel = relative(from, file);
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = file
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = file
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let picture = PICTURES.contains(&ext.as_str());
    let module = matches!(
        ext.as_str(),
        "js" | "mjs" | "cjs" | "jsx" | "ts" | "tsx" | "mts" | "cts"
    );
    let component = matches!(ext.as_str(), "vue" | "svelte" | "astro" | "jsx" | "tsx");
    // In an import, a path of the same folder starts with ./
    let spec = if rel.starts_with("../") || Path::new(&rel).is_absolute() {
        rel.clone()
    } else {
        format!("./{rel}")
    };
    let import = |spec: &str| {
        let id = identifier(&stem, component);
        format!("import {id} from \"{spec}\";")
    };
    let without_ext = |spec: &str| {
        spec.strip_suffix(&format!(".{ext}"))
            .unwrap_or(spec)
            .to_owned()
    };
    match language {
        Language::Markdown => {
            // A path with spaces goes between < >.
            let target = if rel.contains(' ') {
                format!("<{rel}>")
            } else {
                rel
            };
            if picture {
                format!("![{stem}]({target})")
            } else {
                format!("[{name}]({target})")
            }
        }
        Language::Html | Language::Php if !(module || component) || language == Language::Html => {
            if picture {
                format!("<img src=\"{rel}\" alt=\"{stem}\">")
            } else if ext == "css" {
                format!("<link rel=\"stylesheet\" href=\"{rel}\">")
            } else if module {
                format!("<script src=\"{rel}\"></script>")
            } else {
                format!("<a href=\"{rel}\">{name}</a>")
            }
        }
        Language::Css => {
            if matches!(ext.as_str(), "css" | "scss" | "sass" | "less") {
                format!("@import \"{rel}\";")
            } else {
                format!("url(\"{rel}\")")
            }
        }
        Language::JavaScript | Language::TypeScript => {
            if matches!(ext.as_str(), "css" | "scss" | "sass" | "less") {
                format!("import \"{spec}\";")
            } else if module {
                import(&without_ext(&spec))
            } else {
                import(&spec)
            }
        }
        _ => rel,
    }
}

/// A folder as the person knows it: Windows adds `\\?\` to the canonical
/// ones.
pub fn readable(folder: &Path) -> String {
    crate::process::unmarked_text(&folder.display().to_string()).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_of_another_computer_is_seen() {
        for path in [
            "//server/share/a.png",
            r"\\server\share\a.png",
            r"/\server/share/a.png",
            r"\\?\UNC\server\share\a.png",
            r"\??\UNC\server\share\a.png",
        ] {
            assert!(on_network(path), "{path}");
        }
        for path in ["", "/", "a.png", "/a.png", r"\a.png", "C:/a//b.png", "../a"] {
            assert!(!on_network(path), "{path}");
        }
    }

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

    #[test]
    fn a_path_is_written_from_the_folder_of_the_file() {
        let p = Path::new;
        assert_eq!(relative(p("/w/site"), p("/w/site/img/a.png")), "img/a.png");
        assert_eq!(
            relative(p("/w/site/pages"), p("/w/site/img/a.png")),
            "../img/a.png"
        );
        assert_eq!(relative(p("/w/a/b"), p("/w/c.txt")), "../../c.txt");
        // Both from the root of the project.
        assert_eq!(relative(p("docs"), p("img/a.png")), "../img/a.png");
    }

    #[cfg(windows)]
    #[test]
    fn a_path_on_another_drive_stays_whole() {
        let at = |from: &str, to: &str| relative(Path::new(from), Path::new(to));
        assert_eq!(at(r"C:\w", r"D:\img\a.png"), "D:/img/a.png");
        assert_eq!(at(r"C:\w", r"\\?\D:\a.png"), "D:/a.png");
        assert_eq!(at(r"C:\w", r"\\nas\nora\a.png"), "//nas/nora/a.png");
        // The same drive, as the disk writes it and as a person does.
        assert_eq!(at(r"\\?\C:\w\site", r"C:\w\a.png"), "../a.png");
        assert_eq!(at(r"C:\w", r"\\?\c:\w\a.png"), "a.png");
        let other = |l| dropped(l, Path::new(r"C:\w"), Path::new(r"D:\w\shop.vue"));
        assert_eq!(
            other(Language::JavaScript),
            r#"import Shop from "D:/w/shop.vue";"#
        );
    }

    #[test]
    fn a_name_kept_by_windows_says_what_it_is() {
        for (name, given) in [
            ("con", "tour-con"),
            ("nul.a", "tour-nul.a"),
            ("comics", "comics"),
        ] {
            assert_eq!(usable(name.into(), "tour"), given);
        }
    }

    #[test]
    fn a_dropped_file_is_written_as_its_language_wants() {
        let d = |l, f: &str| dropped(l, Path::new("/w/src"), Path::new(f));
        assert_eq!(
            d(Language::Html, "/w/src/img/logo.png"),
            r#"<img src="img/logo.png" alt="logo">"#
        );
        assert_eq!(
            d(Language::Html, "/w/css/site.css"),
            r#"<link rel="stylesheet" href="../css/site.css">"#
        );
        assert_eq!(
            d(Language::Html, "/w/src/app.js"),
            r#"<script src="app.js"></script>"#
        );
        assert_eq!(
            d(Language::Html, "/w/src/a b.pdf"),
            r#"<a href="a b.pdf">a b.pdf</a>"#
        );
        assert_eq!(
            d(Language::Markdown, "/w/src/shot.png"),
            "![shot](shot.png)"
        );
        assert_eq!(
            d(Language::Markdown, "/w/docs/My Guide.md"),
            "[My Guide.md](<../docs/My Guide.md>)"
        );
        assert_eq!(d(Language::Css, "/w/src/bg.webp"), r#"url("bg.webp")"#);
        assert_eq!(
            d(Language::Css, "/w/src/reset.css"),
            r#"@import "reset.css";"#
        );
        assert_eq!(
            d(Language::TypeScript, "/w/src/user-card.tsx"),
            r#"import UserCard from "./user-card";"#
        );
        assert_eq!(
            d(Language::JavaScript, "/w/lib/format-date.js"),
            r#"import formatDate from "../lib/format-date";"#
        );
        assert_eq!(
            d(Language::JavaScript, "/w/src/app.css"),
            r#"import "./app.css";"#
        );
        assert_eq!(
            d(Language::TypeScript, "/w/src/3d-logo.svg"),
            r#"import _3dLogo from "./3d-logo.svg";"#
        );
        assert_eq!(d(Language::Rust, "/w/data/x.json"), "../data/x.json");
    }

    #[test]
    fn a_folder_is_shown_without_the_mark_of_windows() {
        let shown = |path: &str| readable(Path::new(path));
        assert_eq!(shown(r"\\?\C:\Users\Nora\shop"), r"C:\Users\Nora\shop");
        assert_eq!(shown("/home/nora/shop"), "/home/nora/shop");
        assert_eq!(shown(r"\\?\UNC\disk\shop"), r"\\disk\shop");
    }
}
