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
    let mut starts = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("fake-lsp-starts.txt")
        .expect("the folder can be written");
    let _ = writeln!(starts, "{scenario}");
    drop(starts);
    serve(&scenario);
    std::process::exit(0);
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
/// - `invalid-json`: answers each request with a body that is not JSON;
/// - `huge-length`: answers a request with a length of 100 GB;
/// - `huge-header`: answers a request with a header line of 64 MB;
/// - `crash`: answers `initialize`, then stops on the first request;
/// - `crash-on-change`: a problem for each file opened, and stops when a
///   file changes.
pub fn serve(scenario: &str) {
    let mut input = BufReader::new(std::io::stdin());
    let mut out = std::io::stdout();
    while let Some(message) = vyron_lsp::read_message(&mut input) {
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
            if scenario != "hang-init" {
                answer(
                    &mut out,
                    json!({ "capabilities": { "textDocumentSync": 1 } }),
                );
            }
            continue;
        }
        match scenario {
            "ok" => answer(&mut out, Value::Null),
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
