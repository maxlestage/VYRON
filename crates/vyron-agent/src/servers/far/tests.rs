use super::*;
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use vyron_acp::tools::Tools;

/// Made up.
const KEY: &str = "nora-4f8Zq1XbT7wLm2Rv9KsP";

type Heard = Arc<Mutex<Vec<(String, Value)>>>;

/// A server at an address of this computer, that answers each request with
/// what `says` gives for its head and its message: a status and headers, then
/// a body. What it heard is kept.
fn server(
    says: impl Fn(&str, &Value) -> (String, String) + Send + Sync + 'static,
) -> (String, Heard) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/mcp", listener.local_addr().unwrap());
    let heard = Heard::default();
    let (all, says) = (heard.clone(), Arc::new(says));
    std::thread::spawn(move || {
        for socket in listener.incoming().map_while(Result::ok) {
            let (all, says) = (all.clone(), says.clone());
            std::thread::spawn(move || {
                let Some((head, message)) = request(&socket) else {
                    return;
                };
                all.lock().unwrap().push((head.clone(), message.clone()));
                let (top, body) = says(&head, &message);
                let length = body.len();
                let end = "Connection: close\r\n\r\n";
                let _ = write!(
                    &socket,
                    "HTTP/1.1 {top}\r\nContent-Length: {length}\r\n{end}{body}"
                );
            });
        }
    });
    (address, heard)
}

/// The head of a request, in small letters but for its values, and its
/// message.
fn request(socket: &TcpStream) -> Option<(String, Value)> {
    let mut read = BufReader::new(socket);
    let (mut head, mut length) = (String::new(), 0);
    loop {
        let mut line = String::new();
        if read.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if line.trim().is_empty() {
            break;
        }
        let line = match line.split_once(": ") {
            Some((name, value)) => format!("{}: {}\n", name.to_lowercase(), value.trim()),
            None => line,
        };
        if let Some(said) = line.strip_prefix("content-length: ") {
            length = said.trim().parse().ok()?;
        }
        head.push_str(&line);
    }
    let mut body = vec![0; length];
    read.read_exact(&mut body).ok()?;
    Some((head, serde_json::from_slice(&body).unwrap_or_default()))
}

const JSON: &str = "200 OK\r\nContent-Type: application/json";
const EVENTS: &str = "200 OK\r\nContent-Type: text/event-stream";

fn result(asked: &Value, result: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": asked["id"], "result": result }).to_string()
}

fn open(address: &str, key: Option<&str>) -> Result<Tools, Problem> {
    let way = Far::new(address.to_owned(), key.map(str::to_owned));
    Tools::over(Box::new(way), &|| false)
}

const SOON: Duration = Duration::from_secs(20);

/// A shop that keeps a conversation, and answers a call as it comes: with a
/// question of its own first.
fn shop(head: &str, asked: &Value) -> (String, String) {
    match asked["method"].as_str() {
        Some("initialize") => (
            format!("{JSON}\r\nMcp-Session-Id: s-1"),
            result(asked, json!({ "protocolVersion": "2025-11-25" })),
        ),
        Some("tools/list") => {
            let tools = json!({ "tools": [{ "name": "find", "description": "Finds" }] });
            (JSON.into(), result(asked, tools))
        }
        Some("tools/call") => {
            let said = result(
                asked,
                json!({ "content": [{ "type": "text", "text": "tea" }] }),
            );
            let ping = json!({ "jsonrpc": "2.0", "id": "p", "method": "ping" });
            let model = json!({ "jsonrpc": "2.0", "id": 7, "method": "sampling/createMessage" });
            // In two lines of data, as is allowed.
            let (a, b) = said.split_at(said.find(',').unwrap());
            let events = format!(
                ": hello\nid: 1\ndata:\n\ndata: {ping}\n\ndata: {model}\r\n\r\nevent: message\ndata: {a}\ndata: {b}\n\n"
            );
            (EVENTS.into(), events)
        }
        _ if head.starts_with("DELETE") => ("405 No".into(), String::new()),
        _ => ("202 Accepted".into(), String::new()),
    }
}

