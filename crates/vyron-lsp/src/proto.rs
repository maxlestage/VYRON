//! The messages of the protocol: what VYRON sends, and what it reads in the
//! answers. Positions are lines and columns; the columns of the protocol
//! count UTF-16 units unless the server agreed on UTF-8.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use vyron_core::process::unmarked_text;

// ── Positions ──────────────────────────────────────────────────────────

/// How the server counts columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Encoding {
    /// Bytes of UTF-8.
    Utf8,
    /// Units of UTF-16, the default of the protocol.
    #[default]
    Utf16,
    /// Characters.
    Utf32,
}

impl Encoding {
    /// From the name a server answers with.
    pub fn from_name(name: &str) -> Encoding {
        match name {
            "utf-8" => Encoding::Utf8,
            "utf-32" => Encoding::Utf32,
            _ => Encoding::Utf16,
        }
    }

    fn width(self, c: char) -> usize {
        match self {
            Encoding::Utf8 => c.len_utf8(),
            Encoding::Utf16 => c.len_utf16(),
            Encoding::Utf32 => 1,
        }
    }

    /// The column of the protocol of the `column`-th character of a line.
    pub fn to_server(self, line: &str, column: usize) -> usize {
        line.chars().take(column).map(|c| self.width(c)).sum()
    }

    /// The character at a column of the protocol (clamped to the line).
    pub fn from_server(self, line: &str, column: usize) -> usize {
        let mut units = 0;
        for (i, c) in line.chars().enumerate() {
            if units >= column || c == '\n' || c == '\r' {
                return i;
            }
            units += self.width(c);
        }
        line.chars().count()
    }
}

/// A place in a text, as the protocol gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PartialOrd, Ord)]
pub struct Position {
    /// The line, from 0.
    pub line: usize,
    /// The column, in the units of the server.
    pub character: usize,
}

/// A range of text, as the protocol gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Range {
    /// Where it starts.
    pub start: Position,
    /// Where it ends.
    pub end: Position,
}

fn position(v: &Value) -> Option<Position> {
    Some(Position {
        line: v.get("line")?.as_u64()? as usize,
        character: v.get("character")?.as_u64()? as usize,
    })
}

fn range(v: &Value) -> Option<Range> {
    Some(Range {
        start: position(v.get("start")?)?,
        end: position(v.get("end")?)?,
    })
}

/// A position for the protocol.
pub fn position_json(p: Position) -> Value {
    json!({ "line": p.line, "character": p.character })
}

// ── Files ──────────────────────────────────────────────────────────────

/// The address of a file: `file:///home/me/a%20b.rs`.
pub fn uri(path: &Path) -> String {
    // Windows writes canonical paths `\\?\C:\x`, and `\\?\UNC\server\x`.
    let text = unmarked_text(&path.to_string_lossy()).replace('\\', "/");
    let mut out = String::from(if text.starts_with("//") {
        "file:" // `//server/x`: the server is the host.
    } else {
        "file://"
    });
    if !text.starts_with('/') {
        out.push('/'); // `C:/x` on Windows.
    }
    out.push_str(&encoded(&text));
    out
}

