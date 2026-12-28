//! What the model asks for: one action a reply, as a JSON object, in a
//! fenced block or bare in the text, forgiving of what models get wrong
//! (a line break in a string, a comma before a brace, the content of a file
//! in a block of its own, another name for a tool).

use serde_json::{Map, Value};

/// An action the model asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    /// The tool, under its own name.
    pub tool: String,
    /// What goes with it.
    pub args: Map<String, Value>,
}

impl Call {
    /// A text argument, if given.
    pub fn text(&self, name: &str) -> Option<&str> {
        self.args.get(name).and_then(Value::as_str)
    }

    /// A number argument, if given (as a number or as text).
    pub fn number(&self, name: &str) -> Option<usize> {
        match self.args.get(name)? {
            Value::Number(n) => n.as_u64().map(|n| n as usize),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        }
    }

    /// A yes or no argument, false if not given.
    pub fn flag(&self, name: &str) -> bool {
        match self.args.get(name) {
            Some(Value::Bool(b)) => *b,
            Some(Value::String(s)) => s == "true",
            _ => false,
        }
    }
}

/// The tools, and the other names models give them.
const NAMES: &[(&str, &[&str])] = &[
    (
        "list_files",
        &["list", "ls", "list_dir", "list_directory", "tree"],
    ),
    ("read_file", &["read", "open", "cat", "view", "open_file"]),
    (
        "search",
        &["grep", "search_code", "find", "search_files", "rg"],
    ),
    (
        "symbols",
        &[
            "list_symbols",
            "find_symbol",
            "find_symbols",
            "search_symbols",
            "workspace_symbols",
            "document_symbols",
            "outline",
        ],
    ),
    (
        "definition",
        &[
            "go_to_definition",
            "goto_definition",
            "find_definition",
            "get_definition",
        ],
    ),
    (
        "references",
        &["find_references", "get_references", "find_usages", "usages"],
    ),
    (
        "uses",
        &[
            "used_by",
            "callers",
            "find_callers",
            "call_hierarchy",
            "impact",
            "tests_of",
        ],
    ),
    ("hotspots", &["hot_spots", "get_hotspots", "churn"]),
    (
        "experts",
        &["who_knows", "owners", "code_owners", "knowledge", "authors"],
    ),
    (
        "graph",
        &["imports", "import_graph", "project_graph", "dependents"],
    ),
    ("tests", &["test_results", "flaky_tests", "test_radar"]),
    (
        "dependencies",
        &["deps", "packages", "list_dependencies", "vulnerabilities"],
    ),
    (
        "history",
        &["git_log", "commits", "file_history", "blame_log"],
    ),
    (
        "alerts",
        &[
            "scan",
            "security_scan",
            "security",
            "findings",
            "weaknesses",
        ],
    ),
    (
        "changes",
        &["diff", "git_diff", "changed_files", "review_changes"],
    ),
    (
        "semantic_search",
        &[
            "semantic",
            "search_semantic",
            "codebase_search",
            "semantic_code_search",
        ],
    ),
    (
        "edit_file",
        &["edit", "replace", "str_replace", "modify", "patch"],
    ),
    (
        "write_file",
        &["write", "create", "create_file", "save", "new_file"],
    ),
    ("delete_file", &["delete", "remove", "rm", "remove_file"]),
    (
        "run_tests",
        &[
            "test",
            "tests_run",
            "run_test",
            "test_file",
            "prove",
            "check_tests",
        ],
    ),
    (
        "run",
        &[
            "run_command",
            "shell",
            "bash",
            "exec",
            "execute",
            "command",
            "terminal",
        ],
    ),
    (
        "measure",
        &["benchmark", "bench", "time", "time_command", "profile"],
    ),
    (
        "server_tool",
        &[
            "mcp",
            "mcp_tool",
            "use_mcp_tool",
            "call_mcp_tool",
            "call_tool",
        ],
    ),
    (
        "finish",
        &["done", "final", "answer", "complete", "end", "stop"],
    ),
];

/// The name of a tool, as the agent knows it.
fn tool_name(name: &str) -> Option<&'static str> {
    let name = name.trim().to_ascii_lowercase().replace(['-', ' '], "_");
    NAMES
        .iter()
        .find(|(tool, others)| *tool == name || others.contains(&name.as_str()))
        .map(|(tool, _)| *tool)
}

/// A fenced block of a reply.
#[derive(Debug)]
struct Block<'a> {
    info: &'a str,
    body: String,
    /// Where the block starts and ends in the reply, in bytes.
    span: (usize, usize),
}

