//! A snippet being filled in a document, Tab going from place to place.

use serde_json::Value;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vyron_core::language::Language;
use vyron_core::process::plain;
use vyron_core::snippet::Expanded;
use vyron_editor::TextVersion;
use vyron_editor::buffer::Selection;

/// The places of a snippet written in a document, Tab going through them.
#[derive(Debug, Clone, Default)]
pub struct Session {
    /// The snippet being filled, if one is.
    pub active: Option<Active>,
}

/// A snippet being filled: its places, and the one Tab is at.
#[derive(Debug, Clone)]
pub struct Active {
    /// The version of the text and its length when last seen.
    pub version: TextVersion,
    /// The length of the text then.
    pub total: usize,
    /// The places, each with its ranges, in the order of Tab; the last is
    /// where the caret ends.
    pub stops: Vec<Vec<Range<usize>>>,
    /// The place Tab is at.
    pub current: usize,
}

impl Session {
    /// Whether a snippet is being filled.
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }
}

/// A snippet that can be typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    /// What is typed before Tab.
    pub prefix: String,
    /// Its text, in the syntax of snippets.
    pub body: String,
    /// What it is for.
    pub description: String,
}

/// The snippets of VYRON: (language, prefix, body, description).
pub const BUILTIN: &[(&str, &str, &str, &str)] = &[
    ("rust", "fn", "fn ${1:name}(${2}) {\n\t$0\n}", "function"),
    (
        "rust",
        "fnr",
        "fn ${1:name}(${2}) -> ${3:Type} {\n\t$0\n}",
        "function returning a value",
    ),
    (
        "rust",
        "pfn",
        "pub fn ${1:name}(${2}) {\n\t$0\n}",
        "public function",
    ),
    (
        "rust",
        "struct",
        "#[derive(Debug, Clone)]\npub struct ${1:Name} {\n\t${2:field}: ${3:Type},\n}",
        "structure",
    ),
    (
        "rust",
        "enum",
        "#[derive(Debug, Clone, Copy, PartialEq, Eq)]\npub enum ${1:Name} {\n\t${2:Variant},\n}",
        "enumeration",
    ),
    (
        "rust",
        "impl",
        "impl ${1:Type} {\n\t$0\n}",
        "implementation",
    ),
    (
        "rust",
        "for",
        "for ${1:item} in ${2:items} {\n\t$0\n}",
        "loop",
    ),
    (
        "rust",
        "ifl",
        "if let Some(${1:value}) = ${2:option} {\n\t$0\n}",
        "if let",
    ),
    (
        "rust",
        "match",
        "match ${1:value} {\n\t${2:pattern} => $0,\n}",
        "match",
    ),
    (
        "rust",
        "test",
        "#[test]\nfn ${1:it_works}() {\n\t$0\n}",
        "test",
    ),
    (
        "rust",
        "tests",
        "#[cfg(test)]\nmod tests {\n\tuse super::*;\n\n\t#[test]\n\tfn ${1:it_works}() {\n\t\t$0\n\t}\n}",
        "test module",
    ),
    ("rust", "main", "fn main() {\n\t$0\n}", "main"),
    ("rythme", "fn", "fn ${1:name}(${2})\n\t$0\nend", "function"),
    (
        "rythme",
        "fnl",
        "fn ${1:name}(${2:x}) = $0",
        "function on one line",
    ),
    (
        "rythme",
        "for",
        "for ${1:item} in ${2:items} do\n\t$0\nend",
        "loop",
    ),
    (
        "rythme",
        "while",
        "while ${1:condition} do\n\t$0\nend",
        "while loop",
    ),
    ("rythme", "if", "if ${1:condition} then\n\t$0\nend", "if"),
    (
        "rythme",
        "ife",
        "if ${1:condition} then\n\t$2\nelse\n\t$0\nend",
        "if and else",
    ),
    (
        "rythme",
        "match",
        "match ${1:value}\n\t${2:pattern} -> $3\n\t_ -> $0\nend",
        "match",
    ),
    (
        "rythme",
        "type",
        "type ${1:Shape} = ${2:Circle(radius)} | ${0:Square(side)}",
        "type",
    ),
    (
        "rythme",
        "requires",
        "fn ${1:name}(${2:n})\n\trequires ${3:n > 0}\n\tensures ${4:result >= 0}\n\t$0\nend",
        "function with promises",
    ),
    (
        "rythme",
        "break",
        "if ${1:condition} then break$0",
        "leave a loop",
    ),
    (
        "rythme",
        "test",
        "test \"${1:it works}\"\n\tassert_eq(${2:1 + 1} ${0:2})\nend",
        "test",
    ),
    (
        "python",
        "def",
        "def ${1:name}(${2}):\n\t${0:pass}",
        "function",
    ),
    (
        "python",
        "class",
        "class ${1:Name}:\n\tdef __init__(self${2}):\n\t\t${0:pass}",
        "class",
    ),
    (
        "python",
        "for",
        "for ${1:item} in ${2:items}:\n\t${0:pass}",
        "loop",
    ),
    ("python", "if", "if ${1:condition}:\n\t${0:pass}", "if"),
    (
        "python",
        "main",
        "if __name__ == \"__main__\":\n\t${0:main()}",
        "main",
    ),
    // pytest and `unittest` both run it.
    (
        "python",
        "test",
        "class Test${1:Name}(unittest.TestCase):\n\tdef test_${2:it_works}(self):\n\t\tself.assertEqual(${3:1 + 1}, ${0:2})",
        "test",
    ),
    (
        "python",
        "try",
        "try:\n\t${1:pass}\nexcept ${2:Exception} as ${3:error}:\n\t${0:raise}",
        "try",
    ),
    (
        "python",
        "with",
        "with ${1:open(path)} as ${2:f}:\n\t${0:pass}",
        "with",
    ),
    (
        "javascript",
        "fn",
        "function ${1:name}(${2}) {\n\t$0\n}",
        "function",
    ),
    ("javascript", "af", "(${1}) => ${0:{\\}}", "arrow function"),
    (
        "javascript",
        "for",
        "for (let ${1:i} = 0; $1 < ${2:items}.length; $1++) {\n\t$0\n}",
        "loop",
    ),
    (
        "javascript",
        "forof",
        "for (const ${1:item} of ${2:items}) {\n\t$0\n}",
        "for of",
    ),
    ("javascript", "if", "if (${1:condition}) {\n\t$0\n}", "if"),
    (
        "javascript",
        "try",
        "try {\n\t$1\n} catch (${2:error}) {\n\t$0\n}",
        "try",
    ),
    ("javascript", "cl", "console.log(${1});", "console.log"),
    (
        "javascript",
        "imp",
        "import { ${2:name} } from \"${1:module}\";",
        "import",
    ),
    (
        "javascript",
        "class",
        "class ${1:Name} {\n\tconstructor(${2}) {\n\t\t$0\n\t}\n}",
        "class",
    ),
    (
        "javascript",
        "desc",
        "describe(\"${1:it}\", () => {\n\tit(\"${2:works}\", () => {\n\t\t$0\n\t});\n});",
        "test",
    ),
    (
        "javascriptreact",
        "rfc",
        "export default function ${1:${TM_FILENAME_BASE}}() {\n\treturn (\n\t\t<div>$0</div>\n\t);\n}",
        "React component",
    ),
    (
        "javascriptreact",
        "us",
        "const [${1:value}, set${2:Value}] = useState(${3});",
        "useState",
    ),
    (
        "typescript",
        "intf",
        "interface ${1:Name} {\n\t${2:field}: ${3:string};\n}",
        "interface",
    ),
    ("typescript", "type", "type ${1:Name} = ${0};", "type"),
    (
        "go",
        "func",
        "func ${1:name}(${2}) ${3}{\n\t$0\n}",
        "function",
    ),
    (
        "go",
        "for",
        "for ${1:i} := 0; $1 < ${2:n}; $1++ {\n\t$0\n}",
        "loop",
    ),
    (
        "go",
        "forr",
        "for ${1:_}, ${2:v} := range ${3:items} {\n\t$0\n}",
        "range",
    ),
    (
        "go",
        "iferr",
        "if err != nil {\n\treturn ${1:err}\n}",
        "if err",
    ),
    (
        "go",
        "struct",
        "type ${1:Name} struct {\n\t${2:Field} ${3:string}\n}",
        "structure",
    ),
    (
        "go",
        "test",
        "func Test${1:Name}(t *testing.T) {\n\t$0\n}",
        "test",
    ),
    (
        "go",
        "main",
        "package main\n\nfunc main() {\n\t$0\n}",
        "main",
    ),
    (
        "c",
        "main",
        "int main(int argc, char *argv[]) {\n\t$0\n\treturn 0;\n}",
        "main",
    ),
    (
        "c",
        "for",
        "for (int ${1:i} = 0; $1 < ${2:n}; $1++) {\n\t$0\n}",
        "loop",
    ),
    ("c", "inc", "#include <${1:stdio.h}>", "include"),
    (
        "cpp",
        "main",
        "int main(int argc, char *argv[]) {\n\t$0\n\treturn 0;\n}",
        "main",
    ),
    (
        "cpp",
        "for",
        "for (int ${1:i} = 0; $1 < ${2:n}; $1++) {\n\t$0\n}",
        "loop",
    ),
    (
        "cpp",
        "class",
        "class ${1:Name} {\npublic:\n\t${1}();\n\t~${1}();\n};",
        "class",
    ),
    (
        "java",
        "main",
        "public static void main(String[] args) {\n\t$0\n}",
        "main",
    ),
    ("java", "sout", "System.out.println(${1});", "print"),
    (
        "java",
        "class",
        "public class ${1:${TM_FILENAME_BASE}} {\n\t$0\n}",
        "class",
    ),
    ("csharp", "cw", "Console.WriteLine(${1});", "print"),
    (
        "php",
        "fn",
        "function ${1:name}(${2}) {\n\t$0\n}",
        "function",
    ),
    (
        "php",
        "foreach",
        "foreach (\\$${1:items} as \\$${2:item}) {\n\t$0\n}",
        "foreach",
    ),
    ("ruby", "def", "def ${1:name}\n\t$0\nend", "method"),
    (
        "shellscript",
        "if",
        "if [ ${1:condition} ]; then\n\t$0\nfi",
        "if",
    ),
    (
        "shellscript",
        "for",
        "for ${1:item} in ${2:items}; do\n\t$0\ndone",
        "loop",
    ),
    (
        "shellscript",
        "while",
        "while ${1:condition}; do\n\t$0\ndone",
        "loop",
    ),
    (
        "shellscript",
        "case",
        "case \"${1:value}\" in\n\t${2:pattern})\n\t\t$0\n\t\t;;\nesac",
        "case",
    ),
    (
        "shellscript",
        "function",
        "${1:name}() {\n\t$0\n}",
        "function",
    ),
    (
        "shellscript",
        "trap",
        "trap '${1:command}' ${2:EXIT}$0",
        "at the end",
    ),
    (
        "shellscript",
        "getopts",
        "while getopts \"${1:hv}\" ${2:option}; do\n\tcase \"\\$$2\" in\n\t\t${3:h}) $0 ;;\n\t\t*) exit 2 ;;\n\tesac\ndone",
        "options",
    ),
    (
        "shellscript",
        "bash",
        "#!/usr/bin/env bash\nset -euo pipefail\n\n$0",
        "script",
    ),
    ("markdown", "link", "[${1:text}](${2:https://})", "link"),
    ("markdown", "img", "![${1:alt}](${2:path})", "image"),
    ("markdown", "code", "```${1:rust}\n$0\n```", "code block"),
    (
        "markdown",
        "table",
        "| ${1:A} | ${2:B} |\n| --- | --- |\n| $3 | $0 |",
        "table",
    ),
    (
        "css",
        "media",
        "@media (max-width: ${1:600px}) {\n\t$0\n}",
        "media query",
    ),
    (
        "css",
        "grid",
        "display: grid;\ngrid-template-columns: ${1:repeat(3, 1fr)};\ngap: ${2:1rem};",
        "grid",
    ),
];