/// A name as it is in an address.
pub(crate) fn encoded(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for b in name.bytes() {
        let keep = b.is_ascii_alphanumeric() || b"/-_.~:".contains(&b);
        if keep {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The file of an address, if it is one.
pub fn path(uri: &str) -> Option<PathBuf> {
    let text = decoded(uri)?;
    // `/C:/x` is `C:/x` on Windows.
    let text = if text.len() > 2 && text.as_bytes()[2] == b':' && text.starts_with('/') {
        text[1..].to_owned()
    } else {
        text
    };
    Some(PathBuf::from(text))
}

/// The name in the address of a file.
pub(crate) fn decoded(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(&rest[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

// ── What VYRON sends ───────────────────────────────────────────────────

/// The first message: who VYRON is and what it understands.
pub fn initialize(root: &Path, locale: &str) -> Value {
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    json!({
        "processId": std::process::id(),
        "clientInfo": { "name": "VYRON" },
        "locale": locale,
        "rootUri": uri(root),
        "rootPath": unmarked_text(&root.to_string_lossy()),
        "workspaceFolders": [{ "uri": uri(root), "name": name }],
        "capabilities": {
            "general": { "positionEncodings": ["utf-8", "utf-16"] },
            // The commands of code lenses VYRON runs itself; rust-analyzer
            // shows its lenses only to a client that says so.
            "experimental": { "commands": { "commands": CLIENT_COMMANDS } },
            "window": { "workDoneProgress": true, "showMessage": {} },
            "workspace": {
                "applyEdit": true,
                "symbol": { "symbolKind": { "valueSet": (1..=26).collect::<Vec<u8>>() } },
                "configuration": true,
                "workspaceFolders": true,
                "workspaceEdit": { "documentChanges": true },
                "didChangeWatchedFiles": { "dynamicRegistration": false },
                "fileOperations": { "willRename": true, "didRename": true },
                "semanticTokens": { "refreshSupport": true },
                "inlayHint": { "refreshSupport": true },
                "codeLens": { "refreshSupport": true },
            },
            "textDocument": {
                "synchronization": { "didSave": true, "willSave": false },
                "completion": {
                    "contextSupport": true,
                    "completionItem": {
                        "snippetSupport": true,
                        "labelDetailsSupport": true,
                        "documentationFormat": ["markdown", "plaintext"],
                        "deprecatedSupport": true,
                    },
                },
                "hover": { "contentFormat": ["markdown", "plaintext"] },
                "signatureHelp": {
                    "signatureInformation": {
                        "documentationFormat": ["markdown", "plaintext"],
                        "parameterInformation": { "labelOffsetSupport": true },
                    },
                },
                "definition": { "linkSupport": true },
                "typeDefinition": { "linkSupport": true },
                "implementation": { "linkSupport": true },
                "references": {},
                "rename": { "prepareSupport": false },
                "formatting": {},
                "rangeFormatting": {},
                "codeAction": {
                    "codeActionLiteralSupport": {
                        "codeActionKind": { "valueSet": [
                            "", "quickfix", "refactor", "refactor.extract", "refactor.inline",
                            "refactor.rewrite", "source", "source.organizeImports",
                        ] },
                    },
                    "isPreferredSupport": true,
                    "disabledSupport": true,
                    "dataSupport": true,
                    "resolveSupport": { "properties": ["edit"] },
                },
                "documentSymbol": {
                    "hierarchicalDocumentSymbolSupport": true,
                    "symbolKind": { "valueSet": (1..=26).collect::<Vec<u8>>() },
                },
                "publishDiagnostics": { "relatedInformation": false },
                "inlayHint": {},
                "documentHighlight": {},
                "callHierarchy": {},
                "typeHierarchy": {},
                "codeLens": {},
                "semanticTokens": {
                    "requests": { "full": true },
                    "tokenTypes": TOKEN_TYPES,
                    "tokenModifiers": TOKEN_MODIFIERS,
                    "formats": ["relative"],
                    "overlappingTokenSupport": false,
                    "multilineTokenSupport": false,
                },
            },
        },
    })
}

/// The commands of code lenses the client runs itself.
pub const CLIENT_COMMANDS: [&str; 7] = [
    "rust-analyzer.runSingle",
    "rust-analyzer.showReferences",
    "rust-analyzer.gotoLocation",
    "editor.action.showReferences",
    "rythme.runFile",
    "rythme.testFile",
    "rythme.runTest",
];

/// The kinds of names the client knows, for semantic tokens.
const TOKEN_TYPES: [&str; 23] = [
    "namespace",
    "type",
    "class",
    "enum",
    "interface",
    "struct",
    "typeParameter",
    "parameter",
    "variable",
    "property",
    "enumMember",
    "event",
    "function",
    "method",
    "macro",
    "keyword",
    "modifier",
    "comment",
    "string",
    "number",
    "regexp",
    "operator",
    "decorator",
];

/// What the client knows can be said of a name, for semantic tokens.
const TOKEN_MODIFIERS: [&str; 10] = [
    "declaration",
    "definition",
    "readonly",
    "static",
    "deprecated",
    "abstract",
    "async",
    "modification",
    "documentation",
    "defaultLibrary",
];

/// How a server names the kinds of tokens and what is said of them: the
/// legend of its semantic tokens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Legend {
    /// The kinds, by their number.
    pub types: Vec<String>,
    /// What is said of a token, by the number of its bit.
    pub modifiers: Vec<String>,
    /// The server also answers for some lines only (`semanticTokens/range`).
    pub range: bool,
}

/// A name as the server sees it: where it is on its line, what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticToken {
    /// The line, from 0.
    pub line: usize,
    /// Where it starts on the line, in the units of the server.
    pub start: usize,
    /// How long it is, in the units of the server.
    pub length: usize,
    /// Its kind: `parameter`, `function`, `type`…
    pub kind: String,
    /// What is said of it: `declaration`, `readonly`, `mutable`…
    pub modifiers: Vec<String>,
}

/// Reads the answer to `textDocument/semanticTokens/full`: numbers five by
/// five, each token placed from the one before.
pub fn semantic_tokens(result: &Value, legend: &Legend) -> Vec<SemanticToken> {
    let Some(data) = result.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    let numbers: Vec<usize> = data
        .iter()
        .map(|n| n.as_u64().unwrap_or(0) as usize)
        .collect();
    let mut out = Vec::with_capacity(numbers.len() / 5);
    let (mut line, mut start) = (0usize, 0usize);
    for t in numbers.as_chunks::<5>().0 {
        if t[0] > 0 {
            line += t[0];
            start = t[1];
        } else {
            start += t[1];
        }
        let Some(kind) = legend.types.get(t[3]) else {
            continue;
        };
        let modifiers = legend
            .modifiers
            .iter()
            .enumerate()
            .filter(|(bit, _)| *bit < usize::BITS as usize && t[4] & (1 << bit) != 0)
            .map(|(_, m)| m.clone())
            .collect();
        out.push(SemanticToken {
            line,
            start,
            length: t[2],
            kind: kind.clone(),
            modifiers,
        });
    }
    out
}

/// A document opened.
/// The text is taken, not copied: it can be a whole big file.
pub fn did_open(path: &Path, language_id: &str, version: i64, text: String) -> Value {
    json!({
        "textDocument": {
            "uri": uri(path),
            "languageId": language_id,
            "version": version,
            "text": text,
        }
    })
}

/// What happened to a file on the disk, as the protocol counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileChange {
    /// It was not there.
    Created = 1,
    /// Its content is another one.
    Changed = 2,
    /// It is not there any more.
    Deleted = 3,
}

/// Files that changed on the disk, open or not.
pub fn did_change_watched_files(files: &[(PathBuf, FileChange)]) -> Value {
    let changes: Vec<Value> = files
        .iter()
        .map(|(path, what)| json!({ "uri": uri(path), "type": *what as u8 }))
        .collect();
    json!({ "changes": changes })
}

/// A document changed: its whole text, taken, not copied.
pub fn did_change(path: &Path, version: i64, text: String) -> Value {
    json!({
        "textDocument": { "uri": uri(path), "version": version },
        "contentChanges": [{ "text": text }],
    })
}

/// A document changed: a range of the text before, and what is there now.
pub fn did_change_range(path: &Path, version: i64, range: Range, text: &str) -> Value {
    json!({
        "textDocument": { "uri": uri(path), "version": version },
        "contentChanges": [{
            "range": { "start": position_json(range.start), "end": position_json(range.end) },
            "text": text,
        }],
    })
}

/// A document saved or closed.
pub fn document(path: &Path) -> Value {
    json!({ "textDocument": { "uri": uri(path) } })
}

/// A place in a document, for completion, hover, definitions…
pub fn at(path: &Path, p: Position) -> Value {
    json!({ "textDocument": { "uri": uri(path) }, "position": position_json(p) })
}

/// Completion, with what started it.
pub fn completion(path: &Path, p: Position, trigger: Option<char>) -> Value {
    let mut v = at(path, p);
    v["context"] = match trigger {
        Some(c) => json!({ "triggerKind": 2, "triggerCharacter": c.to_string() }),
        None => json!({ "triggerKind": 1 }),
    };
    v
}

/// The other uses of a name.
pub fn references(path: &Path, p: Position) -> Value {
    let mut v = at(path, p);
    v["context"] = json!({ "includeDeclaration": true });
    v
}

/// A new name.
pub fn rename(path: &Path, p: Position, name: &str) -> Value {
    let mut v = at(path, p);
    v["newName"] = json!(name);
    v
}

/// The actions a server offers for a range, with the problems found in it
/// (as the server sent them).
pub fn code_action(path: &Path, range: Range, diagnostics: &[Value]) -> Value {
    json!({
        "textDocument": { "uri": uri(path) },
        "range": { "start": position_json(range.start), "end": position_json(range.end) },
        "context": { "diagnostics": diagnostics, "triggerKind": 1 },
    })
}

/// The actions of one kind only (`source.organizeImports`) for a range.
pub fn code_action_only(path: &Path, range: Range, kind: &str) -> Value {
    json!({
        "textDocument": { "uri": uri(path) },
        "range": { "start": position_json(range.start), "end": position_json(range.end) },
        "context": { "diagnostics": [], "only": [kind], "triggerKind": 1 },
    })
}

/// Formatting a range of a document.
pub fn range_formatting(path: &Path, range: Range, tab_size: usize, spaces: bool) -> Value {
    json!({
        "textDocument": { "uri": uri(path) },
        "range": { "start": position_json(range.start), "end": position_json(range.end) },
        "options": { "tabSize": tab_size, "insertSpaces": spaces },
    })
}

/// A command of the server, run on the server.
pub fn execute_command(command: &str, arguments: &Value) -> Value {
    let mut v = json!({ "command": command });
    if !arguments.is_null() {
        v["arguments"] = arguments.clone();
    }
    v
}

/// A symbol of the project, found by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSymbol {
    /// Its name.
    pub name: String,
    /// Its kind, as the protocol numbers them (12 a function…).
    pub kind: u64,
    /// What it is in: a type, a module.
    pub container: String,
    /// Its file.
    pub path: PathBuf,
    /// Where it is in the file (the start, when the server gives no range).
    pub at: Position,
}

/// Reads the answer to `workspace/symbol`: `SymbolInformation` or
/// `WorkspaceSymbol`, whose location may have no range.
pub fn project_symbols(result: &Value) -> Vec<ProjectSymbol> {
    result
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| {
                    let location = s.get("location")?;
                    Some(ProjectSymbol {
                        name: s.get("name")?.as_str()?.to_owned(),
                        kind: s.get("kind").and_then(Value::as_u64).unwrap_or(0),
                        container: s
                            .get("containerName")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        path: path(location.get("uri")?.as_str()?)?,
                        at: location
                            .get("range")
                            .and_then(range)
                            .map(|r| r.start)
                            .unwrap_or_default(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The hints of a range of a document: types, names of parameters.
/// Some lines of a document: for the semantic tokens of a part of it.
pub fn document_range(path: &Path, range: Range) -> Value {
    json!({
        "textDocument": { "uri": uri(path) },
        "range": { "start": position_json(range.start), "end": position_json(range.end) },
    })
}

/// The hints of some lines of a document.
pub fn inlay_hints(path: &Path, range: Range) -> Value {
    json!({
        "textDocument": { "uri": uri(path) },
        "range": { "start": position_json(range.start), "end": position_json(range.end) },
    })
}

/// A hint a server shows in the text: `: i32` after a name, `count:`
/// before an argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlayHint {
    /// Where, in the units of the server.
    pub position: Position,
    /// What it says.
    pub label: String,
    /// A space before it.
    pub padding_left: bool,
    /// A space after it.
    pub padding_right: bool,
}

/// Reads the answer to `textDocument/inlayHint`, in the order of the text.
pub fn inlay_hint_list(result: &Value) -> Vec<InlayHint> {
    let mut list: Vec<InlayHint> = result
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|h| {
                    let label = match h.get("label")? {
                        Value::String(s) => s.clone(),
                        Value::Array(parts) => parts
                            .iter()
                            .filter_map(|p| p.get("value")?.as_str())
                            .collect(),
                        _ => return None,
                    };
                    // One line, and not a whole page of it.
                    let label: String = label.replace(['\n', '\r'], " ").chars().take(80).collect();
                    if label.trim().is_empty() {
                        return None;
                    }
                    Some(InlayHint {
                        position: position(h.get("position")?)?,
                        label,
                        padding_left: h.get("paddingLeft") == Some(&Value::Bool(true)),
                        padding_right: h.get("paddingRight") == Some(&Value::Bool(true)),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    list.sort_by_key(|h| h.position);
    list
}

/// A place where the symbol at the caret is: read, written, or plain
/// text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentHighlight {
    /// Where, in the units of the server.
    pub range: Range,
    /// The symbol is given a value there.
    pub write: bool,
}

/// Reads the answer to `textDocument/documentHighlight`, in the order of
/// the text.
pub fn document_highlights(result: &Value) -> Vec<DocumentHighlight> {
    let mut list: Vec<DocumentHighlight> = result
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|h| {
                    Some(DocumentHighlight {
                        range: range(h.get("range")?)?,
                        write: h.get("kind").and_then(Value::as_u64) == Some(3),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    list.sort_by_key(|h| h.range.start);
    list
}

/// Formatting a whole document.
pub fn formatting(path: &Path, tab_size: usize, spaces: bool) -> Value {
    json!({
        "textDocument": { "uri": uri(path) },
        "options": { "tabSize": tab_size, "insertSpaces": spaces },
    })
}

// ── What servers answer ────────────────────────────────────────────────

/// How a server wants to hear of the changes of a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sync {
    /// It does not.
    None,
    /// The whole text, each time.
    #[default]
    Full,
    /// Only the range that changed.
    Incremental,
}

/// What a server can do, from its answer to `initialize`.
#[derive(Debug, Clone, Default)]
pub struct Capabilities {
    /// How it counts columns.
    pub encoding: Encoding,
    /// How it hears of changes.
    pub sync: Sync,
    /// Characters after which it offers completion.
    pub completion_triggers: Vec<char>,
    /// Characters after which it shows the signature.
    pub signature_triggers: Vec<char>,
    /// It completes.
    pub completion: bool,
    /// It explains on hover.
    pub hover: bool,
    /// It finds definitions.
    pub definition: bool,
    /// It finds references.
    pub references: bool,
    /// It renames.
    pub rename: bool,
    /// It formats.
    pub formatting: bool,
    /// It shows signatures.
    pub signature: bool,
    /// It lists the symbols of a document.
    pub symbols: bool,
    /// It offers actions: fixes, refactorings.
    pub code_actions: bool,
    /// It works out the changes of an action once it is chosen.
    pub resolve_actions: bool,
    /// It gives hints to show in the text.
    pub inlay_hints: bool,
    /// It formats a part of a document.
    pub range_formatting: bool,
    /// It searches the symbols of the whole project.
    pub workspace_symbols: bool,
    /// It finds where types are defined.
    pub type_definition: bool,
    /// It finds implementations.
    pub implementation: bool,
    /// It finds the other places of the symbol at the caret, in a document.
    pub document_highlight: bool,
    /// It finds the calls of a function, and what it calls.
    pub call_hierarchy: bool,
    /// Whether it gives the supertypes and subtypes of a type.
    pub type_hierarchy: bool,
    /// It colors the names of a whole document by what they are: its
    /// legend.
    pub semantic_tokens: Option<Legend>,
    /// Its name and version.
    pub server: Option<String>,
    /// It shows code lenses: actions and counts above the code.
    pub code_lens: bool,
    /// It works out the command of a lens once it is shown.
    pub code_lens_resolve: bool,
    /// The commands it runs (`workspace/executeCommand`).
    pub commands: Vec<String>,
    /// The files whose renaming it wants to hear of first, to change
    /// what points to them (`workspace/willRenameFiles`).
    pub will_rename: Vec<FileFilter>,
    /// The files whose renaming it wants to hear of after.
    pub did_rename: Vec<FileFilter>,
}

/// Whether a filter takes files, folders or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// Only files.
    File,
    /// Only folders.
    Folder,
}

/// Files a server cares about, from its `fileOperations`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFilter {
    /// The pattern, `**/*.{ts,tsx}`.
    pub glob: String,
    /// Files, folders, or both (`None`).
    pub kind: Option<FileKind>,
    /// Letters of any case match.
    pub ignore_case: bool,
}

impl FileFilter {
    /// Whether `path` (a folder when `folder`) is one of its files.
    pub fn matches(&self, path: &Path, folder: bool) -> bool {
        match self.kind {
            Some(FileKind::File) if folder => return false,
            Some(FileKind::Folder) if !folder => return false,
            _ => {}
        }
        let mut text = path.to_string_lossy().replace('\\', "/");
        let mut glob = self.glob.clone();
        if self.ignore_case {
            text = text.to_lowercase();
            glob = glob.to_lowercase();
        }
        let text: Vec<char> = text.chars().collect();
        expand(&glob).iter().any(|g| {
            let g: Vec<char> = g.chars().collect();
            glob_match(&g, &text)
        })
    }
}

/// Whether one of `filters` takes `path`.
pub fn filters_match(filters: &[FileFilter], path: &Path, folder: bool) -> bool {
    filters.iter().any(|f| f.matches(path, folder))
}

/// `a{b,c}d` as `abd` and `acd` (braces in braces too).
fn expand(glob: &str) -> Vec<String> {
    let chars: Vec<char> = glob.chars().collect();
    let Some(open) = chars.iter().position(|c| *c == '{') else {
        return vec![glob.to_owned()];
    };
    let mut depth = 0;
    let mut parts = Vec::new();
    let mut start = open + 1;
    for (i, c) in chars.iter().enumerate().skip(open) {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    parts.push(chars[start..i].iter().collect::<String>());
                    let before: String = chars[..open].iter().collect();
                    let after: String = chars[i + 1..].iter().collect();
                    return parts
                        .iter()
                        .flat_map(|p| expand(&format!("{before}{p}{after}")))
                        .collect();
                }
            }
            ',' if depth == 1 => {
                parts.push(chars[start..i].iter().collect::<String>());
                start = i + 1;
            }
            _ => {}
        }
    }
    // A brace never closed: as it is written.
    vec![glob.to_owned()]
}

/// A glob of the protocol: `**` any folders, `*` and `?` within one name,
/// `[a-z]` and `[!a-z]` one character.
fn glob_match(p: &[char], s: &[char]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some('*') if p.get(1) == Some(&'*') => {
            let rest = &p[2..];
            if rest.first() == Some(&'/') && glob_match(&rest[1..], s) {
                return true;
            }
            (0..=s.len()).any(|i| glob_match(rest, &s[i..]))
        }
        Some('*') => {
            for i in 0..=s.len() {
                if glob_match(&p[1..], &s[i..]) {
                    return true;
                }
                if s.get(i) == Some(&'/') {
                    break;
                }
            }
            false
        }
        Some('?') => s.first().is_some_and(|c| *c != '/') && glob_match(&p[1..], &s[1..]),
        Some('[') => {
            let Some(end) = p.iter().skip(1).position(|c| *c == ']').map(|e| e + 1) else {
                return s.first() == Some(&'[') && glob_match(&p[1..], &s[1..]);
            };
            let Some(&c) = s.first() else {
                return false;
            };
            let mut set = &p[1..end];
            let negated = matches!(set.first(), Some('!' | '^'));
            if negated {
                set = &set[1..];
            }
            let mut found = false;
            let mut i = 0;
            while i < set.len() {
                if i + 2 < set.len() && set[i + 1] == '-' {
                    found |= (set[i]..=set[i + 2]).contains(&c);
                    i += 3;
                } else {
                    found |= set[i] == c;
                    i += 1;
                }
            }
            found != negated && c != '/' && glob_match(&p[end + 1..], &s[1..])
        }
        Some(c) => s.first() == Some(c) && glob_match(&p[1..], &s[1..]),
    }
}

fn file_filters(v: Option<&Value>) -> Vec<FileFilter> {
    v.and_then(|o| o.get("filters"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter(|f| {
                    f.get("scheme")
                        .and_then(Value::as_str)
                        .is_none_or(|s| s == "file")
                })
                .filter_map(|f| {
                    let p = f.get("pattern")?;
                    Some(FileFilter {
                        glob: p.get("glob")?.as_str()?.to_owned(),
                        kind: match p.get("matches").and_then(Value::as_str) {
                            Some("file") => Some(FileKind::File),
                            Some("folder") => Some(FileKind::Folder),
                            _ => None,
                        },
                        ignore_case: p.pointer("/options/ignoreCase") == Some(&Value::Bool(true)),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A code lens: an action or a count shown with a line of code.
#[derive(Debug, Clone, PartialEq)]
pub struct CodeLens {
    /// Where it belongs.
    pub range: Range,
    /// What it says and does; `None` until resolved.
    pub command: Option<LensCommand>,
    /// The lens as the server sent it, to resolve it.
    pub raw: Value,
}

/// The command of a code lens.
#[derive(Debug, Clone, PartialEq)]
pub struct LensCommand {
    /// What it says: `▶︎ Run`, `3 implementations`.
    pub title: String,
    /// What it does; empty for a lens that only tells.
    pub command: String,
    /// Its arguments.
    pub arguments: Vec<Value>,
}

fn lens(v: &Value) -> Option<CodeLens> {
    let command = v.get("command").and_then(|c| {
        Some(LensCommand {
            title: c.get("title")?.as_str()?.trim().to_owned(),
            command: c
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            arguments: c
                .get("arguments")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        })
    });
    Some(CodeLens {
        range: range(v.get("range")?)?,
        command,
        raw: v.clone(),
    })
}

/// The parameters of `textDocument/codeLens`.
pub fn code_lens_params(path: &Path) -> Value {
    json!({ "textDocument": { "uri": uri(path) } })
}

/// Reads the answer to `textDocument/codeLens`, in the order of the text.
pub fn code_lenses(result: &Value) -> Vec<CodeLens> {
    let mut list: Vec<CodeLens> = result
        .as_array()
        .map(|a| a.iter().filter_map(lens).collect())
        .unwrap_or_default();
    list.sort_by_key(|l| (l.range.start.line, l.range.start.character));
    list
}

/// Reads the answer to `codeLens/resolve`.
pub fn resolved_lens(result: &Value) -> Option<CodeLens> {
    lens(result)
}

/// The places a lens of references or implementations lists:
/// `[uri, position, [locations]]`, the arguments of `showReferences`.
pub fn lens_locations(arguments: &[Value]) -> Vec<Location> {
    arguments.get(2).map(locations).unwrap_or_default()
}

/// What a lens of Rythme runs: the command line for the file it names,
/// and for its test.
pub fn rythme_runnable(command: &str, arguments: &[Value]) -> Option<Vec<String>> {
    let file = path(arguments.first()?.as_str()?)?;
    let file = file.to_string_lossy().into_owned();
    let words: Vec<&str> = match command {
        "rythme.runFile" => vec!["rythme", &file],
        "rythme.testFile" => vec!["rythme", "test", &file],
        "rythme.runTest" => match arguments.get(1)?.as_str()? {
            // A name that would press keys in the terminal: the whole file.
            name if name.contains(char::is_control) => vec!["rythme", "test", &file],
            name => vec!["rythme", "test", &file, "--filter", name],
        },
        _ => return None,
    };
    Some(words.into_iter().map(str::to_owned).collect())
}

/// The settings a server asks for: none, except the Python of the project's
/// environment, which Pyright does not look for by itself. Without it, what
/// is installed there is not found.
pub fn configuration(params: &Value, python: impl Fn() -> Option<PathBuf>) -> Value {
    let items = params["items"].as_array().map_or(&[][..], Vec::as_slice);
    let answer = |item: &Value| match item["section"].as_str() {
        Some("python") => match python() {
            Some(path) => json!({ "pythonPath": unmarked_text(&path.to_string_lossy()) }),
            None => Value::Null,
        },
        _ => Value::Null,
    };
    Value::Array(items.iter().map(answer).collect())
}

/// A program a lens of rust-analyzer runs (`rust-analyzer.runSingle`):
/// the folder, then the command line.
pub fn cargo_runnable(arguments: &[Value]) -> Option<(Option<PathBuf>, Vec<String>)> {
    let r = arguments.first()?;
    if r.get("kind").and_then(Value::as_str) != Some("cargo") {
        return None;
    }
    let args = r.get("args")?;
    let words = |key: &str| -> Vec<String> {
        args.get(key)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|w| Some(w.as_str()?.to_owned()))
                    .collect()
            })
            .unwrap_or_default()
    };
    let dir = args
        .get("cwd")
        .or_else(|| args.get("workspaceRoot"))
        .and_then(Value::as_str)
        .map(PathBuf::from);
    let program = args
        .get("overrideCargo")
        .and_then(Value::as_str)
        .unwrap_or("cargo")
        .to_owned();
    let mut line = vec![program];
    line.extend(words("cargoArgs"));
    let extra = words("executableArgs");
    if !extra.is_empty() {
        if !line.iter().any(|w| w == "--") {
            line.push("--".into());
        }
        line.extend(extra);
    }
    Some((dir, line))
}

/// The parameters of `workspace/willRenameFiles` and `didRenameFiles`.
pub fn rename_files(renames: &[(PathBuf, PathBuf)]) -> Value {
    let files: Vec<Value> = renames
        .iter()
        .map(|(from, to)| json!({ "oldUri": uri(from), "newUri": uri(to) }))
        .collect();
    json!({ "files": files })
}

fn offered(v: &Value, key: &str) -> bool {
    match v.get(key) {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(_) => true,
    }
}

fn chars(v: Option<&Value>) -> Vec<char> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|c| c.as_str()?.chars().next())
                .collect()
        })
        .unwrap_or_default()
}

/// Reads the answer to `initialize`.
pub fn capabilities(result: &Value) -> Capabilities {
    let c = &result["capabilities"];
    let server = result.get("serverInfo").and_then(|s| {
        let name = s.get("name")?.as_str()?;
        Some(match s.get("version").and_then(Value::as_str) {
            Some(v) => format!("{name} {v}"),
            None => name.to_owned(),
        })
    });
    // A number, or the `change` of an object; the whole text when unsaid.
    let sync = match c
        .get("textDocumentSync")
        .and_then(|v| v.as_u64().or_else(|| v.get("change")?.as_u64()))
    {
        Some(0) => Sync::None,
        Some(2) => Sync::Incremental,
        _ => Sync::Full,
    };
    Capabilities {
        encoding: c
            .get("positionEncoding")
            .and_then(Value::as_str)
            .map(Encoding::from_name)
            .unwrap_or_default(),
        sync,
        completion_triggers: chars(c.pointer("/completionProvider/triggerCharacters")),
        signature_triggers: chars(c.pointer("/signatureHelpProvider/triggerCharacters")),
        completion: offered(c, "completionProvider"),
        hover: offered(c, "hoverProvider"),
        definition: offered(c, "definitionProvider"),
        references: offered(c, "referencesProvider"),
        rename: offered(c, "renameProvider"),
        formatting: offered(c, "documentFormattingProvider"),
        signature: offered(c, "signatureHelpProvider"),
        symbols: offered(c, "documentSymbolProvider"),
        code_actions: offered(c, "codeActionProvider"),
        resolve_actions: c.pointer("/codeActionProvider/resolveProvider")
            == Some(&Value::Bool(true)),
        inlay_hints: offered(c, "inlayHintProvider"),
        workspace_symbols: offered(c, "workspaceSymbolProvider"),
        range_formatting: offered(c, "documentRangeFormattingProvider"),
        type_definition: offered(c, "typeDefinitionProvider"),
        implementation: offered(c, "implementationProvider"),
        document_highlight: offered(c, "documentHighlightProvider"),
        call_hierarchy: offered(c, "callHierarchyProvider"),
        type_hierarchy: offered(c, "typeHierarchyProvider"),
        semantic_tokens: c
            .get("semanticTokensProvider")
            .filter(|p| offered(p, "full"))
            .and_then(|p| {
                let names = |key: &str| -> Vec<String> {
                    p.pointer(&format!("/legend/{key}"))
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(|n| Some(n.as_str()?.to_owned()))
                                .collect()
                        })
                        .unwrap_or_default()
                };
                let legend = Legend {
                    types: names("tokenTypes"),
                    modifiers: names("tokenModifiers"),
                    range: offered(p, "range"),
                };
                (!legend.types.is_empty()).then_some(legend)
            }),
        server,
        code_lens: offered(c, "codeLensProvider"),
        code_lens_resolve: c.pointer("/codeLensProvider/resolveProvider")
            == Some(&Value::Bool(true)),
        commands: c
            .pointer("/executeCommandProvider/commands")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|n| Some(n.as_str()?.to_owned()))
                    .collect()
            })
            .unwrap_or_default(),
        will_rename: file_filters(c.pointer("/workspace/fileOperations/willRename")),
        did_rename: file_filters(c.pointer("/workspace/fileOperations/didRename")),
    }
}