/// The fenced blocks of a reply. A block left open runs to the end.
fn blocks(reply: &str) -> Vec<Block<'_>> {
    let mut out = Vec::new();
    let mut open: Option<(&str, &str, usize, Vec<&str>)> = None;
    let mut at = 0;
    for line in reply.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let trimmed = line.trim();
        match &mut open {
            None => {
                for fence in ["```", "~~~"] {
                    if let Some(info) = trimmed.strip_prefix(fence) {
                        let info = info.trim_start_matches(&fence[..1]).trim();
                        open = Some((fence, info, start, Vec::new()));
                        break;
                    }
                }
            }
            Some((fence, info, from, lines)) => {
                if trimmed.starts_with(*fence) && trimmed.trim_start_matches(&fence[..1]).is_empty()
                {
                    out.push(Block {
                        info,
                        body: lines.concat(),
                        span: (*from, at),
                    });
                    open = None;
                } else {
                    lines.push(line);
                }
            }
        }
    }
    if let Some((_, info, from, lines)) = open {
        out.push(Block {
            info,
            body: lines.concat(),
            span: (from, reply.len()),
        });
    }
    out
}

/// JSON as models write it, made right: line breaks and tabs inside strings
/// escaped, commas before a closing brace taken out, braces left open
/// closed.
fn repair(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    let mut depth: Vec<char> = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if in_string {
            match c {
                _ if escaped => {
                    escaped = false;
                    out.push(c);
                }
                '\\' => {
                    escaped = true;
                    out.push(c);
                }
                '"' => {
                    in_string = false;
                    out.push(c);
                }
                '\n' => out.push_str("\\n"),
                '\r' => {}
                '\t' => out.push_str("\\t"),
                _ => out.push(c),
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' => depth.push('}'),
            '[' => depth.push(']'),
            '}' | ']' => {
                depth.pop();
            }
            ',' => {
                let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
                if matches!(next, Some('}' | ']')) {
                    continue;
                }
            }
            _ => {}
        }
        out.push(c);
    }
    if in_string {
        out.push('"');
    }
    while let Some(close) = depth.pop() {
        out.push(close);
    }
    out
}

/// The first JSON object at the start of a text, read as it is or made
/// right, and how many bytes of the text it took.
fn object_at(text: &str) -> Option<(Map<String, Value>, usize)> {
    let mut stream = serde_json::Deserializer::from_str(text).into_iter::<Value>();
    if let Some(Ok(Value::Object(map))) = stream.next() {
        return Some((map, stream.byte_offset()));
    }
    // Made right: up to the last closing brace, or to the end.
    let end = text.rfind('}').map_or(text.len(), |i| i + 1);
    let fixed = repair(&text[..end]);
    let mut stream = serde_json::Deserializer::from_str(&fixed).into_iter::<Value>();
    match stream.next() {
        Some(Ok(Value::Object(map))) => Some((map, end)),
        _ => None,
    }
}

/// The action an object asks for, if it names a tool.
fn call_of(mut map: Map<String, Value>) -> Option<Call> {
    let (key, name) = ["tool", "action", "name", "function"]
        .iter()
        .find_map(|k| {
            map.get(*k)
                .and_then(Value::as_str)
                .map(|v| (*k, v.to_owned()))
        })?;
    let tool = tool_name(&name)?;
    map.remove(key);
    // The tool of a server has its own name, and its arguments stay as they
    // are: they are for it, whatever their names.
    if tool == "server_tool" {
        for name in ["server_name", "mcp_server"] {
            if let Some(server) = map.remove(name) {
                map.entry("server").or_insert(server);
            }
        }
        if let Some(name) = map.remove("tool_name") {
            map.entry("name").or_insert(name);
        }
        for name in ["args", "parameters", "input", "params"] {
            if let Some(given) = map.remove(name) {
                map.entry("arguments").or_insert(given);
            }
        }
        return Some(Call {
            tool: tool.to_owned(),
            args: map,
        });
    }
    // The tool named twice; but "name" may also be an argument, as the
    // symbol of definition.
    for k in ["tool", "action", "name", "function"] {
        if map
            .get(k)
            .and_then(Value::as_str)
            .and_then(tool_name)
            .is_some_and(|t| t == tool)
        {
            map.remove(k);
        }
    }
    // The arguments: under "args" (or a like name), or beside the tool.
    let mut args = Map::new();
    for k in ["args", "arguments", "parameters", "input", "params"] {
        if let Some(Value::Object(inner)) = map.remove(k) {
            args.extend(inner);
        }
    }
    args.extend(map);
    // Other names of the arguments.
    let aliases: &[(&str, &[&str])] = match tool {
        "write_file" => &[("content", &["contents", "text", "code", "body"])],
        "edit_file" => &[
            ("old", &["old_text", "old_string", "search", "find", "from"]),
            (
                "new",
                &["new_text", "new_string", "replace", "replacement", "to"],
            ),
        ],
        "run" | "run_tests" | "measure" => &[("command", &["cmd", "script"])],
        "search" => &[("query", &["pattern", "text", "q", "regex_pattern"])],
        "symbols" => &[("query", &["name", "symbol", "pattern", "q", "text"])],
        "semantic_search" => &[("query", &["question", "text", "q", "search"])],
        "definition" | "references" | "uses" => &[(
            "symbol",
            &["name", "identifier", "query", "word", "text", "q"],
        )],
        "finish" => &[("summary", &["message", "result", "answer", "text"])],
        "read_file" => &[
            ("start", &["start_line", "from_line", "line", "offset"]),
            ("end", &["end_line", "to_line"]),
        ],
        _ => &[],
    };
    let path: (&str, &[&str]) = (
        "path",
        &[
            "file",
            "file_path",
            "filename",
            "dir",
            "directory",
            "folder",
        ],
    );
    for (name, others) in aliases.iter().chain(std::iter::once(&path)) {
        if !args.contains_key(*name)
            && let Some(other) = others.iter().find(|o| args.contains_key(**o))
            && let Some(value) = args.remove(*other)
        {
            args.insert((*name).to_owned(), value);
        }
    }
    Some(Call {
        tool: tool.to_owned(),
        args,
    })
}