/// Waits until it heard what is looked for.
fn until(heard: &Heard, what: impl Fn(&(String, Value)) -> bool) -> (String, Value) {
    let start = Instant::now();
    loop {
        if let Some(found) = heard.lock().unwrap().iter().find(|one| what(one)) {
            return found.clone();
        }
        assert!(start.elapsed() < SOON, "{:?}", heard.lock().unwrap());
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_server_at_an_address_is_spoken_with() {
    let (address, heard) = server(shop);
    let mut tools = open(&address, Some(KEY)).unwrap();
    assert_eq!(tools.tools()[0].name, "find");
    let answer = tools.call("find", &json!({ "name": "Nora" }), SOON, &|| false);
    assert_eq!(answer.unwrap().text, "tea");
    // What it asked in its turn: it is told that VYRON is there, and that no
    // model is lent.
    until(&heard, |(_, m)| m["id"] == "p" && m["result"].is_object());
    until(&heard, |(_, m)| {
        m["id"] == 7 && m["error"]["code"] == -32601
    });
    drop(tools);
    let (ended, _) = until(&heard, |(head, _)| head.starts_with("DELETE"));
    let all = heard.lock().unwrap();
    let key = format!("authorization: Bearer {KEY}\n");
    assert!(all.iter().all(|(head, _)| head.contains(&key)));
    let after = all.iter().filter(|(_, m)| m["method"] != "initialize");
    for (head, _) in after {
        assert!(head.contains("mcp-session-id: s-1\n"), "{head}");
        assert!(
            head.contains("mcp-protocol-version: 2025-11-25\n"),
            "{head}"
        );
    }
    assert!(ended.contains("mcp-session-id: s-1\n"));
    let methods: Vec<_> = all
        .iter()
        .filter_map(|(_, m)| m["method"].as_str())
        .collect();
    let wanted = [
        "initialize",
        "notifications/initialized",
        "tools/list",
        "tools/call",
    ];
    assert_eq!(methods, wanted);
}

/// The last kind has no conversation: each request says all of itself.
#[test]
fn a_server_without_a_conversation_is_spoken_with() {
    let (address, heard) = server(|_, asked| {
        let said = match asked["method"].as_str() {
            Some("server/discover") => json!({ "supportedVersions": [ALONE] }),
            Some("tools/list") => json!({ "tools": [{ "name": "thé" }] }),
            Some("tools/call") => json!({ "content": [], "structuredContent": { "n": 2 } }),
            _ => {
                let error = json!({ "code": -32601, "message": "unknown" });
                let error = json!({ "jsonrpc": "2.0", "id": asked["id"], "error": error });
                let top = "404 Not Found\r\nContent-Type: application/json";
                return (top.into(), error.to_string());
            }
        };
        (JSON.into(), result(asked, said))
    });
    let mut tools = open(&address, None).unwrap();
    let answer = tools.call("thé", &json!({}), SOON, &|| false).unwrap();
    assert_eq!(answer.text, "{\"n\":2}");
    let (head, _) = until(&heard, |(_, m)| m["method"] == "tools/call");
    for line in [
        "mcp-method: tools/call\n",
        "mcp-protocol-version: 2026-07-28\n",
        "mcp-name: =?base64?dGjDqQ==?=\n",
    ] {
        assert!(head.contains(line), "{head}");
    }
    assert!(!head.contains("authorization") && !head.contains("mcp-session-id"));
}

#[test]
fn why_it_gives_nothing_is_told() {
    let answers = |top: &'static str, body: &'static str| {
        let (address, heard) = server(move |_, _| (top.into(), body.into()));
        (open(&address, None).err(), heard)
    };
    assert_eq!(answers("401 No", "{}").0, Some(Problem::NeedsKey));
    let page = answers("200 OK\r\nContent-Type: text/html", "<p>Hello").0;
    assert_eq!(page, Some(Problem::Unreachable("HTTP 200".into())));
    assert_eq!(
        answers("500 No", "").0,
        Some(Problem::Unreachable("HTTP 500".into()))
    );
    // A stream that ends too soon.
    let cut = answers(EVENTS, "data: {\"jsonrpc\"\n").0;
    assert!(matches!(cut, Some(Problem::Unreachable(_))), "{cut:?}");
    // Another address is not gone to, with the key or without it.
    let (elsewhere, heard) = server(shop);
    let (address, _) =
        server(move |_, _| (format!("307 There\r\nLocation: {elsewhere}"), String::new()));
    let moved = open(&address, Some(KEY)).err();
    assert_eq!(moved, Some(Problem::Unreachable("HTTP 307".into())));
    assert!(heard.lock().unwrap().is_empty());
    // Nobody is there.
    let free = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let nobody = open(&format!("http://{free}/"), None).err();
    assert!(matches!(nobody, Some(Problem::Unreachable(why)) if !why.is_empty()));
}

/// The person does not wait for a server that says nothing, and it is told.
#[test]
fn a_tool_is_stopped_at_once() {
    let (address, heard) = server(|head, asked| {
        if asked["method"] == "tools/call" {
            std::thread::sleep(Duration::from_secs(5));
        }
        shop(head, asked)
    });
    let mut tools = open(&address, None).unwrap();
    let start = Instant::now();
    let stop = || start.elapsed() > Duration::from_millis(200);
    let stopped = tools.call("find", &json!({}), SOON, &stop);
    assert_eq!(stopped, Err(Problem::Stopped));
    assert!(start.elapsed() < Duration::from_secs(3));
    until(&heard, |(_, m)| m["method"] == "notifications/cancelled");
    let short = Duration::from_millis(100);
    let late = tools.call("find", &json!({}), short, &|| false);
    assert_eq!(late, Err(Problem::TooLong(short)));
}

#[test]
fn only_a_safe_address_is_one() {
    for right in [
        "https://shop.example.com/mcp",
        " https://shop.example.com:8443/mcp?team=1 ",
        "http://localhost:3001/mcp",
        "http://127.0.0.1:3001/mcp",
        "HTTP://[::1]:3001/",
    ] {
        assert_eq!(address(right), Some(right.trim()));
    }
    for wrong in [
        "http://shop.example.com/mcp",
        "http://localhost.example.com/",
        "http://127.0.0.1.example.com/",
        "http://127.0.0.1@example.com/",
        "https://nora:word@example.com/",
        "https:///mcp",
        "https://:80/",
        "ftp://example.com/",
        "https://example.com/a b",
        "node",
    ] {
        assert_eq!(address(wrong), None, "{wrong}");
    }
    assert_eq!(
        computer("https://shop.example.com:8443/mcp"),
        "shop.example.com:8443"
    );
}
