//! A language server that misbehaves, for the tests: the test program
//! runs itself as this server (see `serve`).
//!
//! It is the server when it runs with `--fake-lsp`, or under the name
//! `fake-lsp`. The scenario comes as the argument after `--fake-lsp`, or
//! else from the file `fake-lsp.txt` in the folder it runs in. Every start adds a line
//! to `fake-lsp-starts.txt` there.

#![allow(dead_code)]

use serde_json::{Value, json};
use std::io::{BufReader, Write};

/// The argument that makes the test program a server.
pub const ARG: &str = "--fake-lsp";

/// Runs as a server when asked to, and then exits; otherwise returns.
pub fn serve_if_asked() {
    let args: Vec<String> = std::env::args().collect();
    // A copy of the test program named `fake-lsp` is the server too.
    let named = std::path::Path::new(&args[0])
        .file_stem()
        .is_some_and(|n| n == "fake-lsp");
    let at = args.iter().position(|a| a == ARG);
    if at.is_none() && !named {
        return;
    }
    let scenario = match at.and_then(|i| args.get(i + 1)) {
        Some(s) => s.clone(),
        None => std::fs::read_to_string("fake-lsp.txt")
            .unwrap_or_default()
            .trim()
            .to_owned(),
    };
    // The program rustup puts for a server its version of Rust lacks, until
    // the component is added.
    if scenario == "no-component" && !std::path::Path::new("fake-lsp-added.txt").exists() {
        note_start(&scenario);
        eprintln!("error: Unknown binary 'rust-analyzer' in official toolchain '1.99.0-nora'.");
        std::process::exit(1);
    }
    // rustup, for a version of Rust that is not there: it brings it at once,
    // unless it is told not to.
    if scenario == "no-version" {
        note_start(&scenario);
        if std::env::var("RUSTUP_AUTO_INSTALL").is_ok_and(|said| said == "0") {
            eprintln!("error: toolchain '1.99.0-nora' is not installed");
            eprintln!("help: run `rustup toolchain install` to install it");
        } else {
            eprintln!("info: downloading 3 components");
        }
        std::process::exit(1);
    }
    if args.iter().any(|a| a == "--version") {
        std::process::exit(0);
    }
    note_start(&scenario);
    serve(&scenario);
    std::process::exit(0);
}

/// Adds a line for a start.
fn note_start(scenario: &str) {
    let mut starts = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("fake-lsp-starts.txt")
        .expect("the folder can be written");
    let _ = writeln!(starts, "{scenario}");
}

fn send(out: &mut impl Write, message: &Value) {
    let body = message.to_string();
    let _ = write!(out, "Content-Length: {}\r\n\r\n{body}", body.len());
    let _ = out.flush();
}

fn send_raw(out: &mut impl Write, bytes: &[u8]) {
    let _ = out.write_all(bytes);
    let _ = out.flush();
}

fn crash(why: &str) -> ! {
    eprintln!("error: {why}");
    std::process::exit(101);
}

fn diagnostic(uri: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "textDocument/publishDiagnostics",
        "params": {
            "uri": uri,
            "diagnostics": [{
                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 2 } },
                "severity": 1,
                "message": "fake problem",
            }],
        },
    })
}