/// The action of a reply, if it asks for one.
pub fn parse(reply: &str) -> Option<Call> {
    locate(reply).map(|(call, _)| call)
}

/// The action of a reply, and where it is in it, in bytes: from its start
/// to the end of the last block it took (what follows is not the model's
/// to say: it would only guess what the action gives).
pub fn locate(reply: &str) -> Option<(Call, std::ops::Range<usize>)> {
    let blocks = blocks(reply);
    // In a block first: of JSON, or of nothing named that holds an object.
    let found = blocks.iter().enumerate().find_map(|(i, b)| {
        let body = b.body.trim_start();
        let json = matches!(
            b.info.to_ascii_lowercase().as_str(),
            "json" | "jsonc" | "json5" | ""
        );
        if !json || !body.starts_with('{') {
            return None;
        }
        let (map, _) = object_at(body)?;
        call_of(map).map(|c| (c, Some(i), b.span.0, b.span.1))
    });
    // Else bare in the text.
    let found = found.or_else(|| {
        let mut from = 0;
        while let Some(i) = reply[from..].find('{') {
            let at = from + i;
            let inside = blocks.iter().any(|b| at >= b.span.0 && at < b.span.1);
            if !inside
                && let Some((map, len)) = object_at(&reply[at..])
                && let Some(call) = call_of(map)
            {
                return Some((call, None, at, at + len));
            }
            from = at + 1;
        }
        None
    });
    let (mut call, index, start, end) = found?;
    let mut last = end;
    // The content of a file, the old and new text of an edit, in the blocks
    // that follow.
    let after: Vec<&Block> = blocks
        .iter()
        .enumerate()
        .filter(|(i, b)| Some(*i) != index && b.span.0 >= end)
        .map(|(_, b)| b)
        .collect();
    match call.tool.as_str() {
        "write_file" if call.text("content").is_none() => {
            if let Some(b) = after.first() {
                call.args
                    .insert("content".into(), Value::String(b.body.clone()));
                last = b.span.1;
            }
        }
        "edit_file" if call.text("old").is_none() && after.len() >= 2 => {
            call.args
                .insert("old".into(), Value::String(trim_last(&after[0].body)));
            call.args
                .insert("new".into(), Value::String(trim_last(&after[1].body)));
            last = after[1].span.1;
        }
        "edit_file" if call.text("new").is_none() && !after.is_empty() => {
            call.args
                .insert("new".into(), Value::String(trim_last(&after[0].body)));
            last = after[0].span.1;
        }
        _ => {}
    }
    // A fence closed on the line of the action goes with it.
    let rest = &reply[last..];
    let closing = rest.trim_start_matches([' ', '\t', '\r', '\n']);
    if let Some(after) = closing.strip_prefix("```") {
        last = reply.len() - after.len();
    }
    Some((call, start..last))
}

/// A block without the line break that ends it.
fn trim_last(body: &str) -> String {
    body.strip_suffix('\n').unwrap_or(body).to_owned()
}