/// How serious a diagnostic is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// An error.
    Error,
    /// A warning.
    Warning,
    /// Information.
    Info,
    /// A hint.
    Hint,
}

/// A problem a server found in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Where.
    pub range: Range,
    /// How serious.
    pub severity: Severity,
    /// What.
    pub message: String,
    /// Who found it (`rustc`, `clippy`, `Pylance`…).
    pub source: Option<String>,
    /// Its code (`E0308`).
    pub code: Option<String>,
    /// As the server sent it: given back when asking for its fixes.
    pub raw: Value,
    /// The command of an extension that found it; none for a server.
    pub by: Option<Box<Finder>>,
}

/// A command of an extension that found problems: what it said of a file goes
/// when it says something else of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finder {
    /// The extension, by its id.
    pub extension: String,
    /// The command, by its id.
    pub command: String,
    /// The document it was given.
    pub given: Option<PathBuf>,
}

/// The problems of a file: its path, and them.
pub fn diagnostics(params: &Value) -> Option<(PathBuf, Vec<Diagnostic>)> {
    let file = path(params.get("uri")?.as_str()?)?;
    let list = params
        .get("diagnostics")?
        .as_array()?
        .iter()
        .filter_map(|d| {
            Some(Diagnostic {
                range: range(d.get("range")?)?,
                severity: match d.get("severity").and_then(Value::as_u64) {
                    Some(2) => Severity::Warning,
                    Some(3) => Severity::Info,
                    Some(4) => Severity::Hint,
                    _ => Severity::Error,
                },
                message: d.get("message")?.as_str()?.to_owned(),
                source: d.get("source").and_then(Value::as_str).map(str::to_owned),
                code: match d.get("code") {
                    Some(Value::String(s)) => Some(s.clone()),
                    Some(Value::Number(n)) => Some(n.to_string()),
                    _ => None,
                },
                raw: d.clone(),
                by: None,
            })
        })
        .collect();
    Some((file, list))
}