/// Answers as the scenario says:
///
/// - `ok`: answers everything with `null`;
/// - `hang-init`: never answers, not even `initialize`;
/// - `hang`: answers `initialize`, then nothing;
/// - `behind`: keeps the answer to its first help on hover until the second
///   is asked, and gives it just before the answer to that one;
/// - `invalid-json`: answers each request with a body that is not JSON;
/// - `huge-length`: answers a request with a length of 100 GB;
/// - `huge-header`: answers a request with a header line of 64 MB;
/// - `crash`: answers `initialize`, then stops on the first request;
/// - `crash-on-change`: a problem for each file opened, and stops when a
///   file changes;
/// - `mirror`: takes changes of ranges, keeps its own copy of each document
///   and writes the last one changed to `fake-lsp-mirror.txt`, with the
///   number of changes received and the bytes of their texts in
///   `fake-lsp-changes.txt` (`changes bytes`);
/// - `mirror-full`: the same, taking only whole texts;
/// - `colors`: offers the colors of the names (for a whole document and for
///   some lines), the inlay hints and help on hover (it has none to give),
///   writes each question to
///   `fake-lsp-asked.txt` (`method first-line last-line`), and answers with
///   one name and one hint on the first line asked;
/// - `slow`: takes a second and a half to start, finds the places of a
///   symbol (the first two characters of the first line), finds the symbol
///   `Basket` of the project only the third time it is asked (it is still
///   reading the project before), and offers after half a second an action
///   that adds `// fixed` above the first line;
/// - `lens`: offers one code lens on the first line, resolved only the
///   second time it is asked: the first time it answers `content
///   modified`, as a server still reading the project does;
/// - `lens-busy`: the same with three lenses, refused seven times;
/// - `knows-more`: has no lens, colour nor hint the first time, and says that
///   it knows more once the three were asked; the second time it answers
///   `content modified`; the third time, one of each on the first line;
/// - `preparing`: says it is reading the project once a file is open, and
///   lists the symbols of the file (`nora`, the whole of it) only the third
///   time it is asked: the first time it answers `content modified`, the
///   second time it knows none, and then says it has read the project;
/// - `no-component`: says that the version of Rust has no such server, as
///   rustup does, until `fake-lsp-added.txt` is there;
/// - `rename`: renames a name everywhere in the `.rs` files of the folder
///   it runs in, those open as the editor has them (whole texts), the
///   others as they are on the disk;
/// - `held`: the same, and it waits for the file `fake-lsp-go.txt`, which it
///   takes away, before each answer: the new name, the changes for a file
///   renamed, the formatting (a first line `// formatted`), what sorts the
///   imports and the changes of the action `Mark as fixed` (a first line
///   `// fixed`), both with a command that it notes in `fake-lsp-ran.txt`;
/// - `held-changed`: the same, but in place of each of these answers it says
///   that the text changed;
/// - `held-nothing`: the same, and it answers nothing instead, as some
///   servers do when the text changed;
/// - `apply-old`: once a file has changed, asks for a first line `// served`
///   for the text before, and adds the answer to `fake-lsp-applied.txt`;
/// - `apply-twice`: once a file is open, asks for `// one` above it then, as
///   soon as it has the answer, for `// two`, each for the last text it was
///   given; the answers go there too;
/// - `apply`: once a file is open, asks for `// served` above the first line
///   of each other file of its folder, and writes the answer to
///   `fake-lsp-applied.txt`.
///
/// Whatever the scenario, the files said to have changed on the disk are
/// added to `fake-lsp-watched.txt` (`type name`, a line for each notification
/// before them: `told`).
pub fn serve(scenario: &str) {
    let mut input = BufReader::new(std::io::stdin());
    let mut out = std::io::stdout();
    let mut documents = std::collections::HashMap::<String, String>::new();
    let mut changes = (0usize, 0usize);
    let mut opened = Value::Null;
    let mut symbol_asks = 0;
    let mut held: Option<Value> = None;
    let mut times = std::collections::HashMap::<String, u32>::new();
    let mut told = false;
    while let Some(message) = vyron_core::messages::read_message(&mut input) {
        let id = message.get("id").cloned();
        let method = message["method"].as_str().unwrap_or_default().to_owned();
        let answer = |out: &mut std::io::Stdout, result: Value| {
            if let Some(id) = &id {
                send(
                    out,
                    &json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                );
            }
        };
        if method == "exit" {
            return;
        }
        if method == "shutdown" {
            answer(&mut out, Value::Null);
            continue;
        }
        if method == "initialize" {
            let sync = if scenario == "mirror" { 2 } else { 1 };
            let mut capabilities = json!({ "textDocumentSync": sync });
            if scenario == "colors" || scenario == "knows-more" {
                capabilities["semanticTokensProvider"] = json!({
                    "legend": { "tokenTypes": ["function"], "tokenModifiers": [] },
                    "full": true,
                    "range": true,
                });
                capabilities["inlayHintProvider"] = json!(true);
                capabilities["hoverProvider"] = json!(true);
            }
            if scenario == "slow" {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                capabilities["documentHighlightProvider"] = json!(true);
                capabilities["workspaceSymbolProvider"] = json!(true);
                capabilities["codeActionProvider"] = json!(true);
            }
            if scenario == "rename" || scenario.starts_with("held") {
                capabilities["renameProvider"] = json!(true);
            }
            if scenario.starts_with("held") {
                capabilities["codeActionProvider"] = json!({ "resolveProvider": true });
                capabilities["documentFormattingProvider"] = json!(true);
                capabilities["workspace"] = json!({ "fileOperations": { "willRename": {
                    "filters": [{ "pattern": { "glob": "**/*.rs" } }] } } });
            }
            if scenario.starts_with("lens") {
                capabilities["codeLensProvider"] = json!({ "resolveProvider": true });
            }
            if scenario == "knows-more" {
                capabilities["codeLensProvider"] = json!({});
            }
            if scenario == "preparing" {
                capabilities["documentSymbolProvider"] = json!(true);
            }
            if scenario != "hang-init" {
                answer(&mut out, json!({ "capabilities": capabilities }));
            }
            continue;
        }
        if method == "textDocument/didOpen" {
            opened = message["params"]["textDocument"]["uri"].clone();
        }
        if method == "workspace/didChangeWatchedFiles" {
            note_watched(&message["params"]);
            continue;
        }
        if scenario == "apply" {
            match method.as_str() {
                "textDocument/didOpen" => {
                    let edit = served_everywhere(opened.as_str().unwrap_or_default());
                    let params = json!({ "edit": edit });
                    let asks = json!({ "jsonrpc": "2.0", "id": "apply",
                        "method": "workspace/applyEdit", "params": params });
                    send(&mut out, &asks);
                }
                // The answer of the editor has no method.
                "" => {
                    let answer = message["result"].to_string();
                    let _ = std::fs::write("fake-lsp-applied.txt", answer);
                }
                _ => answer(&mut out, Value::Null),
            }
            continue;
        }
        if scenario == "apply-old" || scenario == "apply-twice" {
            let old = scenario == "apply-old";
            let mut version = message.pointer("/params/textDocument/version").cloned();
            let line = match method.as_str() {
                "textDocument/didOpen" if !old => "// one",
                "textDocument/didChange" if old && symbol_asks == 0 => {
                    version = version.and_then(|v| v.as_i64()).map(|v| json!(v - 1));
                    symbol_asks += 1;
                    "// served"
                }
                "" => {
                    let mut applied = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open("fake-lsp-applied.txt")
                        .expect("the folder can be written");
                    let _ = writeln!(applied, "{}", message["result"]);
                    symbol_asks += 1;
                    if old || symbol_asks > 1 {
                        continue;
                    }
                    version = held.clone();
                    "// two"
                }
                _ => {
                    held = version.or(held);
                    answer(&mut out, Value::Null);
                    continue;
                }
            };
            held.clone_from(&version);
            let changes = json!([{ "textDocument": { "uri": opened, "version": version },
                "edits": first_line(line) }]);
            let asks = json!({ "jsonrpc": "2.0", "id": line, "method": "workspace/applyEdit",
                "params": { "edit": { "documentChanges": changes } } });
            send(&mut out, &asks);
            continue;
        }
        if scenario == "slow" {
            let start = json!({ "line": 0, "character": 0 });
            let range = json!({ "start": start, "end": { "line": 0, "character": 2 } });
            match method.as_str() {
                "textDocument/documentHighlight" => {
                    answer(&mut out, json!([{ "range": range, "kind": 3 }]));
                }
                "workspace/symbol" => {
                    symbol_asks += 1;
                    let found = if symbol_asks >= 3 {
                        json!([{ "name": "Basket", "kind": 5,
                            "location": { "uri": opened, "range": range } }])
                    } else {
                        json!([])
                    };
                    answer(&mut out, found);
                }
                "textDocument/codeAction" => {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    let edit = json!({ "range": { "start": start, "end": start },
                        "newText": "// fixed\n" });
                    let mut changes = serde_json::Map::new();
                    changes.insert(
                        opened.as_str().unwrap_or_default().to_owned(),
                        json!([edit]),
                    );
                    answer(
                        &mut out,
                        json!([{ "title": "Mark as fixed", "kind": "quickfix",
                        "edit": { "changes": changes } }]),
                    );
                }
                _ => answer(&mut out, Value::Null),
            }
            continue;
        }
        if scenario.starts_with("lens") {
            let at = |line: usize| json!({ "line": line, "character": 0 });
            let range = |line: usize| json!({ "start": at(line), "end": at(line) });
            let (lenses, refused) = match scenario {
                "lens-busy" => (3, 21),
                _ => (1, 1),
            };
            match method.as_str() {
                "textDocument/codeLens" => {
                    let one = |line| json!({ "range": range(line), "data": 1 });
                    answer(&mut out, (0..lenses).map(one).collect());
                }
                "codeLens/resolve" => {
                    symbol_asks += 1;
                    if symbol_asks <= refused {
                        if let Some(id) = &id {
                            send(
                                &mut out,
                                &json!({ "jsonrpc": "2.0", "id": id, "error":
                                    { "code": -32801, "message": "content modified" } }),
                            );
                        }
                    } else {
                        answer(
                            &mut out,
                            json!({ "range": message["params"]["range"], "command":
                                { "title": "3 references", "command": "fake.references" } }),
                        );
                    }
                }
                _ => answer(&mut out, Value::Null),
            }
            continue;
        }
        if scenario == "knows-more" {
            let start = json!({ "line": 0, "character": 0 });
            let result = match method.as_str() {
                "textDocument/codeLens" => json!([{
                    "range": { "start": start, "end": start },
                    "command": { "title": "3 references", "command": "fake.references" },
                }]),
                "textDocument/inlayHint" => json!([{ "position": start, "label": "hint" }]),
                name if name.starts_with("textDocument/semanticTokens") => {
                    json!({ "data": [0, 0, 2, 0, 0] })
                }
                _ => {
                    answer(&mut out, Value::Null);
                    continue;
                }
            };
            let asked = times.entry(method.clone()).or_insert(0);
            *asked += 1;
            match *asked {
                1 if result.is_array() => answer(&mut out, json!([])),
                1 => answer(&mut out, json!({ "data": [] })),
                2 => send(
                    &mut out,
                    &json!({ "jsonrpc": "2.0", "id": id, "error":
                        { "code": -32801, "message": "content modified" } }),
                ),
                _ => answer(&mut out, result),
            }
            if times.len() == 3 && !told {
                told = true;
                for what in ["codeLens", "inlayHint", "semanticTokens"] {
                    let method = format!("workspace/{what}/refresh");
                    let refresh = json!({ "jsonrpc": "2.0", "id": what, "method": method });
                    send(&mut out, &refresh);
                }
            }
            continue;
        }
        if scenario == "preparing" {
            let progress = |value: Value| {
                json!({ "jsonrpc": "2.0", "method": "$/progress",
                    "params": { "token": "reading", "value": value } })
            };
            match method.as_str() {
                "textDocument/didOpen" => {
                    let begin = json!({ "kind": "begin", "title": "Reading" });
                    send(&mut out, &progress(begin));
                }
                "textDocument/documentSymbol" => {
                    symbol_asks += 1;
                    if symbol_asks == 1 {
                        send(
                            &mut out,
                            &json!({ "jsonrpc": "2.0", "id": id, "error":
                                { "code": -32801, "message": "content modified" } }),
                        );
                    } else if symbol_asks == 2 {
                        answer(&mut out, json!([]));
                        std::thread::sleep(std::time::Duration::from_millis(200));
                        send(&mut out, &progress(json!({ "kind": "end" })));
                    } else {
                        let start = json!({ "line": 0, "character": 0 });
                        let end = json!({ "line": 1000, "character": 0 });
                        answer(
                            &mut out,
                            json!([{ "name": "nora", "kind": 12,
                                "range": { "start": start, "end": end },
                                "selectionRange": { "start": start, "end": start } }]),
                        );
                    }
                }
                _ => answer(&mut out, Value::Null),
            }
            continue;
        }
        if scenario == "rename" || scenario.starts_with("held") {
            let params = &message["params"];
            let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
            let marked = |uri: &Value| {
                let uri = uri.as_str().unwrap_or_default();
                json!({ "title": "Mark as fixed", "kind": "quickfix",
                    "edit": { "changes": { uri: first_line("// fixed") } },
                    "command": { "title": "Note it", "command": "fake.note" } })
            };
            let only = params.pointer("/context/only").is_some();
            let waits = match method.as_str() {
                "textDocument/codeAction" => only,
                "textDocument/rename"
                | "textDocument/formatting"
                | "codeAction/resolve"
                | "workspace/willRenameFiles" => true,
                _ => false,
            };
            if scenario.starts_with("held") && waits {
                wait_to_go();
                if scenario == "held-nothing" {
                    answer(&mut out, Value::Null);
                    continue;
                }
                if scenario == "held-changed" {
                    let error = json!({ "code": -32801, "message": "content modified" });
                    send(
                        &mut out,
                        &json!({ "jsonrpc": "2.0", "id": id, "error": error }),
                    );
                    continue;
                }
            }
            match method.as_str() {
                "textDocument/codeAction" if only => {
                    answer(&mut out, json!([marked(&params["textDocument"]["uri"])]));
                }
                "textDocument/codeAction" => {
                    let action = json!({ "title": "Mark as fixed", "kind": "quickfix",
                        "data": uri });
                    answer(&mut out, json!([action]));
                }
                "codeAction/resolve" => answer(&mut out, marked(&params["data"])),
                "textDocument/formatting" => answer(&mut out, first_line("// formatted")),
                "workspace/executeCommand" => {
                    let _ = std::fs::write("fake-lsp-ran.txt", "");
                    answer(&mut out, Value::Null);
                }
                "workspace/willRenameFiles" => {
                    let stem = |at: &str| {
                        let uri = params["files"][0][at].as_str().unwrap_or_default();
                        let name = uri.rsplit('/').next().unwrap_or_default();
                        name.trim_end_matches(".rs").to_owned()
                    };
                    let (old, new) = (stem("oldUri"), stem("newUri"));
                    answer(&mut out, rename_everywhere(&documents, &old, &new));
                }
                "textDocument/didOpen" => {
                    let text = params["textDocument"]["text"].as_str().unwrap_or_default();
                    documents.insert(uri.to_owned(), text.to_owned());
                }
                "textDocument/didChange" => {
                    if let Some(text) = params["contentChanges"]
                        .as_array()
                        .and_then(|c| c.last())
                        .and_then(|c| c["text"].as_str())
                    {
                        documents.insert(uri.to_owned(), text.to_owned());
                    }
                }
                "textDocument/rename" => {
                    let text = documents.get(uri).cloned().unwrap_or_default();
                    let at = byte_at(
                        &text,
                        params["position"]["line"].as_u64().unwrap_or(0),
                        params["position"]["character"].as_u64().unwrap_or(0),
                    );
                    let word = |c: char| c.is_alphanumeric() || c == '_';
                    let start = text[..at].rfind(|c| !word(c)).map_or(0, |i| i + 1);
                    let end = text[at..].find(|c| !word(c)).map_or(text.len(), |i| at + i);
                    let name = &text[start..end];
                    let new = params["newName"].as_str().unwrap_or_default();
                    answer(&mut out, rename_everywhere(&documents, name, new));
                }
                _ => answer(&mut out, Value::Null),
            }
            continue;
        }
        if scenario == "colors" && id.is_some() {
            let params = &message["params"];
            let line = |at: &str| params.pointer(at).and_then(Value::as_u64);
            let (first, last) = match line("/range/start/line") {
                Some(first) => (first, line("/range/end/line").unwrap_or(first)),
                None => (0, u64::MAX),
            };
            let mut asked = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("fake-lsp-asked.txt")
                .expect("the folder can be written");
            let _ = writeln!(asked, "{method} {first} {last}");
            let result = match method.as_str() {
                "textDocument/semanticTokens/full" => json!({ "data": [0, 0, 2, 0, 0] }),
                "textDocument/semanticTokens/range" => json!({ "data": [first, 0, 2, 0, 0] }),
                "textDocument/inlayHint" => json!([{
                    "position": { "line": first, "character": 3 },
                    "label": ": u8",
                }]),
                _ => Value::Null,
            };
            answer(&mut out, result);
            continue;
        }
        if scenario.starts_with("mirror") {
            mirror(&mut documents, &mut changes, &method, &message["params"]);
            answer(&mut out, Value::Null);
            continue;
        }
        match scenario {
            "ok" => answer(&mut out, Value::Null),
            "behind" if method == "textDocument/hover" => {
                if let Some(late) = held.take() {
                    let late = json!({ "jsonrpc": "2.0", "id": late, "result": "late" });
                    send(&mut out, &late);
                    answer(&mut out, Value::Null);
                } else {
                    held = id.clone();
                }
            }
            "behind" => answer(&mut out, Value::Null),
            "invalid-json" => {
                if let Some(id) = &id {
                    let body = format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"broken");
                    send_raw(
                        &mut out,
                        format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes(),
                    );
                }
            }
            "huge-length" if id.is_some() => {
                send_raw(&mut out, b"Content-Length: 100000000000\r\n\r\n{");
            }
            "huge-header" if id.is_some() => {
                let line = vec![b'X'; 64 << 20];
                send_raw(&mut out, &line);
                send_raw(&mut out, b"\r\n\r\n");
            }
            // Says how much it counts for the system.
            "priority" if id.is_some() => answer(&mut out, json!({ "nice": niceness() })),
            // A server indexing: much progress told, then the answer.
            "chatty" if id.is_some() => {
                for n in 0..50 {
                    send(
                        &mut out,
                        &json!({ "jsonrpc": "2.0", "method": "$/progress", "params": {
                            "token": "indexing",
                            "value": { "kind": "report", "message": format!("{n}/50") },
                        }}),
                    );
                }
                answer(&mut out, Value::Null);
            }
            "crash" if id.is_some() => crash("crashed on a request"),
            "crash-on-change" => match method.as_str() {
                "textDocument/didOpen" => send(
                    &mut out,
                    &diagnostic(&message["params"]["textDocument"]["uri"]),
                ),
                "textDocument/didChange" => crash("crashed on a change"),
                _ => answer(&mut out, Value::Null),
            },
            _ => {}
        }
    }
}