/// The languages whose snippets a document takes, in the names of VS Code.
pub fn scopes(language: Language, path: Option<&Path>) -> Vec<&'static str> {
    let id = vyron_lsp::servers::language_id(language);
    let jsx = path
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("jsx") || e.eq_ignore_ascii_case("tsx"));
    let mut list = vec![id];
    match id {
        "typescript" => list.push("javascript"),
        "typescriptreact" => list.extend(["typescript", "javascript", "javascriptreact"]),
        _ => {}
    }
    if jsx {
        list.push("javascriptreact");
        if id == "typescript" {
            list.push("typescriptreact");
        }
    }
    list
}

/// The snippets of a file in the format of VS Code: each `scope` given,
/// or `language` when the file is for one language (`rust.json`).
pub fn read(path: &Path, language: Option<&str>, scopes: &[&str]) -> Vec<Snippet> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(Value::Object(map)) = parse_jsonc(&text) else {
        return Vec::new();
    };
    if language.is_some_and(|l| !scopes.contains(&l)) {
        return Vec::new();
    }
    let mut list = Vec::new();
    for (name, v) in map {
        let scope_ok = match v.get("scope").and_then(Value::as_str) {
            Some(s) => s.split(',').any(|s| scopes.contains(&s.trim())),
            None => true,
        };
        if !scope_ok {
            continue;
        }
        let body = match v.get("body") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(lines)) => lines
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
            _ => continue,
        };
        let prefixes: Vec<String> = match v.get("prefix") {
            Some(Value::String(s)) => vec![s.clone()],
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            _ => continue,
        };
        let description = v
            .get("description")
            .and_then(Value::as_str)
            .map_or_else(|| name.clone(), str::to_owned);
        for prefix in prefixes {
            list.push(Snippet {
                prefix,
                body: body.clone(),
                description: description.clone(),
            });
        }
    }
    list
}