/// A change of text: a range and what goes there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    /// The range replaced.
    pub range: Range,
    /// The new text.
    pub text: String,
}

fn text_edit(v: &Value) -> Option<TextEdit> {
    // An `InsertReplaceEdit` has `insert` and `replace` instead of `range`.
    let r = v.get("range").or_else(|| v.get("replace"))?;
    Some(TextEdit {
        range: range(r)?,
        text: v.get("newText")?.as_str()?.to_owned(),
    })
}

/// A list of changes of text.
pub fn text_edits(v: &Value) -> Vec<TextEdit> {
    v.as_array()
        .map(|a| a.iter().filter_map(text_edit).collect())
        .unwrap_or_default()
}

/// What kind of thing a completion is.
pub fn kind_name(kind: u64) -> &'static str {
    match kind {
        2 => "method",
        3 => "function",
        4 => "constructor",
        5 => "field",
        6 => "variable",
        7 => "class",
        8 => "interface",
        9 => "module",
        10 => "property",
        11 => "unit",
        12 => "value",
        13 => "enum",
        14 => "keyword",
        15 => "snippet",
        16 => "color",
        17 => "file",
        18 => "reference",
        19 => "folder",
        20 => "member",
        21 => "constant",
        22 => "struct",
        23 => "event",
        24 => "operator",
        25 => "type",
        _ => "text",
    }
}

/// A symbol of a document: a function, a type, a field…
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// Its name.
    pub name: String,
    /// Its kind, from 1 (file) to 26 (type parameter), as the protocol
    /// numbers them.
    pub kind: u64,
    /// The symbols it is in, from the outside: `Workbench › new`.
    pub container: String,
    /// How deep it is, from 0.
    pub depth: usize,
    /// Where its name is.
    pub at: Position,
    /// All of it: from its first line to its last.
    pub span: Range,
}

/// The symbols of a document, in the order of the text: from a list of
/// `DocumentSymbol` (a tree) or of `SymbolInformation` (flat).
pub fn symbols(result: &Value) -> Vec<Symbol> {
    fn walk(list: &[Value], container: &[String], out: &mut Vec<Symbol>) {
        for v in list {
            let Some(name) = v.get("name").and_then(Value::as_str) else {
                continue;
            };
            let kind = v.get("kind").and_then(Value::as_u64).unwrap_or(0);
            let (at, span, children) = match v.get("selectionRange").or_else(|| v.get("range")) {
                Some(r) => (
                    range(r).map(|r| r.start),
                    v.get("range").and_then(range),
                    v.get("children"),
                ),
                // `SymbolInformation`: its place, and the name of its container.
                None => {
                    let r = v.pointer("/location/range").and_then(range);
                    (r.map(|r| r.start), r, None)
                }
            };
            let Some(at) = at else {
                continue;
            };
            let span = span.unwrap_or(Range { start: at, end: at });
            let mut outer = container.to_vec();
            if let Some(c) = v.get("containerName").and_then(Value::as_str)
                && !c.is_empty()
            {
                outer.push(c.to_owned());
            }
            out.push(Symbol {
                name: name.to_owned(),
                kind,
                container: outer.join(" › "),
                depth: container.len(),
                at,
                span,
            });
            if let Some(children) = children.and_then(Value::as_array) {
                let mut inner = container.to_vec();
                inner.push(name.to_owned());
                walk(children, &inner, out);
            }
        }
    }
    let mut out = Vec::new();
    if let Some(list) = result.as_array() {
        walk(list, &[], &mut out);
    }
    // The flat lists come in any order.
    out.sort_by_key(|s| s.at);
    out
}

/// A proposal of completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    /// What the list shows.
    pub label: String,
    /// Its kind (see [`kind_name`]).
    pub kind: u64,
    /// A short detail: a type, a signature.
    pub detail: Option<String>,
    /// Its documentation, in Markdown.
    pub documentation: Option<String>,
    /// The text to put, when there is no edit.
    pub insert: String,
    /// The text is a snippet (`${1:x}`).
    pub snippet: bool,
    /// The exact change, when the server gives one.
    pub edit: Option<TextEdit>,
    /// What to compare the typed word with.
    pub filter: String,
    /// The order the server wants.
    pub sort: String,
    /// More changes (an `use` added at the top).
    pub more: Vec<TextEdit>,
    /// It should not be used any more.
    pub deprecated: bool,
}

fn documentation(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        Value::Object(o) => o.get("value")?.as_str().map(str::to_owned),
        _ => None,
    }
    .filter(|s| !s.trim().is_empty())
}

