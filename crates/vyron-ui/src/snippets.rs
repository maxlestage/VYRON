//! Snippets in the editor: a prefix then Tab writes its text, and Tab and
//! Shift+Tab go from one place to fill to the next (`for ${1:i} in …`).
//!
//! They come from VYRON (the usual ones of each language), from the user
//! (`snippets/` beside the settings: `rust.json`, `*.code-snippets`) and
//! from the project (`.vyron/snippets/*.json`, `.vscode/*.code-snippets`),
//! in the format of VS Code. The snippets of the language servers have
//! their places too.

use crate::workbench::Workbench;
use egui::{Event, Key, Modifiers, Ui};
use serde_json::Value;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vyron_core::language::Language;
use vyron_core::snippet::{self, Expanded};
use vyron_editor::buffer::Selection;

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
const BUILTIN: &[(&str, &str, &str, &str)] = &[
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
fn scopes(language: Language, path: Option<&Path>) -> Vec<&'static str> {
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
fn read(path: &Path, language: Option<&str>, scopes: &[&str]) -> Vec<Snippet> {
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
fn parse_jsonc(text: &str) -> serde_json::Result<Value> {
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
pub(crate) struct Cache {
    read: Option<Read>,
}

/// The snippets read for some folders and languages, and when.
#[derive(Debug)]
struct Read {
    dirs: Vec<PathBuf>,
    scopes: Vec<&'static str>,
    at: Instant,
    list: Arc<Vec<Snippet>>,
}

/// How long the snippets read stay.
const FRESH: Duration = Duration::from_secs(4);

/// The files of snippets in a folder: `*.code-snippets`, and `*.json`
/// (for the language of their name).
fn files_in(dir: &Path, out: &mut Vec<(PathBuf, Option<String>)>) {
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

impl Workbench {
    /// The snippets for a document: those of the project first, then of
    /// the user, then of VYRON.
    pub(crate) fn snippets_for(
        &mut self,
        language: Language,
        path: Option<&Path>,
    ) -> Arc<Vec<Snippet>> {
        let scopes = scopes(language, path);
        let mut dirs = Vec::new();
        if let Some(root) = self.tree.as_ref().map(|t| t.root().to_path_buf()) {
            dirs.push(root.join(".vyron").join("snippets"));
            dirs.push(root.join(".vscode"));
        }
        if let Some(config) = self.paths.as_ref().and_then(|p| p.themes.parent()) {
            dirs.push(config.join("snippets"));
        }
        if let Some(r) = &self.snippets.read
            && r.dirs == dirs
            && r.scopes == scopes
            && r.at.elapsed() < FRESH
        {
            return r.list.clone();
        }
        let mut list = Vec::new();
        for dir in &dirs {
            let mut files = Vec::new();
            files_in(dir, &mut files);
            for (file, lang) in files {
                // In `.vscode`, only the snippets: not the settings.
                if dir.ends_with(".vscode") && lang.is_some() {
                    continue;
                }
                list.extend(read(&file, lang.as_deref(), &scopes));
            }
        }
        for (lang, prefix, body, description) in BUILTIN {
            if scopes.contains(lang) {
                list.push(Snippet {
                    prefix: (*prefix).to_owned(),
                    body: (*body).to_owned(),
                    description: (*description).to_owned(),
                });
            }
        }
        let list = Arc::new(list);
        self.snippets.read = Some(Read {
            dirs,
            scopes,
            at: Instant::now(),
            list: list.clone(),
        });
        list
    }
}

/// The places of a snippet written in a document, Tab going through them.
#[derive(Debug, Clone, Default)]
pub struct Session {
    active: Option<Active>,
}

#[derive(Debug, Clone)]
struct Active {
    /// The version of the text and its length when last seen.
    version: u64,
    total: usize,
    /// The places, each with its ranges, in the order of Tab; the last is
    /// where the caret ends.
    stops: Vec<Vec<Range<usize>>>,
    current: usize,
}

impl Session {
    /// Whether a snippet is being filled.
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }
}

/// The values of the variables of snippets for a document.
fn variable(doc: &crate::document::Document, root: Option<&Path>, name: &str) -> Option<String> {
    let path = doc.path.as_deref();
    let now = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system());
    let (line, _) = doc.buffer.caret_position();
    Some(match name {
        "TM_FILENAME" => path?.file_name()?.to_string_lossy().into_owned(),
        "TM_FILENAME_BASE" => path?.file_stem()?.to_string_lossy().into_owned(),
        "TM_DIRECTORY" => path?.parent()?.to_string_lossy().into_owned(),
        "TM_FILEPATH" => path?.to_string_lossy().into_owned(),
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
pub(crate) fn uuid() -> String {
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
pub(crate) fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    h.finish()
}

/// Writes a snippet in place of `range` of the active document, and
/// selects its first place. `body` is in the syntax of snippets.
pub(crate) fn insert(wb: &mut Workbench, index: usize, range: Range<usize>, body: &str) {
    let root = wb.tree.as_ref().map(|t| t.root().to_path_buf());
    let doc = &mut wb.docs[index];
    let e = snippet::expand(body, &|name| variable(doc, root.as_deref(), name));
    let rope = doc.buffer.rope();
    let line = rope.char_to_line(range.start);
    let line_start = rope.line_to_char(line);
    let indent: String = rope
        .slice(line_start, range.start)
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let e = snippet::indent(e, &indent, &doc.buffer.indent_unit());
    start(doc, range, e);
}

/// Puts a snippet written out in place of `range`, its first place
/// selected; Tab goes on to the next.
pub(crate) fn start(doc: &mut crate::document::Document, range: Range<usize>, e: Expanded) {
    let at = range.start;
    doc.buffer
        .replace_with_caret(range, &e.text, e.text.chars().count());
    let stops: Vec<Vec<Range<usize>>> = e
        .stops
        .iter()
        .map(|s| s.ranges.iter().map(|r| at + r.start..at + r.end).collect())
        .collect();
    let mut active = Active {
        version: 0,
        total: 0,
        stops,
        current: 0,
    };
    select(doc, &mut active);
    doc.view.scroll_to_caret = true;
}

/// Selects the place `active.current`: every range of it, one caret each.
/// The last place ends the snippet.
fn select(doc: &mut crate::document::Document, active: &mut Active) {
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

/// Before the editor reads the keys: Tab and Shift+Tab go through the
/// places of the snippet being filled, Escape leaves it; else Tab after a
/// prefix writes its snippet.
pub(crate) fn before_editor(wb: &mut Workbench, ui: &mut Ui, index: usize, pane: usize) {
    let doc = &wb.docs[index];
    // Escape leaves the snippet (it also takes the focus from the editor).
    if doc.view.snippet.is_active() && ui.input(|i| i.key_pressed(Key::Escape)) {
        wb.docs[index].view.snippet = Session::default();
        return;
    }
    if ui.memory(|m| m.focused()) != Some(crate::editor::id(doc.id, pane)) {
        return;
    }
    let mut step: Option<bool> = None;
    let mut leave = false;
    let active = doc.view.snippet.is_active();
    let tab_alone = ui.input(|i| {
        i.events.iter().any(|e| {
            matches!(e, Event::Key { key: Key::Tab, pressed: true, modifiers, .. }
                if *modifiers == Modifiers::NONE)
        })
    });
    if active {
        ui.input_mut(|i| {
            i.events.retain(|e| match e {
                Event::Key {
                    key: Key::Tab,
                    pressed: true,
                    modifiers,
                    ..
                } if *modifiers == Modifiers::NONE || *modifiers == Modifiers::SHIFT => {
                    step = Some(!modifiers.shift);
                    false
                }
                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    modifiers,
                    ..
                } if *modifiers == Modifiers::NONE => {
                    leave = true;
                    false
                }
                _ => true,
            });
        });
        let doc = &mut wb.docs[index];
        if leave {
            doc.view.snippet = Session::default();
        } else if let Some(forward) = step
            && let Some(mut a) = doc.view.snippet.active.clone()
        {
            a.current = if forward {
                a.current + 1
            } else {
                a.current.saturating_sub(1)
            };
            select(doc, &mut a);
        }
        return;
    }
    if !tab_alone || !wb.settings.editor.snippets {
        return;
    }
    let Some((range, body)) = prefix_at_caret(wb, index) else {
        return;
    };
    let mut taken = false;
    ui.input_mut(|i| {
        i.events.retain(|e| match e {
            Event::Key {
                key: Key::Tab,
                pressed: true,
                modifiers,
                ..
            } if *modifiers == Modifiers::NONE && !taken => {
                taken = true;
                false
            }
            _ => true,
        });
    });
    insert(wb, index, range, &body);
}

/// The snippet whose prefix is just before the caret, and where the
/// prefix is.
fn prefix_at_caret(wb: &mut Workbench, index: usize) -> Option<(Range<usize>, String)> {
    let doc = &wb.docs[index];
    let b = &doc.buffer;
    let s = b.selection();
    if b.caret_count() > 1 || s.anchor != s.head {
        return None;
    }
    let rope = b.rope();
    let caret = s.head;
    if rope
        .char_at(caret)
        .is_some_and(|c| c.is_alphanumeric() || c == '_')
    {
        return None;
    }
    let line_start = rope.line_to_char(rope.char_to_line(caret));
    let before = rope.slice(line_start, caret);
    let word: String = before
        .chars()
        .rev()
        .take_while(|c| !c.is_whitespace() && !"([{,;=\"'`".contains(*c))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if word.is_empty() {
        return None;
    }
    let (language, path) = (doc.language, doc.path.clone());
    let list = wb.snippets_for(language, path.as_deref());
    // The longest prefix that ends the word: `#inc` as well as `inc`.
    let found = list
        .iter()
        .filter(|s| !s.prefix.is_empty() && word.ends_with(&s.prefix))
        .filter(|s| {
            let rest = &word[..word.len() - s.prefix.len()];
            rest.is_empty() || !rest.ends_with(|c: char| c.is_alphanumeric() || c == '_')
        })
        .max_by_key(|s| s.prefix.chars().count())?;
    let n = found.prefix.chars().count();
    Some((caret - n..caret, found.body.clone()))
}

/// After the editor: what is typed in a place moves the places after it;
/// typed elsewhere, or the caret gone out, the snippet is left.
pub(crate) fn after_editor(wb: &mut Workbench, index: usize) {
    let doc = &mut wb.docs[index];
    let Some(mut a) = doc.view.snippet.active.clone() else {
        return;
    };
    let b = &doc.buffer;
    let total = b.rope().len_chars();
    if b.version() != a.version {
        let current = a.stops[a.current].clone();
        let k = current.len() as isize;
        let delta = total as isize - a.total as isize;
        if k == 0 || delta % k != 0 {
            doc.view.snippet = Session::default();
            return;
        }
        let each = delta / k;
        // Each range of the place grows by `each`; what is after one moves.
        let shift = |at: usize, inclusive: bool| -> usize {
            let before = current
                .iter()
                .filter(|r| {
                    if inclusive {
                        r.start <= at
                    } else {
                        r.end <= at
                    }
                })
                .count() as isize;
            (at as isize + before * each).max(0) as usize
        };
        let grown: Vec<Range<usize>> = current
            .iter()
            .map(|r| {
                let s = shift(r.start, false);
                s..(s as isize + r.len() as isize + each).max(s as isize) as usize
            })
            .collect();
        for (i, stop) in a.stops.iter_mut().enumerate() {
            if i == a.current {
                *stop = grown.clone();
                continue;
            }
            for r in stop.iter_mut() {
                // A place inside the one typed in is gone with it.
                let s = shift(r.start, false);
                let e = shift(r.end, false).max(s);
                *r = s..e;
            }
        }
        // Every caret must be in the place typed in.
        let inside = b
            .selections()
            .iter()
            .all(|s| grown.iter().any(|r| r.start <= s.head && s.head <= r.end));
        if !inside {
            doc.view.snippet = Session::default();
            return;
        }
        a.version = b.version();
        a.total = total;
        doc.view.snippet = Session { active: Some(a) };
        return;
    }
    // The caret gone out of every place: the snippet is left.
    let head = b.selection().head;
    let near = a
        .stops
        .iter()
        .flatten()
        .any(|r| r.start <= head && head <= r.end);
    if !near {
        doc.view.snippet = Session::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn every_snippet_of_vyron_is_written_out() {
        for (lang, prefix, body, _) in BUILTIN {
            let e = snippet::expand(body, &|_| None);
            assert!(!e.text.is_empty(), "{lang} {prefix}");
            assert_eq!(e.stops.last().map(|s| s.number), Some(0), "{lang} {prefix}");
        }
        assert!(
            scopes(Language::TypeScript, Some(Path::new("a.tsx"))).contains(&"javascriptreact")
        );
    }
}