/// The edits that rename `name` to `new` in every `.rs` file under the
/// folder the server runs in.
fn rename_everywhere(
    documents: &std::collections::HashMap<String, String>,
    name: &str,
    new: &str,
) -> Value {
    let mut changes = serde_json::Map::new();
    if name.is_empty() {
        return Value::Null;
    }
    let mut folders = vec![std::env::current_dir().unwrap()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let uri = vyron_lsp::proto::uri(&path);
            let text = match documents.get(&uri) {
                Some(t) => t.clone(),
                None => std::fs::read_to_string(&path).unwrap_or_default(),
            };
            let mut edits = Vec::new();
            for (line, row) in text.lines().enumerate() {
                let mut from = 0;
                while let Some(i) = row[from..].find(name) {
                    let (s, e) = (from + i, from + i + name.len());
                    let alone =
                        |c: Option<char>| !c.is_some_and(|c| c.is_alphanumeric() || c == '_');
                    if alone(row[..s].chars().next_back()) && alone(row[e..].chars().next()) {
                        let at = |c: usize| json!({ "line": line, "character": row[..c].encode_utf16().count() });
                        edits.push(
                            json!({ "range": { "start": at(s), "end": at(e) }, "newText": new }),
                        );
                    }
                    from = e;
                }
            }
            if !edits.is_empty() {
                changes.insert(uri, json!(edits));
            }
        }
    }
    json!({ "changes": changes })
}