/// The words of a reply, without its blocks nor its bare action.
pub fn words(reply: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    for b in blocks(reply) {
        out.push_str(&reply[at..b.span.0]);
        at = b.span.1;
    }
    out.push_str(&reply[at..]);
    // A bare action is left out too, and a fence left open before it.
    if let Some(i) = out.find("{\"tool\"").or_else(|| out.find("{ \"tool\"")) {
        out.truncate(i);
    }
    let mut text = out.trim_end();
    for fence in ["```json", "```JSON", "```"] {
        if let Some(t) = text.strip_suffix(fence) {
            text = t.trim_end();
        }
    }
    text.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_action_in_a_block() {
        let reply = "I read the file.\n```json\n{\"tool\": \"read_file\", \"path\": \"src/main.rs\", \"start\": 3}\n```\n";
        let call = parse(reply).unwrap();
        assert_eq!(call.tool, "read_file");
        assert_eq!(call.text("path"), Some("src/main.rs"));
        assert_eq!(call.number("start"), Some(3));
        assert_eq!(words(reply), "I read the file.");
    }

    #[test]
    fn an_action_as_models_write_it() {
        // Bare, its arguments apart, another name for the tool, a comma
        // before the brace.
        let call = parse("Let me look. {\"action\": \"grep\", \"args\": {\"pattern\": \"fn x\",}}")
            .unwrap();
        assert_eq!(call.tool, "search");
        assert_eq!(call.text("query"), Some("fn x"));
        // A line break in a string.
        let call = parse(
            "```json\n{\"tool\":\"write_file\",\"path\":\"a.txt\",\"content\":\"one\ntwo\"}\n```",
        )
        .unwrap();
        assert_eq!(call.text("content"), Some("one\ntwo"));
        // A brace left open.
        let call = parse("```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"\n```").unwrap();
        assert_eq!(call.text("summary"), Some("Done."));
        assert!(parse("Nothing to do here.").is_none());
        // A fence opened on the line of the words, and what the model
        // guessed after the action, left out.
        let reply = "I run the tests.```json\n{\"tool\":\"run\",\"command\":\"cargo test\"}\n```\nAll tests pass.";
        let (call, at) = locate(reply).unwrap();
        assert_eq!(call.text("command"), Some("cargo test"));
        assert_eq!(words(&reply[..at.start]), "I run the tests.");
        assert!(reply[..at.end].ends_with("```"));
        assert!(!reply[..at.end].contains("All tests pass"));
        assert!(parse("```rust\nfn main() { }\n```").is_none());
    }

    #[test]
    fn the_symbol_tools_as_models_write_them() {
        // "name" is the symbol here, not the tool.
        let call = parse("{\"tool\":\"definition\",\"name\":\"Parser\"}").unwrap();
        assert_eq!(call.tool, "definition");
        assert_eq!(call.text("symbol"), Some("Parser"));
        let call = parse("{\"name\":\"go_to_definition\",\"identifier\":\"parse\"}").unwrap();
        assert_eq!(call.tool, "definition");
        assert_eq!(call.text("symbol"), Some("parse"));
        // The tool named twice.
        let call =
            parse("{\"tool\":\"find_references\",\"action\":\"references\",\"query\":\"Cart\",\"file\":\"src\"}")
                .unwrap();
        assert_eq!(call.tool, "references");
        assert_eq!(call.text("symbol"), Some("Cart"));
        assert_eq!(call.text("path"), Some("src"));
        assert!(call.args.get("action").is_none());
        let call = parse("{\"tool\":\"workspace_symbols\",\"name\":\"tot\"}").unwrap();
        assert_eq!(call.tool, "symbols");
        assert_eq!(call.text("query"), Some("tot"));
    }

    #[test]
    fn the_content_of_a_file_in_its_own_block() {
        let reply = "Writing it.\n```json\n{\"tool\":\"write_file\",\"path\":\"src/lib.rs\"}\n```\n```rust\npub fn x() {\n    let y = \"{}\";\n}\n```\n";
        let call = parse(reply).unwrap();
        assert_eq!(
            call.text("content"),
            Some("pub fn x() {\n    let y = \"{}\";\n}\n")
        );
        let reply = "```json\n{\"tool\":\"edit_file\",\"path\":\"a.rs\"}\n```\n```\nold line\n```\n```\nnew line\n```";
        let call = parse(reply).unwrap();
        assert_eq!(call.text("old"), Some("old line"));
        assert_eq!(call.text("new"), Some("new line"));
    }

    #[test]
    fn the_tools_of_the_project_have_their_usual_names() {
        let call = parse("```json\n{\"tool\":\"who_knows\",\"file\":\"src/a.rs\"}\n```").unwrap();
        assert_eq!(call.tool, "experts");
        assert_eq!(call.text("path"), Some("src/a.rs"));
        let call = parse("```json\n{\"tool\":\"git_log\"}\n```").unwrap();
        assert_eq!(call.tool, "history");
    }
}