/// JSON with comments and trailing commas, as VS Code writes its files.
pub fn parse_jsonc(text: &str) -> serde_json::Result<Value> {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 1;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            continue;
        } else if c == ',' {
            // A comma before a closing bracket is left out.
            let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
            if !matches!(next, Some('}' | ']')) {
                out.push(c);
            }
        } else {
            out.push(c);
        }
        i += 1;
    }
    serde_json::from_str(&out)
}

/// The snippets of the user and of the project for a document, read again
/// every few seconds.
#[derive(Debug, Default)]
pub struct Cache {
    /// The snippets read last, if any.
    pub read: Option<Read>,
}

/// The snippets read for some folders and languages, and when.
#[derive(Debug)]
pub struct Read {
    /// The folders they were read from.
    pub dirs: Vec<PathBuf>,
    /// The languages they are for.
    pub scopes: Vec<&'static str>,
    /// When they were read.
    pub at: Instant,
    /// The snippets.
    pub list: Arc<Vec<Snippet>>,
}

/// How long the snippets read stay.
pub const FRESH: Duration = Duration::from_secs(4);

/// The files of snippets in a folder: `*.code-snippets`, and `*.json`
/// (for the language of their name).
pub fn files_in(dir: &Path, out: &mut Vec<(PathBuf, Option<String>)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut found: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    found.sort();
    for path in found {
        match path.extension().and_then(|e| e.to_str()) {
            Some("code-snippets") => out.push((path, None)),
            Some("json") => {
                let language = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned);
                out.push((path, language));
            }
            _ => {}
        }
    }
}

