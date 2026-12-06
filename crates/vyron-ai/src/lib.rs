//! The assistant of VYRON: a conversation with a language model.
//!
//! The model is wherever the person wants it: on their own machine (Ollama,
//! LM Studio, llama.cpp…) or at a provider. VYRON speaks to it the way most
//! of them understand, the *chat completions* protocol: the conversation
//! goes in a `POST {endpoint}/chat/completions`, and the answer comes back
//! as it is written, a piece at a time (server-sent events).
//!
//! Nothing here runs by itself: a conversation is sent only when asked.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Where the model is, and how to reach it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Provider {
    /// The address of the protocol, up to `/v1` most of the time:
    /// `http://localhost:11434/v1` for Ollama.
    pub endpoint: String,
    /// The name of the model, as the provider knows it.
    pub model: String,
    /// The key, if the provider asks for one.
    pub key: Option<String>,
}

/// Who says a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// How the assistant should behave.
    System,
    /// The person.
    User,
    /// The model.
    Assistant,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
        }
    }
}

/// A message of the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Who says it.
    pub role: Role,
    /// What is said.
    pub content: String,
}

impl Message {
    /// A message.
    pub fn new(role: Role, content: impl Into<String>) -> Message {
        Message {
            role,
            content: content.into(),
        }
    }
}

/// What comes back while the answer is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The next piece of the answer.
    Text(String),
    /// The answer is complete.
    Done,
    /// It went wrong: why, in a sentence.
    Error(String),
}

/// The body of the request for a conversation.
pub fn request_body(model: &str, messages: &[Message]) -> Value {
    json!({
        "model": model,
        "stream": true,
        "messages": messages
            .iter()
            .map(|m| json!({ "role": m.role.name(), "content": m.content }))
            .collect::<Vec<_>>(),
    })
}

/// What a line of the stream says, if anything.
pub fn parse_line(line: &str) -> Option<Event> {
    let data = line.strip_prefix("data:")?.trim();
    if data == "[DONE]" {
        return Some(Event::Done);
    }
    let value: Value = serde_json::from_str(data).ok()?;
    if let Some(message) = error_message(&value) {
        return Some(Event::Error(message));
    }
    let choice = value.get("choices")?.get(0)?;
    let text = choice
        .get("delta")
        .and_then(|d| d.get("content"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !text.is_empty() {
        return Some(Event::Text(text.to_owned()));
    }
    choice
        .get("finish_reason")
        .and_then(Value::as_str)
        .map(|_| Event::Done)
}

/// The message of an error the provider sent, in its usual shapes.
pub fn error_message(value: &Value) -> Option<String> {
    let error = value.get("error")?;
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| error.as_str())?;
    Some(message.to_owned())
}

/// The address of a path of the protocol.
fn url(endpoint: &str, path: &str) -> String {
    format!("{}/{path}", endpoint.trim().trim_end_matches('/'))
}

/// Whether an address is on this machine.
fn is_local(endpoint: &str) -> bool {
    let rest = endpoint
        .trim()
        .split_once("://")
        .map_or(endpoint, |(_, rest)| rest);
    let host = rest.split(['/', '?']).next().unwrap_or_default();
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.rsplit_once(':').map_or(host, |(h, _)| h),
    };
    host.eq_ignore_ascii_case("localhost") || host.starts_with("127.") || host == "::1"
}

fn agent(endpoint: &str, read_timeout: Option<Duration>) -> ureq::Agent {
    let config = ureq::Agent::config_builder();
    // A model on this machine is reached directly, whatever proxy is set.
    let config = if is_local(endpoint) {
        config.proxy(None)
    } else {
        config
    };
    config
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_body(read_timeout)
        .http_status_as_error(false)
        .build()
        .into()
}

/// Why a request could not be sent, in a sentence.
fn unreachable(endpoint: &str, error: &ureq::Error) -> String {
    format!("{endpoint}: {error}")
}

/// Sends a conversation and hands each piece of the answer to `on_event`
/// as it comes, until it is complete, fails, or `cancel` is set. Blocks:
/// run it on a thread of its own.
pub fn stream(
    provider: &Provider,
    messages: &[Message],
    cancel: &AtomicBool,
    mut on_event: impl FnMut(Event),
) {
    let body = request_body(&provider.model, messages).to_string();
    let mut request = agent(&provider.endpoint, Some(Duration::from_secs(120)))
        .post(url(&provider.endpoint, "chat/completions"))
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream");
    if let Some(key) = provider.key.as_deref().filter(|k| !k.is_empty()) {
        request = request.header("Authorization", format!("Bearer {key}"));
    }
    let mut response = match request.send(body) {
        Ok(r) => r,
        Err(e) => {
            on_event(Event::Error(unreachable(&provider.endpoint, &e)));
            return;
        }
    };
    let status = response.status();
    if !status.is_success() {
        let text = response.body_mut().read_to_string().unwrap_or_default();
        let message = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| error_message(&v))
            .unwrap_or_else(|| text.trim().chars().take(300).collect());
        on_event(Event::Error(format!("{} — {message}", status.as_u16())));
        return;
    }
    let reader = BufReader::new(response.body_mut().as_reader());
    for line in reader.lines() {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        match line {
            Ok(line) => match parse_line(&line) {
                Some(Event::Done) => {
                    on_event(Event::Done);
                    return;
                }
                Some(event) => on_event(event),
                None => {}
            },
            Err(e) => {
                on_event(Event::Error(e.to_string()));
                return;
            }
        }
    }
    on_event(Event::Done);
}