/// The proposals of an answer to `completion`.
pub fn completions(result: &Value) -> Vec<Completion> {
    let items = match result {
        Value::Array(a) => a,
        Value::Object(_) => match result.get("items").and_then(Value::as_array) {
            Some(a) => a,
            None => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    items
        .iter()
        .filter_map(|i| {
            let label = i.get("label")?.as_str()?.to_owned();
            let edit = i.get("textEdit").and_then(text_edit);
            let insert = i
                .get("insertText")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| edit.as_ref().map(|e| e.text.clone()))
                .unwrap_or_else(|| label.clone());
            let mut detail = i.get("detail").and_then(Value::as_str).map(str::to_owned);
            if detail.is_none() {
                detail = i
                    .pointer("/labelDetails/description")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
            }
            Some(Completion {
                kind: i.get("kind").and_then(Value::as_u64).unwrap_or(1),
                detail: detail.filter(|d| !d.is_empty()),
                documentation: documentation(i.get("documentation")),
                insert,
                snippet: i.get("insertTextFormat").and_then(Value::as_u64) == Some(2),
                edit,
                filter: i
                    .get("filterText")
                    .and_then(Value::as_str)
                    .unwrap_or(&label)
                    .to_owned(),
                sort: i
                    .get("sortText")
                    .and_then(Value::as_str)
                    .unwrap_or(&label)
                    .to_owned(),
                more: i
                    .get("additionalTextEdits")
                    .map(text_edits)
                    .unwrap_or_default(),
                deprecated: i.get("deprecated").and_then(Value::as_bool) == Some(true)
                    || i.get("tags")
                        .and_then(Value::as_array)
                        .is_some_and(|t| t.iter().any(|x| x.as_u64() == Some(1))),
                label,
            })
        })
        .collect()
}

/// A snippet as plain text: `println!(${1:x})$0` is `println!(x)`, with
/// the text of the first stop (`x`), to select.
pub fn expand_snippet(snippet: &str) -> (String, std::ops::Range<usize>) {
    let chars: Vec<char> = snippet.chars().collect();
    let mut out = String::new();
    // The place of each stop: the first time its number is seen.
    let mut stops: Vec<(u32, std::ops::Range<usize>)> = Vec::new();
    let mut open: Vec<(u32, usize)> = Vec::new();
    let mut i = 0;
    let note =
        |stops: &mut Vec<(u32, std::ops::Range<usize>)>, n: u32, r: std::ops::Range<usize>| {
            if !stops.iter().any(|(m, _)| *m == n) {
                stops.push((n, r));
            }
        };
    while i < chars.len() {
        let c = chars[i];
        let here = out.chars().count();
        if c == '\\' && i + 1 < chars.len() {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '$' && i + 1 < chars.len() {
            if chars[i + 1].is_ascii_digit() {
                let mut j = i + 1;
                let mut n = 0u32;
                while j < chars.len() && chars[j].is_ascii_digit() {
                    n = n * 10 + chars[j].to_digit(10).unwrap_or(0);
                    j += 1;
                }
                note(&mut stops, n, here..here);
                i = j;
                continue;
            }
            if chars[i + 1] == '{' {
                let mut j = i + 2;
                let mut n = 0u32;
                while j < chars.len() && chars[j].is_ascii_digit() {
                    n = n * 10 + chars[j].to_digit(10).unwrap_or(0);
                    j += 1;
                }
                if j < chars.len() && chars[j] == '|' {
                    // `${1|a,b|}`: the first choice.
                    let mut k = j + 1;
                    while k < chars.len() && chars[k] != ',' && chars[k] != '|' {
                        out.push(chars[k]);
                        k += 1;
                    }
                    while k < chars.len() && chars[k] != '}' {
                        k += 1;
                    }
                    note(&mut stops, n, here..out.chars().count());
                    i = k + 1;
                    continue;
                }
                if j < chars.len() && chars[j] == ':' {
                    j += 1;
                }
                // Its default is kept; it ends at the matching `}`.
                open.push((n, here));
                i = j;
                continue;
            }
        }
        if c == '}'
            && let Some((n, from)) = open.pop()
        {
            note(&mut stops, n, from..here);
            i += 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    let len = out.chars().count();
    let first = stops
        .iter()
        .filter(|(n, _)| *n > 0)
        .min_by_key(|(n, _)| *n)
        .or_else(|| stops.iter().find(|(n, _)| *n == 0))
        .map(|(_, r)| r.clone())
        .unwrap_or(len..len);
    (out, first)
}

/// The text of an answer to `hover`, in Markdown.
pub fn hover(result: &Value) -> Option<String> {
    let contents = result.get("contents")?;
    let one = |v: &Value| -> Option<String> {
        match v {
            Value::String(s) => Some(s.clone()),
            Value::Object(o) => {
                let value = o.get("value")?.as_str()?;
                match o.get("language").and_then(Value::as_str) {
                    Some(lang) => Some(format!("```{lang}\n{value}\n```")),
                    None => Some(value.to_owned()),
                }
            }
            _ => None,
        }
    };
    let text = match contents {
        Value::Array(a) => a.iter().filter_map(one).collect::<Vec<_>>().join("\n\n"),
        v => one(v)?,
    };
    (!text.trim().is_empty()).then_some(text)
}

/// The signature of the call around the caret, and the parameter at it
/// (as a range of characters of the label).
pub fn signature(
    result: &Value,
) -> Option<(String, Option<std::ops::Range<usize>>, Option<String>)> {
    let sigs = result.get("signatures")?.as_array()?;
    let active = result
        .get("activeSignature")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let sig = sigs.get(active).or_else(|| sigs.first())?;
    let label = sig.get("label")?.as_str()?.to_owned();
    let param = sig
        .get("activeParameter")
        .or_else(|| result.get("activeParameter"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let range = sig
        .get("parameters")
        .and_then(Value::as_array)
        .and_then(|p| p.get(param))
        .and_then(|p| match p.get("label")? {
            Value::String(s) => {
                let start = label.find(s.as_str())?;
                let start = label[..start].chars().count();
                Some(start..start + s.chars().count())
            }
            Value::Array(a) => {
                // Offsets in UTF-16 units.
                let a16 = a.first()?.as_u64()? as usize;
                let b16 = a.get(1)?.as_u64()? as usize;
                let a = Encoding::Utf16.from_server(&label, a16);
                let b = Encoding::Utf16.from_server(&label, b16);
                Some(a..b)
            }
            _ => None,
        });
    let doc = documentation(sig.get("documentation"));
    Some((label, range, doc))
}

/// A place in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// The file.
    pub path: PathBuf,
    /// The range.
    pub range: Range,
}

/// The places of an answer to `definition` or `references`.
pub fn locations(result: &Value) -> Vec<Location> {
    let one = |v: &Value| -> Option<Location> {
        // A `LocationLink` has `targetUri` and `targetSelectionRange`.
        let uri = v.get("uri").or_else(|| v.get("targetUri"))?.as_str()?;
        let r = v
            .get("range")
            .or_else(|| v.get("targetSelectionRange"))
            .or_else(|| v.get("targetRange"))?;
        Some(Location {
            path: path(uri)?,
            range: range(r)?,
        })
    };
    match result {
        Value::Array(a) => a.iter().filter_map(one).collect(),
        Value::Object(_) => one(result).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// The function at a place, as `textDocument/prepareCallHierarchy`
/// answers: its name, and the item to send back to ask its calls.
pub fn call_item(result: &Value) -> Option<(String, Value)> {
    let item = match result {
        Value::Array(a) => a.first()?,
        Value::Object(_) => result,
        _ => return None,
    };
    let name = item.get("name")?.as_str()?.to_owned();
    Some((name, item.clone()))
}

/// The question of the calls of a function, or of what it calls.
pub fn calls(item: &Value) -> Value {
    json!({ "item": item })
}

/// A call found: the function on the other end, and a place to go.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    /// The name of the function that calls, or that is called.
    pub name: String,
    /// For the calls of a function, where it is called; for what it
    /// calls, where that is defined.
    pub place: Location,
}

/// Reads the answer to `typeHierarchy/supertypes` or
/// `typeHierarchy/subtypes`: each type and where it is defined.
pub fn type_list(result: &Value) -> Vec<Call> {
    let Some(list) = result.as_array() else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|item| {
            Some(Call {
                name: item.get("name")?.as_str()?.to_owned(),
                place: Location {
                    path: item.get("uri").and_then(Value::as_str).and_then(path)?,
                    range: item
                        .get("selectionRange")
                        .or_else(|| item.get("range"))
                        .and_then(range)?,
                },
            })
        })
        .collect()
}

/// Reads the answer to `callHierarchy/incomingCalls` (`incoming`) or
/// `callHierarchy/outgoingCalls`.
pub fn call_list(result: &Value, incoming: bool) -> Vec<Call> {
    let Some(list) = result.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for call in list {
        let Some(item) = call.get(if incoming { "from" } else { "to" }) else {
            continue;
        };
        let (Some(name), Some(path)) = (
            item.get("name").and_then(Value::as_str),
            item.get("uri").and_then(Value::as_str).and_then(path),
        ) else {
            continue;
        };
        let own = item
            .get("selectionRange")
            .or_else(|| item.get("range"))
            .and_then(range);
        // The calls of a function: each place the caller calls it.
        let ranges: Vec<Range> = if incoming {
            call.get("fromRanges")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(range).collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let ranges = if ranges.is_empty() {
            own.into_iter().collect()
        } else {
            ranges
        };
        for r in ranges {
            out.push(Call {
                name: name.to_owned(),
                place: Location {
                    path: path.clone(),
                    range: r,
                },
            });
        }
    }
    out
}

/// Something a server offers to do at a place: a fix, a refactoring.
#[derive(Debug, Clone, PartialEq)]
pub struct CodeAction {
    /// What it does, in the words of the server.
    pub title: String,
    /// `quickfix`, `refactor.extract`, `source.organizeImports`…
    pub kind: String,
    /// The fix most likely wanted.
    pub preferred: bool,
    /// The changes, a `WorkspaceEdit`, when the server already gave them.
    pub edit: Option<Value>,
    /// A command to run on the server afterwards: its name and arguments.
    pub command: Option<(String, Value)>,
    /// The action as it came, to ask the server for its changes.
    pub raw: Value,
}

/// The actions of an answer to `textDocument/codeAction` (or a single one,
/// resolved), the preferred fixes first; those the server says cannot be
/// done here are left out.
pub fn code_actions(result: &Value) -> Vec<CodeAction> {
    let list = match result {
        Value::Array(list) => list.as_slice(),
        Value::Object(_) => std::slice::from_ref(result),
        _ => &[],
    };
    let command = |c: &Value| -> Option<(String, Value)> {
        Some((
            c.get("command")?.as_str()?.to_owned(),
            c.get("arguments").cloned().unwrap_or(Value::Null),
        ))
    };
    let mut out: Vec<CodeAction> = list
        .iter()
        .filter(|a| a.get("disabled").is_none())
        .filter_map(|a| {
            let title = a.get("title")?.as_str()?.to_owned();
            // A bare `Command`: its `command` is a name.
            if a.get("command").is_some_and(Value::is_string) {
                return Some(CodeAction {
                    title,
                    kind: String::new(),
                    preferred: false,
                    edit: None,
                    command: command(a),
                    raw: a.clone(),
                });
            }
            Some(CodeAction {
                title,
                kind: a
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                preferred: a.get("isPreferred").and_then(Value::as_bool) == Some(true),
                edit: a.get("edit").filter(|e| !e.is_null()).cloned(),
                command: a.get("command").and_then(command),
                raw: a.clone(),
            })
        })
        .collect();
    out.sort_by_key(|a| !a.preferred);
    out
}

/// The changes of a file, in a `WorkspaceEdit`.
#[derive(Debug, Clone)]
pub struct FileEdits {
    /// The file.
    pub path: PathBuf,
    /// The version of the text they are for, if the server says it.
    pub version: Option<i64>,
    /// The changes.
    pub edits: Vec<TextEdit>,
}

/// The changes of a `WorkspaceEdit`, file by file.
pub fn workspace_edit(v: &Value) -> Vec<FileEdits> {
    let mut out = Vec::new();
    if let Some(changes) = v.get("changes").and_then(Value::as_object) {
        for (uri, edits) in changes {
            if let Some(path) = path(uri) {
                let edits = text_edits(edits);
                out.push(FileEdits {
                    path,
                    version: None,
                    edits,
                });
            }
        }
    }
    if let Some(list) = v.get("documentChanges").and_then(Value::as_array) {
        for change in list {
            let Some(uri) = change.pointer("/textDocument/uri").and_then(Value::as_str) else {
                continue; // Creating, renaming or deleting files: not done.
            };
            if let (Some(path), Some(edits)) = (path(uri), change.get("edits")) {
                let version = change.pointer("/textDocument/version");
                out.push(FileEdits {
                    path,
                    version: version.and_then(Value::as_i64),
                    edits: text_edits(edits),
                });
            }
        }
    }
    out
}

/// The progress a server reports (`$/progress`): its token, a title, a
/// message, a percentage, and whether it is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    /// Which work.
    pub token: String,
    /// Its title (given at the start).
    pub title: Option<String>,
    /// What it is doing now.
    pub message: Option<String>,
    /// How far, from 0 to 100.
    pub percentage: Option<u32>,
    /// It ended.
    pub done: bool,
}

/// Reads `$/progress`.
pub fn progress(params: &Value) -> Option<Progress> {
    let token = match params.get("token")? {
        Value::String(s) => s.clone(),
        v => v.to_string(),
    };
    let value = params.get("value")?;
    Some(Progress {
        token,
        title: value
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_owned),
        message: value
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_owned),
        percentage: value
            .get("percentage")
            .and_then(Value::as_u64)
            .map(|p| p as u32),
        done: value.get("kind").and_then(Value::as_str) == Some("end"),
    })
}

// ── Markdown, simply ───────────────────────────────────────────────────

/// A piece of the help of a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// Code, in a language.
    Code(String),
    /// A paragraph, without the marks of Markdown.
    Text(String),
    /// A line between parts.
    Rule,
}

/// Markdown made simple enough to show: code blocks, paragraphs, rules.
pub fn markdown(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut code: Option<String> = None;
    let mut para = String::new();
    let flush = |para: &mut String, blocks: &mut Vec<Block>| {
        let p = para.trim();
        if !p.is_empty() {
            blocks.push(Block::Text(plain(p)));
        }
        para.clear();
    };
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            match code.take() {
                Some(c) => blocks.push(Block::Code(c.trim_end().to_owned())),
                None => {
                    flush(&mut para, &mut blocks);
                    code = Some(String::new());
                }
            }
            continue;
        }
        if let Some(c) = &mut code {
            c.push_str(line);
            c.push('\n');
            continue;
        }
        let t = line.trim();
        if t == "---" || t == "***" || t == "___" {
            flush(&mut para, &mut blocks);
            blocks.push(Block::Rule);
        } else if t.is_empty() {
            flush(&mut para, &mut blocks);
        } else {
            if !para.is_empty() {
                // A list item or a heading starts a new line, and so does
                // the line after a heading.
                let after_heading = para.lines().last().is_some_and(|l| l.starts_with('#'));
                if after_heading
                    || t.starts_with(['-', '*', '#'])
                    || t.starts_with(|c: char| c.is_ascii_digit())
                {
                    para.push('\n');
                } else {
                    para.push(' ');
                }
            }
            para.push_str(t);
        }
    }
    if let Some(c) = code {
        blocks.push(Block::Code(c.trim_end().to_owned()));
    }
    flush(&mut para, &mut blocks);
    blocks
}