/// The values of the variables of snippets for a document.
pub fn variable(
    doc: &crate::document::Document,
    root: Option<&Path>,
    name: &str,
) -> Option<String> {
    let path = doc.path.as_deref();
    let now = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system());
    let (line, _) = doc.buffer.caret_position();
    Some(match name {
        "TM_FILENAME" => path?.file_name()?.to_string_lossy().into_owned(),
        "TM_FILENAME_BASE" => path?.file_stem()?.to_string_lossy().into_owned(),
        // Written in the document: as a person writes them.
        "TM_DIRECTORY" => plain(path?.parent()?).to_string_lossy().into_owned(),
        "TM_FILEPATH" => plain(path?).to_string_lossy().into_owned(),
        "RELATIVE_FILEPATH" => path?
            .strip_prefix(root?)
            .ok()?
            .to_string_lossy()
            .into_owned(),
        "WORKSPACE_NAME" => root?.file_name()?.to_string_lossy().into_owned(),
        "TM_LINE_INDEX" => line.to_string(),
        "TM_LINE_NUMBER" => (line + 1).to_string(),
        "TM_CURRENT_LINE" => doc.buffer.rope().line(line).trim_end().to_owned(),
        "TM_SELECTED_TEXT" => doc.buffer.selected_text(),
        "CLIPBOARD" => arboard::Clipboard::new().ok()?.get_text().ok()?,
        "CURRENT_YEAR" => now.year().to_string(),
        "CURRENT_YEAR_SHORT" => format!("{:02}", now.year() % 100),
        "CURRENT_MONTH" => format!("{:02}", now.month()),
        "CURRENT_DATE" => format!("{:02}", now.day()),
        "CURRENT_HOUR" => format!("{:02}", now.hour()),
        "CURRENT_MINUTE" => format!("{:02}", now.minute()),
        "CURRENT_SECOND" => format!("{:02}", now.second()),
        "CURRENT_SECONDS_UNIX" => jiff::Timestamp::now().as_second().to_string(),
        "RANDOM" => format!("{:06}", random() % 1_000_000),
        "RANDOM_HEX" => format!("{:06x}", random() % 0x100_0000),
        "UUID" => uuid(),
        "LINE_COMMENT" => doc.language.line_comment()?.to_owned(),
        _ => return None,
    })
}