/// The models a provider offers (`GET {endpoint}/models`).
pub fn models(provider: &Provider) -> Result<Vec<String>, String> {
    let mut request = agent(&provider.endpoint, Some(Duration::from_secs(15)))
        .get(url(&provider.endpoint, "models"));
    if let Some(key) = provider.key.as_deref().filter(|k| !k.is_empty()) {
        request = request.header("Authorization", format!("Bearer {key}"));
    }
    let mut response = request
        .call()
        .map_err(|e| unreachable(&provider.endpoint, &e))?;
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let value: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if let Some(message) = error_message(&value) {
        return Err(message);
    }
    let mut names: Vec<String> = value
        .get("data")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn the_body_holds_the_conversation() {
        let body = request_body(
            "qwen",
            &[
                Message::new(Role::System, "Be brief."),
                Message::new(Role::User, "Hi"),
            ],
        );
        assert_eq!(body["model"], "qwen");
        assert_eq!(body["stream"], true);
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][1]["content"], "Hi");
    }

    #[test]
    fn addresses_on_this_machine() {
        assert!(is_local("http://localhost:11434/v1"));
        assert!(is_local("http://127.0.0.1:1234/v1"));
        assert!(is_local("http://[::1]:8080/v1"));
        assert!(!is_local("https://api.example.com/v1"));
        assert!(!is_local("https://localhost.example.com/v1"));
    }

    #[test]
    fn lines_of_the_stream() {
        let piece = r#"data: {"choices":[{"delta":{"content":"Hel"},"index":0}]}"#;
        assert_eq!(parse_line(piece), Some(Event::Text("Hel".into())));
        assert_eq!(parse_line("data: [DONE]"), Some(Event::Done));
        assert_eq!(parse_line(": keep-alive"), None);
        assert_eq!(parse_line(""), None);
        let role = r#"data: {"choices":[{"delta":{"role":"assistant"}}]}"#;
        assert_eq!(parse_line(role), None);
        let end = r#"data: {"choices":[{"delta":{},"finish_reason":"stop"}]}"#;
        assert_eq!(parse_line(end), Some(Event::Done));
        let error = r#"data: {"error":{"message":"model not found"}}"#;
        assert_eq!(
            parse_line(error),
            Some(Event::Error("model not found".into()))
        );
    }

    /// A server that answers one request with `response`, and gives back
    /// the request it received.
    fn serve(response: String) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/v1", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 4096];
            // Read the head, then the body of the length it announces.
            loop {
                let n = socket.read(&mut buf).unwrap();
                request.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&request).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            socket.write_all(response.as_bytes()).unwrap();
            String::from_utf8_lossy(&request).to_string()
        });
        (address, handle)
    }

    #[test]
    fn an_answer_comes_a_piece_at_a_time() {
        let events = "data: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\n\
                      data: {\"choices\":[{\"delta\":{\"content\":\", world\"}}]}\n\n\
                      data: [DONE]\n\n";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{events}",
            events.len()
        );
        let (endpoint, server) = serve(response);
        let provider = Provider {
            endpoint,
            model: "tiny".into(),
            key: Some("secret".into()),
        };
        let mut got = Vec::new();
        stream(
            &provider,
            &[Message::new(Role::User, "Hi")],
            &AtomicBool::new(false),
            |e| got.push(e),
        );
        assert_eq!(
            got,
            [
                Event::Text("Hello".into()),
                Event::Text(", world".into()),
                Event::Done
            ]
        );
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /v1/chat/completions"));
        assert!(request.contains("Bearer secret"));
        assert!(request.contains("\"model\":\"tiny\""));
    }

    #[test]
    fn an_error_of_the_provider_is_told() {
        let body = r#"{"error":{"message":"Invalid API key"}}"#;
        let response = format!(
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (endpoint, _server) = serve(response);
        let provider = Provider {
            endpoint,
            model: "m".into(),
            key: None,
        };
        let mut got = Vec::new();
        stream(&provider, &[], &AtomicBool::new(false), |e| got.push(e));
        assert_eq!(got, [Event::Error("401 — Invalid API key".into())]);
    }

    #[test]
    fn a_server_that_is_not_there() {
        // A port nobody listens on.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let provider = Provider {
            endpoint: format!("http://127.0.0.1:{port}/v1"),
            model: "m".into(),
            key: None,
        };
        let mut got = Vec::new();
        stream(&provider, &[], &AtomicBool::new(false), |e| got.push(e));
        assert!(matches!(&got[..], [Event::Error(e)] if e.contains(&port.to_string())));
    }

    #[test]
    fn the_models_of_a_provider() {
        let body = r#"{"object":"list","data":[{"id":"qwen2.5-coder"},{"id":"llama3.2"}]}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (endpoint, _server) = serve(response);
        let provider = Provider {
            endpoint,
            ..Provider::default()
        };
        assert_eq!(
            models(&provider).unwrap(),
            ["llama3.2".to_owned(), "qwen2.5-coder".to_owned()]
        );
    }
}