/// Waits for the test to say that the answer may go, twenty seconds at most.
fn wait_to_go() {
    let start = std::time::Instant::now();
    while std::fs::remove_file("fake-lsp-go.txt").is_err() {
        if start.elapsed().as_secs() >= 20 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The edits that put a line above a text.
fn first_line(line: &str) -> Value {
    let start = json!({ "line": 0, "character": 0 });
    json!([{ "range": { "start": start, "end": start }, "newText": format!("{line}\n") }])
}

/// The edits that add `// served` above each file that is beside `opened`,
/// and is not it.
fn served_everywhere(opened: &str) -> Value {
    let mut changes = serde_json::Map::new();
    for entry in std::fs::read_dir("src").into_iter().flatten().flatten() {
        let path = std::env::current_dir().unwrap().join(entry.path());
        let uri = vyron_lsp::proto::uri(&path);
        let beside = uri.rsplit('/').next() != opened.rsplit('/').next();
        if beside {
            changes.insert(uri, first_line("// served"));
        }
    }
    json!({ "changes": changes })
}

/// Adds the files of a notification to `fake-lsp-watched.txt`.
fn note_watched(params: &Value) {
    let mut lines = "told\n".to_owned();
    for change in params["changes"].as_array().into_iter().flatten() {
        let uri = change["uri"].as_str().unwrap_or_default();
        let name = uri.rsplit('/').next().unwrap_or_default();
        lines += &format!("{} {name}\n", change["type"]);
    }
    let watched = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("fake-lsp-watched.txt");
    let _ = watched.and_then(|mut file| file.write_all(lines.as_bytes()));
}

/// The byte of a line and a column of UTF-16 units in a text.
fn byte_at(text: &str, line: u64, character: u64) -> usize {
    let mut start = 0;
    for _ in 0..line {
        match text[start..].find('\n') {
            Some(i) => start += i + 1,
            None => return text.len(),
        }
    }
    let mut units = 0;
    for (i, c) in text[start..].char_indices() {
        if units >= character as usize || c == '\n' {
            return start + i;
        }
        units += c.len_utf16();
    }
    text.len()
}

/// Keeps a copy of each document, as the changes say.
fn mirror(
    documents: &mut std::collections::HashMap<String, String>,
    changes: &mut (usize, usize),
    method: &str,
    params: &Value,
) {
    let uri = params["textDocument"]["uri"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    match method {
        "textDocument/didOpen" => {
            let text = params["textDocument"]["text"].as_str().unwrap_or_default();
            documents.insert(uri.clone(), text.to_owned());
        }
        "textDocument/didChange" => {
            let Some(text) = documents.get_mut(&uri) else {
                return;
            };
            for change in params["contentChanges"].as_array().into_iter().flatten() {
                let new = change["text"].as_str().unwrap_or_default();
                match change.get("range") {
                    Some(r) => {
                        let at = |p: &Value| {
                            byte_at(
                                text,
                                p["line"].as_u64().unwrap_or(0),
                                p["character"].as_u64().unwrap_or(0),
                            )
                        };
                        let (start, end) = (at(&r["start"]), at(&r["end"]));
                        text.replace_range(start..end, new);
                    }
                    None => *text = new.to_owned(),
                }
                changes.0 += 1;
                changes.1 += new.len();
            }
        }
        _ => return,
    }
    if let Some(text) = documents.get(&uri) {
        // Whole files, the count first: once the copy is seen, the count
        // of the changes that made it is there too, never half written.
        let whole = |name: &str, text: &str| {
            let part = format!("{name}.part");
            if std::fs::write(&part, text).is_ok() {
                let _ = std::fs::rename(&part, name);
            }
        };
        whole(
            "fake-lsp-changes.txt",
            &format!("{} {}", changes.0, changes.1),
        );
        whole("fake-lsp-mirror.txt", text);
    }
}

/// The `nice` of this process, as Linux tells it (`/proc/self/stat`, the
/// 19th field, after the name in brackets); -100 if it cannot be read.
pub fn niceness() -> i64 {
    std::fs::read_to_string("/proc/self/stat")
        .ok()
        .and_then(|s| {
            let after = &s[s.rfind(')')? + 2..];
            after.split(' ').nth(16)?.parse().ok()
        })
        .unwrap_or(-100)
}