/// A random UUID (version 4).
pub fn uuid() -> String {
    let (a, b) = (random(), random());
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xfff,
        0x8000 | (b >> 48) & 0x3fff,
        b & 0xffff_ffff_ffff
    )
}

/// A number that changes at each call.
pub fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    h.finish()
}

/// Puts a snippet written out in place of `range`, its first place
/// selected; Tab goes on to the next.
pub fn start(doc: &mut crate::document::Document, range: Range<usize>, e: Expanded) {
    let at = range.start;
    doc.buffer
        .replace_with_caret(range, &e.text, e.text.chars().count());
    let stops: Vec<Vec<Range<usize>>> = e
        .stops
        .iter()
        .map(|s| s.ranges.iter().map(|r| at + r.start..at + r.end).collect())
        .collect();
    let mut active = Active {
        version: TextVersion::default(),
        total: 0,
        stops,
        current: 0,
    };
    select(doc, &mut active);
    doc.view.scroll_to_caret = true;
}

/// Selects the place `active.current`: every range of it, one caret each.
/// The last place ends the snippet.
pub fn select(doc: &mut crate::document::Document, active: &mut Active) {
    let ranges = active.stops[active.current].clone();
    let sel = |r: &Range<usize>| Selection {
        anchor: r.start,
        head: r.end,
    };
    let main = ranges.first().map_or(Selection::default(), sel);
    let extra = ranges.iter().skip(1).map(sel).collect();
    doc.buffer.set_carets(main, extra);
    doc.view.scroll_to_caret = true;
    let last = active.current + 1 >= active.stops.len();
    if last {
        doc.view.snippet = Session::default();
    } else {
        active.version = doc.buffer.version();
        active.total = doc.buffer.rope().len_chars();
        doc.view.snippet = Session {
            active: Some(active.clone()),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_and_rythme_have_their_snippets() {
        for (language, wanted) in [
            (Language::Rust, &["fn", "match", "test"][..]),
            (
                Language::Rythme,
                &["fn", "for", "match", "type", "test", "requires", "break"],
            ),
            (Language::Go, &["func", "test"]),
            (Language::Python, &["def", "main", "test"]),
            (
                Language::Shell,
                &["if", "for", "while", "case", "function", "trap", "getopts"],
            ),
        ] {
            let scope = scopes(language, None)[0];
            for prefix in wanted {
                assert!(
                    BUILTIN.iter().any(|b| b.0 == scope && b.1 == *prefix),
                    "{scope} {prefix}"
                );
            }
        }
    }

    #[test]
    fn the_files_of_vs_code_are_read() {
        let dir = std::env::temp_dir().join(format!("vyron-snippets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("team.code-snippets");
        std::fs::write(
            &file,
            r#"{
  // The team's own.
  "Log": { "scope": "javascript,typescript", "prefix": ["log", "lg"], "body": ["console.log($1);", "$0"], "description": "Log it", },
  "Rust only": { "scope": "rust", "prefix": "x", "body": "x" },
  "Everywhere": { "prefix": "hi", "body": "Hello ${1:Nora}" },
}"#,
        )
        .unwrap();
        let list = read(&file, None, &["typescript", "javascript"]);
        let mut prefixes: Vec<&str> = list.iter().map(|s| s.prefix.as_str()).collect();
        prefixes.sort_unstable();
        assert_eq!(prefixes, ["hi", "lg", "log"]);
        let log = list.iter().find(|s| s.prefix == "log").unwrap();
        assert_eq!(log.body, "console.log($1);\n$0");
        assert_eq!(log.description, "Log it");
        // A file for one language.
        let rust = dir.join("rust.json");
        std::fs::write(
            &rust,
            r#"{"Main": {"prefix": "mn", "body": "fn main() {}"}}"#,
        )
        .unwrap();
        assert_eq!(read(&rust, Some("rust"), &["rust"]).len(), 1);
        assert!(read(&rust, Some("rust"), &["python"]).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_paths_a_snippet_writes_are_those_of_a_person() {
        let mut doc = crate::document::Document::untitled(
            vyron_filesystem::DocumentIds::default().give(),
            "a".into(),
        );
        let mut at = |file: &str, name: &str| {
            doc.set_path(PathBuf::from(file));
            variable(&doc, None, name).unwrap()
        };
        assert_eq!(at("/shop/src/a.rs", "TM_FILEPATH"), "/shop/src/a.rs");
        assert_eq!(at("/shop/src/a.rs", "TM_DIRECTORY"), "/shop/src");
        if cfg!(windows) {
            let file = r"\\?\C:\shop\a.rs";
            assert_eq!(at(file, "TM_FILEPATH"), r"C:\shop\a.rs");
            assert_eq!(at(file, "TM_DIRECTORY"), r"C:\shop");
        }
    }

    #[test]
    fn every_snippet_of_vyron_is_written_out() {
        for (lang, prefix, body, _) in BUILTIN {
            let e = vyron_core::snippet::expand(body, &|_| None);
            assert!(!e.text.is_empty(), "{lang} {prefix}");
            assert_eq!(e.stops.last().map(|s| s.number), Some(0), "{lang} {prefix}");
        }
        assert!(
            scopes(Language::TypeScript, Some(Path::new("a.tsx"))).contains(&"javascriptreact")
        );
    }
}