/// The text of a paragraph without `**`, backquotes, `#` and links.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '*' | '_' if i + 1 < chars.len() && chars[i + 1] == c => i += 2,
            '`' => i += 1,
            '\\' if i + 1 < chars.len() && chars[i + 1].is_ascii_punctuation() => {
                out.push(chars[i + 1]);
                i += 2;
            }
            '[' => {
                // `[text](address)`: the text.
                let close = chars[i..].iter().position(|&x| x == ']').map(|p| p + i);
                match close {
                    Some(j) if j + 1 < chars.len() && chars[j + 1] == '(' => {
                        out.extend(&chars[i + 1..j]);
                        let end = chars[j..].iter().position(|&x| x == ')').map(|p| p + j);
                        i = end.map_or(chars.len(), |e| e + 1);
                    }
                    _ => {
                        out.push(c);
                        i += 1;
                    }
                }
            }
            '#' if out.is_empty() || out.ends_with('\n') => {
                while i < chars.len() && (chars[i] == '#' || chars[i] == ' ') {
                    i += 1;
                }
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_semantic_tokens() {
        let caps = capabilities(&json!({ "capabilities": { "semanticTokensProvider": {
            "legend": { "tokenTypes": ["variable", "parameter", "function"],
                        "tokenModifiers": ["declaration", "readonly", "mutable"] },
            "full": { "delta": true } } } }));
        let legend = caps.semantic_tokens.unwrap();
        assert_eq!(legend.types.len(), 3);
        assert!(!legend.range, "only the whole document");
        // Line 0: `fn` at 3 (declaration), `x` at 6 (parameter); line 2:
        // `y` at 4 (readonly, mutable variable).
        let v = json!({ "data": [0, 3, 2, 2, 1, 0, 3, 1, 1, 0, 2, 4, 1, 0, 6, 0, 2, 1, 9, 0] });
        let list = semantic_tokens(&v, &legend);
        assert_eq!(list.len(), 3, "an unknown kind is left out");
        assert_eq!((list[0].line, list[0].start, list[0].length), (0, 3, 2));
        assert_eq!(list[0].kind, "function");
        assert_eq!(list[0].modifiers, ["declaration"]);
        assert_eq!(
            (list[1].line, list[1].start, list[1].kind.as_str()),
            (0, 6, "parameter")
        );
        assert_eq!((list[2].line, list[2].start), (2, 4));
        assert_eq!(list[2].modifiers, ["readonly", "mutable"]);
        assert!(semantic_tokens(&Value::Null, &legend).is_empty());
        let none = capabilities(&json!({ "capabilities": { "semanticTokensProvider": {
            "legend": { "tokenTypes": ["variable"], "tokenModifiers": [] }, "range": true } } }));
        assert!(
            none.semantic_tokens.is_none(),
            "the whole document is needed"
        );
        let both = capabilities(&json!({ "capabilities": { "semanticTokensProvider": {
            "legend": { "tokenTypes": ["variable"], "tokenModifiers": [] },
            "full": true, "range": true } } }));
        assert!(both.semantic_tokens.unwrap().range);
    }

    #[test]
    fn reads_the_calls_of_a_function() {
        let item = json!({ "name": "add", "kind": 12, "uri": "file:///p/a.c",
            "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 2, "character": 1 } },
            "selectionRange": { "start": { "line": 0, "character": 4 }, "end": { "line": 0, "character": 7 } } });
        let (name, raw) = call_item(&json!([item.clone()])).unwrap();
        assert_eq!(name, "add");
        assert_eq!(calls(&raw)["item"]["name"], "add");
        assert!(call_item(&Value::Null).is_none());
        assert!(call_item(&json!([])).is_none());
        let pos = |l: u64, c: u64| json!({ "line": l, "character": c });
        let incoming = json!([{
            "from": { "name": "main", "uri": "file:///p/main.c",
                "range": { "start": pos(4, 0), "end": pos(9, 1) },
                "selectionRange": { "start": pos(4, 4), "end": pos(4, 8) } },
            "fromRanges": [ { "start": pos(5, 2), "end": pos(5, 5) }, { "start": pos(7, 9), "end": pos(7, 12) } ],
        }]);
        let list = call_list(&incoming, true);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "main");
        assert_eq!(
            list[1].place.range.start,
            Position {
                line: 7,
                character: 9
            }
        );
        assert_eq!(list[0].place.path, PathBuf::from("/p/main.c"));
        let outgoing =
            json!([{ "to": item, "fromRanges": [ { "start": pos(5, 2), "end": pos(5, 5) } ] }]);
        let list = call_list(&outgoing, false);
        assert_eq!(list.len(), 1);
        assert_eq!(
            list[0].place.range.start,
            Position {
                line: 0,
                character: 4
            }
        );
        assert_eq!(list[0].place.path, PathBuf::from("/p/a.c"));
        let caps = capabilities(&json!({ "capabilities": { "callHierarchyProvider": true } }));
        assert!(caps.call_hierarchy);
    }

    #[test]
    fn reads_the_supertypes_of_a_type() {
        let pos = |l: u64, c: u64| json!({ "line": l, "character": c });
        let list = type_list(&json!([
            { "name": "Shape", "kind": 11, "uri": "file:///p/shape.ts",
              "range": { "start": pos(0, 0), "end": pos(9, 1) },
              "selectionRange": { "start": pos(0, 17), "end": pos(0, 22) } },
            { "name": "broken" },
        ]));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Shape");
        assert_eq!(list[0].place.path, PathBuf::from("/p/shape.ts"));
        assert_eq!(
            list[0].place.range.start,
            Position {
                line: 0,
                character: 17
            }
        );
        assert!(type_list(&Value::Null).is_empty());
        let caps = capabilities(&json!({ "capabilities": { "typeHierarchyProvider": true } }));
        assert!(caps.type_hierarchy);
    }

    #[test]
    fn reads_the_places_of_a_symbol() {
        let v = json!([
            { "range": { "start": { "line": 4, "character": 2 }, "end": { "line": 4, "character": 7 } }, "kind": 2 },
            { "range": { "start": { "line": 1, "character": 8 }, "end": { "line": 1, "character": 13 } }, "kind": 3 },
            { "range": { "start": { "line": 6, "character": 0 }, "end": { "line": 6, "character": 5 } } },
            { "kind": 1 },
        ]);
        let list = document_highlights(&v);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].range.start.line, 1);
        assert!(list[0].write && !list[1].write && !list[2].write);
        assert!(document_highlights(&Value::Null).is_empty());
        let caps = capabilities(&json!({ "capabilities": { "documentHighlightProvider": true } }));
        assert!(caps.document_highlight);
    }

    #[test]
    fn asks_for_the_imports_and_a_range_formatted() {
        let r = Range {
            start: Position {
                line: 0,
                character: 0,
            },
            end: Position {
                line: 3,
                character: 2,
            },
        };
        let path = Path::new("/p/a.ts");
        let v = code_action_only(path, r, "source.organizeImports");
        assert_eq!(v["context"]["only"], json!(["source.organizeImports"]));
        assert_eq!(v["range"]["end"]["line"], 3);
        let v = range_formatting(path, r, 4, true);
        assert_eq!(v["options"]["tabSize"], 4);
        assert_eq!(v["options"]["insertSpaces"], true);
        assert_eq!(v["range"]["end"]["character"], 2);
    }

    #[test]
    fn reads_code_actions() {
        let v = json!([
            { "title": "Extract into variable", "kind": "refactor.extract", "data": { "id": 1 } },
            { "title": "Import `HashMap`", "kind": "quickfix", "isPreferred": true,
              "edit": { "changes": { "file:///a.rs": [] } } },
            { "title": "Inline", "kind": "refactor.inline", "disabled": { "reason": "no" } },
            { "title": "Run test", "command": "rust-analyzer.runSingle", "arguments": [1] },
            { "title": "Organize", "kind": "source", "command": { "title": "x", "command": "do" } },
        ]);
        let list = code_actions(&v);
        let titles: Vec<_> = list.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Import `HashMap`",
                "Extract into variable",
                "Run test",
                "Organize"
            ]
        );
        assert!(list[0].preferred && list[0].edit.is_some());
        assert_eq!(list[1].edit, None, "to resolve");
        assert_eq!(list[1].raw["data"]["id"], 1);
        assert_eq!(
            list[2].command,
            Some(("rust-analyzer.runSingle".into(), json!([1])))
        );
        assert_eq!(list[3].command, Some(("do".into(), Value::Null)));
        assert_eq!(list[3].kind, "source");
        // A resolved action comes alone.
        let one = code_actions(&json!({ "title": "x", "edit": { "changes": {} } }));
        assert_eq!(one.len(), 1);
        assert!(code_actions(&Value::Null).is_empty());
        assert_eq!(
            execute_command("do", &Value::Null),
            json!({ "command": "do" })
        );
    }

    #[test]
    fn symbols_of_a_tree_and_of_a_list() {
        let tree = json!([{
            "name": "Workbench", "kind": 23,
            "range": { "start": { "line": 3, "character": 0 }, "end": { "line": 9, "character": 1 } },
            "selectionRange": { "start": { "line": 3, "character": 11 }, "end": { "line": 3, "character": 20 } },
            "children": [{
                "name": "new", "kind": 6,
                "range": { "start": { "line": 5, "character": 4 }, "end": { "line": 8, "character": 5 } },
                "selectionRange": { "start": { "line": 5, "character": 11 }, "end": { "line": 5, "character": 14 } },
            }],
        }, {
            "name": "main", "kind": 12,
            "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 1, "character": 1 } },
            "selectionRange": { "start": { "line": 0, "character": 3 }, "end": { "line": 0, "character": 7 } },
        }]);
        let found = symbols(&tree);
        let names: Vec<_> = found.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            ["main", "Workbench", "new"],
            "in the order of the text"
        );
        assert_eq!(found[2].container, "Workbench");
        assert_eq!((found[1].span.start.line, found[1].span.end.line), (3, 9));
        assert_eq!(found[2].depth, 1);
        assert_eq!(
            found[2].at,
            Position {
                line: 5,
                character: 11
            }
        );

        let flat = json!([{
            "name": "b", "kind": 12, "containerName": "m",
            "location": { "uri": "file:///a.py", "range": { "start": { "line": 7, "character": 4 }, "end": { "line": 7, "character": 5 } } },
        }, {
            "name": "a", "kind": 13,
            "location": { "uri": "file:///a.py", "range": { "start": { "line": 1, "character": 0 }, "end": { "line": 1, "character": 1 } } },
        }, { "kind": 12 }]);
        let found = symbols(&flat);
        assert_eq!(found.len(), 2, "one without a name is left out");
        assert_eq!(found[0].name, "a");
        assert_eq!(found[1].container, "m");
        assert!(symbols(&Value::Null).is_empty());
    }

    use super::*;

    #[test]
    fn code_lenses_are_read_and_run() {
        let caps = capabilities(&json!({ "capabilities": {
            "codeLensProvider": { "resolveProvider": true },
            "executeCommandProvider": { "commands": ["gopls.test"] },
        } }));
        assert!(caps.code_lens && caps.code_lens_resolve);
        assert_eq!(caps.commands, ["gopls.test"]);
        let pos = |line: u32| json!({ "start": { "line": line, "character": 0 }, "end": { "line": line, "character": 4 } });
        let list = code_lenses(&json!([
            { "range": pos(9), "data": { "impls": 1 } },
            { "range": pos(2), "command": { "title": "▶︎ Run ", "command": "rust-analyzer.runSingle",
                "arguments": [{ "label": "test it", "kind": "cargo", "args": {
                    "cwd": "/home/nora/app",
                    "cargoArgs": ["test", "--package", "app", "--lib"],
                    "executableArgs": ["tests::it", "--exact", "--nocapture"],
                } }] } },
        ]));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].range.start.line, 2, "in the order of the text");
        let run = list[0].command.as_ref().unwrap();
        assert_eq!(run.title, "▶︎ Run");
        let (dir, line) = cargo_runnable(&run.arguments).unwrap();
        assert_eq!(dir, Some(PathBuf::from("/home/nora/app")));
        assert_eq!(
            line.join(" "),
            "cargo test --package app --lib -- tests::it --exact --nocapture"
        );
        assert!(list[1].command.is_none(), "to resolve");
        assert_eq!(list[1].raw["data"]["impls"], 1);
        let resolved = resolved_lens(&json!({ "range": pos(9), "command": {
            "title": "2 implementations", "command": "rust-analyzer.showReferences",
            "arguments": ["file:///a/x.rs", { "line": 9, "character": 0 }, [
                { "uri": "file:///a/x.rs", "range": pos(20) },
                { "uri": "file:///a/y.rs", "range": pos(3) },
            ]] } }))
        .unwrap();
        let shown = resolved.command.unwrap();
        let places = lens_locations(&shown.arguments);
        assert_eq!(places.len(), 2);
        assert_eq!(places[1].path, PathBuf::from("/a/y.rs"));
        assert!(cargo_runnable(&[json!({ "kind": "shell" })]).is_none());
    }

    #[test]
    fn a_server_is_told_the_python_of_the_project() {
        let asked = json!({ "items": [
            { "section": "python" }, { "section": "python.analysis" }, {},
        ] });
        let own = || Some(PathBuf::from("/home/nora/shop/.venv/bin/python"));
        assert_eq!(
            configuration(&asked, own),
            json!([{ "pythonPath": "/home/nora/shop/.venv/bin/python" }, null, null])
        );
        assert_eq!(configuration(&asked, || None), json!([null, null, null]));
        assert_eq!(configuration(&Value::Null, own), json!([]));
    }

    #[test]
    fn the_lenses_of_rythme_run_a_file_or_one_test() {
        // A path read from an address keeps its slashes, which Windows takes.
        let file = if cfg!(windows) {
            "C:/a/l.ry"
        } else {
            "/a/l.ry"
        };
        let at = json!(uri(Path::new(file)));
        let run = |command: &str, arguments: &[Value]| rythme_runnable(command, arguments);
        let words = |list: &[&str]| Some(list.iter().map(|w| (*w).to_owned()).collect());
        assert_eq!(
            run("rythme.runFile", std::slice::from_ref(&at)),
            words(&["rythme", file])
        );
        assert_eq!(
            run("rythme.testFile", std::slice::from_ref(&at)),
            words(&["rythme", "test", file])
        );
        assert_eq!(
            run("rythme.runTest", &[at.clone(), json!("it's $HOME")]),
            words(&["rythme", "test", file, "--filter", "it's $HOME"])
        );
        // Ctrl+C then Enter in a name: it is not typed in the terminal.
        assert_eq!(
            run("rythme.runTest", &[at.clone(), json!("a\u{3}\rrm")]),
            words(&["rythme", "test", file])
        );
        assert_eq!(run("rythme.other", &[at]), None);
        assert_eq!(run("rythme.runFile", &[]), None);
        assert!(CLIENT_COMMANDS.contains(&"rythme.runTest"));
    }

    #[test]
    fn file_filters_say_which_renames_a_server_hears_of() {
        let caps = capabilities(
            &json!({ "capabilities": { "workspace": { "fileOperations": {
            "willRename": { "filters": [
                { "scheme": "file", "pattern": { "glob": "**/*.{ts,tsx,js}", "matches": "file" } },
                { "scheme": "file", "pattern": { "glob": "**", "matches": "folder" } },
                { "scheme": "untitled", "pattern": { "glob": "**" } },
            ] },
            "didRename": { "filters": [
                { "pattern": { "glob": "**/SRC/[a-c]?.RS", "options": { "ignoreCase": true } } },
            ] },
        } } } }),
        );
        assert_eq!(caps.will_rename.len(), 2, "only the files of the disk");
        let will = |p: &str, folder| filters_match(&caps.will_rename, Path::new(p), folder);
        assert!(will("/home/nora/app/src/util.ts", false));
        assert!(will("/home/nora/app/src/view.tsx", false));
        assert!(will("C:\\nora\\app\\main.js", false));
        assert!(!will("/home/nora/app/src/util.py", false));
        assert!(will("/home/nora/app/src", true), "any folder");
        assert!(!will("/home/nora/app/README.md", false));
        let did = |p: &str| filters_match(&caps.did_rename, Path::new(p), false);
        assert!(did("/x/src/ab.rs"));
        assert!(did("/x/Src/Cz.RS"));
        assert!(!did("/x/src/db.rs"), "d is not in [a-c]");
        assert!(!did("/x/src/a/b.rs"), "? is one character, not a folder");
        assert!(!glob_match(
            &['*', '.', 'r', 's'],
            &"a/b.rs".chars().collect::<Vec<_>>()
        ));
        assert_eq!(expand("a{b,c{d,e}}f"), ["abf", "acdf", "acef"]);
        assert_eq!(
            rename_files(&[(PathBuf::from("/a/x.ts"), PathBuf::from("/a/y.ts"))]),
            json!({ "files": [{ "oldUri": "file:///a/x.ts", "newUri": "file:///a/y.ts" }] })
        );
    }

    #[test]
    fn how_a_server_hears_of_changes() {
        let sync = |c: Value| capabilities(&json!({ "capabilities": c })).sync;
        assert_eq!(sync(json!({ "textDocumentSync": 2 })), Sync::Incremental);
        assert_eq!(
            sync(json!({ "textDocumentSync": { "change": 2, "save": true } })),
            Sync::Incremental
        );
        assert_eq!(sync(json!({ "textDocumentSync": 1 })), Sync::Full);
        assert_eq!(sync(json!({ "textDocumentSync": 0 })), Sync::None);
        assert_eq!(sync(json!({})), Sync::Full);
        let range = Range {
            start: Position {
                line: 1,
                character: 2,
            },
            end: Position {
                line: 1,
                character: 4,
            },
        };
        let v = did_change_range(Path::new("/nora/a.rs"), 3, range, "é");
        assert_eq!(v["contentChanges"][0]["range"]["end"]["character"], 4);
        assert_eq!(v["contentChanges"][0]["text"], "é");
        assert_eq!(v["textDocument"]["version"], 3);
    }

    #[test]
    fn columns() {
        let line = "a😀b\n";
        assert_eq!(Encoding::Utf16.to_server(line, 2), 3);
        assert_eq!(Encoding::Utf8.to_server(line, 2), 5);
        assert_eq!(Encoding::Utf16.from_server(line, 3), 2);
        assert_eq!(Encoding::Utf16.from_server(line, 99), 3, "not past the end");
        assert_eq!(Encoding::Utf32.from_server(line, 1), 1);
    }

    #[test]
    fn addresses() {
        assert_eq!(uri(Path::new(r"\\?\C:\x\a b.rs")), "file:///C:/x/a%20b.rs");
        assert_eq!(uri(Path::new(r"\\?\UNC\srv\x\y.rs")), "file://srv/x/y.rs");
        // Too long for programs without the mark: an address never has it.
        let long = "a".repeat(300);
        let marked = format!(r"\\?\C:\{long}\y.rs");
        assert_eq!(uri(Path::new(&marked)), format!("file:///C:/{long}/y.rs"));
        let p = Path::new("/home/me/a b/é.rs");
        let u = uri(p);
        assert_eq!(u, "file:///home/me/a%20b/%C3%A9.rs");
        assert_eq!(path(&u).unwrap(), p);
        assert_eq!(
            path("file:///C:/x/y.rs").unwrap(),
            PathBuf::from("C:/x/y.rs")
        );
    }

    #[test]
    fn snippets() {
        assert_eq!(
            expand_snippet("println!(${1:x})$0"),
            ("println!(x)".into(), 9..10)
        );
        assert_eq!(expand_snippet("foo($1, $2)"), ("foo(, )".into(), 4..4));
        assert_eq!(expand_snippet("a$0b"), ("ab".into(), 1..1));
        assert_eq!(expand_snippet("${1|one,two|}!"), ("one!".into(), 0..3));
        assert_eq!(expand_snippet("x \\$y"), ("x $y".into(), 4..4));
        assert_eq!(
            expand_snippet("if ${1:cond} {\n\t$0\n}"),
            ("if cond {\n\t\n}".into(), 3..7)
        );
        assert_eq!(
            expand_snippet("total(${1:prix}, ${2:remise})$0"),
            ("total(prix, remise)".into(), 6..10)
        );
        assert_eq!(expand_snippet("f(${1:a${2:b}})"), ("f(ab)".into(), 2..4));
    }

    #[test]
    fn answers() {
        let items = completions(&json!({ "isIncomplete": false, "items": [
            { "label": "len", "kind": 2, "detail": "fn(&self) -> usize",
              "textEdit": { "range": { "start": {"line":0,"character":2},
                                       "end": {"line":0,"character":4} },
                            "newText": "len()" },
              "documentation": { "kind": "markdown", "value": "The length." } },
            { "label": "push", "insertText": "push(${1:x})", "insertTextFormat": 2 }
        ]}));
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].edit.as_ref().unwrap().text, "len()");
        assert_eq!(items[0].documentation.as_deref(), Some("The length."));
        assert!(items[1].snippet);
        assert_eq!(kind_name(items[0].kind), "method");

        let (file, list) = diagnostics(&json!({ "uri": "file:///a.rs", "diagnostics": [
            { "range": { "start": {"line":1,"character":0}, "end": {"line":1,"character":3} },
              "severity": 2, "message": "unused", "source": "rustc", "code": "W1" }
        ]}))
        .unwrap();
        assert_eq!(file, PathBuf::from("/a.rs"));
        assert_eq!(list[0].severity, Severity::Warning);
        assert_eq!(list[0].code.as_deref(), Some("W1"));

        let h = hover(
            &json!({ "contents": { "kind": "markdown", "value": "```rust\nfn x()\n```\nDoes *x*." } }),
        );
        assert!(h.unwrap().starts_with("```rust"));
        let l = locations(&json!([{ "targetUri": "file:///b.rs",
            "targetRange": { "start": {"line":3,"character":0}, "end": {"line":5,"character":1} },
            "targetSelectionRange": { "start": {"line":3,"character":3}, "end": {"line":3,"character":4} } }]));
        assert_eq!(l[0].range.start.character, 3);
        let e = workspace_edit(&json!({ "documentChanges": [
            { "textDocument": { "uri": "file:///c.rs", "version": 1 },
              "edits": [{ "range": { "start": {"line":0,"character":0}, "end": {"line":0,"character":1} }, "newText": "y" }] }
        ]}));
        assert_eq!(e[0].path, PathBuf::from("/c.rs"));
        assert_eq!(e[0].version, Some(1));
        assert_eq!(e[0].edits[0].text, "y");
        let (label, param, _) = signature(&json!({ "signatures": [
            { "label": "fn add(a: i32, b: i32)", "parameters": [{ "label": "a: i32" }, { "label": [15, 21] }] }
        ], "activeParameter": 1 })).unwrap();
        assert_eq!(&label[param.unwrap()], "b: i32");
    }

    #[test]
    fn markdown_made_simple() {
        let b = markdown(
            "```rust\nfn x() -> u8\n```\n---\nReturns **one** [byte](http://x).\n\n# Panics\nNever.",
        );
        assert_eq!(b[0], Block::Code("fn x() -> u8".into()));
        assert_eq!(b[1], Block::Rule);
        assert_eq!(b[2], Block::Text("Returns one byte.".into()));
        assert_eq!(b[3], Block::Text("Panics\nNever.".into()));
    }

    #[test]
    fn inlay_hints_are_read_in_order() {
        let v = json!([
            { "position": { "line": 2, "character": 9 }, "label": [{ "value": "count" }, { "value": ":" }], "kind": 2, "paddingRight": true },
            { "position": { "line": 0, "character": 5 }, "label": ": Vec<i32>", "kind": 1 },
            { "position": { "line": 1, "character": 0 }, "label": "  " },
        ]);
        let list = inlay_hint_list(&v);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].label, ": Vec<i32>");
        assert_eq!(
            list[0].position,
            Position {
                line: 0,
                character: 5
            }
        );
        assert_eq!(list[1].label, "count:");
        assert!(list[1].padding_right && !list[1].padding_left);
        assert!(inlay_hint_list(&Value::Null).is_empty());
        let caps = capabilities(
            &json!({ "capabilities": { "inlayHintProvider": { "resolveProvider": false } } }),
        );
        assert!(caps.inlay_hints);
    }

    #[test]
    fn project_symbols_with_or_without_a_range() {
        let v = json!([
            { "name": "Basket", "kind": 5, "containerName": "shop", "location": { "uri": "file:///p/shop.py", "range": { "start": { "line": 3, "character": 6 }, "end": { "line": 3, "character": 12 } } } },
            { "name": "total", "kind": 12, "location": { "uri": "file:///p/shop.py" } },
            { "name": "broken" },
        ]);
        let list = project_symbols(&v);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].container, "shop");
        assert_eq!(
            list[0].at,
            Position {
                line: 3,
                character: 6
            }
        );
        assert_eq!(list[1].at, Position::default());
        assert_eq!(list[1].path, PathBuf::from("/p/shop.py"));
    }
}
