//! What the lines of an answer say, in each protocol, and the reasoning
//! some models write between `<think>` and `</think>` set apart from the
//! answer.

use crate::catalog::Kind;
use serde_json::Value;

/// What a line of an answer brings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Delta {
    /// The next piece of the answer.
    pub text: String,
    /// The next piece of the reasoning.
    pub thinking: String,
    /// The answer is complete.
    pub done: bool,
    /// It went wrong, in the middle of the answer.
    pub error: Option<String>,
}

impl Delta {
    fn text(text: &str) -> Delta {
        Delta {
            text: text.to_owned(),
            ..Delta::default()
        }
    }

    fn thinking(thinking: &str) -> Delta {
        Delta {
            thinking: thinking.to_owned(),
            ..Delta::default()
        }
    }

    fn done() -> Delta {
        Delta {
            done: true,
            ..Delta::default()
        }
    }

    fn error(message: String) -> Delta {
        Delta {
            error: Some(message),
            ..Delta::default()
        }
    }

    /// Whether it brings nothing.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.thinking.is_empty() && !self.done && self.error.is_none()
    }
}

/// The message of an error a provider sent, in its usual shapes.
pub fn error_message(value: &Value) -> Option<String> {
    let error = value.get("error")?;
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| error.as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| error.to_string());
    Some(message)
}

/// The message of a failed request, for a person.
pub fn error_from_body(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        if let Some(message) = error_message(&value) {
            return message;
        }
        for key in ["message", "detail"] {
            if let Some(m) = value.get(key) {
                return m.as_str().map_or_else(|| m.to_string(), str::to_owned);
            }
        }
    }
    let body = body.trim();
    if body.chars().count() > 300 {
        format!("{}…", body.chars().take(300).collect::<String>())
    } else {
        body.to_owned()
    }
}

fn str_of(value: Option<&Value>) -> &str {
    value.and_then(Value::as_str).unwrap_or_default()
}

/// A line of the answer, in the protocol `kind`.
pub fn line(kind: Kind, line: &str) -> Option<Delta> {
    let delta = match kind {
        Kind::OpenAi => openai(line),
        Kind::Ollama => ollama(line),
        Kind::Anthropic => anthropic(line),
    }?;
    (!delta.is_empty()).then_some(delta)
}

/// The JSON of a server-sent event.
fn event_data(line: &str) -> Option<&str> {
    let data = line.trim().strip_prefix("data:")?.trim();
    (!data.is_empty()).then_some(data)
}

fn openai(line: &str) -> Option<Delta> {
    let data = event_data(line)?;
    if data == "[DONE]" {
        return Some(Delta::done());
    }
    let value: Value = serde_json::from_str(data).ok()?;
    if let Some(message) = error_message(&value) {
        return Some(Delta::error(message));
    }
    let choice = value.get("choices")?.get(0)?;
    let delta = choice.get("delta").or_else(|| choice.get("message"))?;
    let thinking = delta
        .get("reasoning_content")
        .or_else(|| delta.get("reasoning"));
    Some(Delta {
        text: str_of(delta.get("content")).to_owned(),
        thinking: str_of(thinking).to_owned(),
        ..Delta::default()
    })
}

fn ollama(line: &str) -> Option<Delta> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let value: Value = serde_json::from_str(line).ok()?;
    if let Some(error) = value.get("error") {
        return Some(Delta::error(
            error
                .as_str()
                .map_or_else(|| error.to_string(), str::to_owned),
        ));
    }
    let message = value.get("message");
    Some(Delta {
        text: str_of(message.and_then(|m| m.get("content"))).to_owned(),
        thinking: str_of(message.and_then(|m| m.get("thinking"))).to_owned(),
        done: value.get("done").and_then(Value::as_bool) == Some(true),
        error: None,
    })
}

fn anthropic(line: &str) -> Option<Delta> {
    let value: Value = serde_json::from_str(event_data(line)?).ok()?;
    match value.get("type")?.as_str()? {
        "content_block_delta" => {
            let delta = value.get("delta")?;
            match delta.get("type")?.as_str()? {
                "text_delta" => Some(Delta::text(str_of(delta.get("text")))),
                "thinking_delta" => Some(Delta::thinking(str_of(delta.get("thinking")))),
                _ => None,
            }
        }
        "message_stop" => Some(Delta::done()),
        "error" => Some(Delta::error(error_message(&value)?)),
        _ => None,
    }
}

/// An answer sent whole, when a server does not stream.
pub fn whole(kind: Kind, body: &str) -> Delta {
    let Ok(value) = serde_json::from_str::<Value>(body) else {
        return Delta::text(body);
    };
    if let Some(message) = error_message(&value) {
        return Delta::error(message);
    }
    if kind == Kind::Anthropic
        && let Some(blocks) = value.get("content").and_then(Value::as_array)
    {
        let mut out = Delta::default();
        for b in blocks {
            match str_of(b.get("type")) {
                "text" => out.text.push_str(str_of(b.get("text"))),
                "thinking" => out.thinking.push_str(str_of(b.get("thinking"))),
                _ => {}
            }
        }
        return out;
    }
    let message = value.pointer("/choices/0/message").or(value.get("message"));
    match message {
        Some(m) => Delta {
            text: str_of(m.get("content")).to_owned(),
            thinking: str_of(
                m.get("reasoning_content")
                    .or_else(|| m.get("reasoning"))
                    .or_else(|| m.get("thinking")),
            )
            .to_owned(),
            ..Delta::default()
        },
        None => Delta::text(body),
    }
}

/// Sets apart the reasoning written between `<think>` and `</think>`
/// (DeepSeek R1, Qwen3…) from the answer, even when the tags come cut in
/// pieces.
#[derive(Debug, Default)]
pub struct ThinkSplitter {
    inside: bool,
    pending: String,
}

const OPEN: &str = "<think>";
const CLOSE: &str = "</think>";

impl ThinkSplitter {
    /// The delta, its text sorted out.
    pub fn feed(&mut self, delta: Delta) -> Delta {
        if delta.text.is_empty() {
            return delta;
        }
        let mut s = std::mem::take(&mut self.pending) + &delta.text;
        let mut text = String::new();
        let mut thinking = delta.thinking;
        loop {
            let tag = if self.inside { CLOSE } else { OPEN };
            let out = if self.inside {
                &mut thinking
            } else {
                &mut text
            };
            if let Some(i) = s.find(tag) {
                out.push_str(&s[..i]);
                s = s[i + tag.len()..].to_owned();
                self.inside = !self.inside;
                continue;
            }
            // A tag may begin at the end of the piece: kept for the next.
            let keep = (1..tag.len())
                .rev()
                .find(|&k| s.ends_with(&tag[..k]))
                .unwrap_or(0);
            out.push_str(&s[..s.len() - keep]);
            self.pending = s[s.len() - keep..].to_owned();
            break;
        }
        Delta {
            text,
            thinking,
            ..delta
        }
    }

    /// What is left waiting at the end of the answer.
    pub fn flush(&mut self) -> Delta {
        let rest = std::mem::take(&mut self.pending);
        if self.inside {
            Delta::thinking(&rest)
        } else {
            Delta::text(&rest)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_of_the_protocol_of_openai() {
        let piece = r#"data: {"choices":[{"delta":{"content":"Hel"},"index":0}]}"#;
        assert_eq!(line(Kind::OpenAi, piece), Some(Delta::text("Hel")));
        let reasoning = r#"data: {"choices":[{"delta":{"reasoning":"Hm"}}]}"#;
        assert_eq!(line(Kind::OpenAi, reasoning), Some(Delta::thinking("Hm")));
        let deepseek = r#"data: {"choices":[{"delta":{"reasoning_content":"So"}}]}"#;
        assert_eq!(line(Kind::OpenAi, deepseek), Some(Delta::thinking("So")));
        assert_eq!(line(Kind::OpenAi, "data: [DONE]"), Some(Delta::done()));
        assert_eq!(line(Kind::OpenAi, ": keep-alive"), None);
        assert_eq!(line(Kind::OpenAi, ""), None);
        let role = r#"data: {"choices":[{"delta":{"role":"assistant","content":""}}]}"#;
        assert_eq!(line(Kind::OpenAi, role), None);
        let error = r#"data: {"error":{"message":"model not found"}}"#;
        assert_eq!(
            line(Kind::OpenAi, error),
            Some(Delta::error("model not found".into()))
        );
    }

    #[test]
    fn lines_of_ollama() {
        let piece = r#"{"message":{"role":"assistant","content":"Hi","thinking":""},"done":false}"#;
        assert_eq!(line(Kind::Ollama, piece), Some(Delta::text("Hi")));
        let think =
            r#"{"message":{"role":"assistant","content":"","thinking":"Let me"},"done":false}"#;
        assert_eq!(line(Kind::Ollama, think), Some(Delta::thinking("Let me")));
        let end =
            r#"{"message":{"role":"assistant","content":""},"done":true,"done_reason":"stop"}"#;
        assert_eq!(line(Kind::Ollama, end), Some(Delta::done()));
        assert_eq!(
            line(Kind::Ollama, r#"{"error":"model 'x' not found"}"#),
            Some(Delta::error("model 'x' not found".into()))
        );
    }

    #[test]
    fn lines_of_the_messages_protocol() {
        let text = r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Hello"}}"#;
        assert_eq!(line(Kind::Anthropic, text), Some(Delta::text("Hello")));
        let think = r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"First"}}"#;
        assert_eq!(line(Kind::Anthropic, think), Some(Delta::thinking("First")));
        assert_eq!(line(Kind::Anthropic, "event: message_stop"), None);
        assert_eq!(
            line(Kind::Anthropic, r#"data: {"type":"message_stop"}"#),
            Some(Delta::done())
        );
        let error =
            r#"data: {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#;
        assert_eq!(
            line(Kind::Anthropic, error),
            Some(Delta::error("Overloaded".into()))
        );
        assert_eq!(line(Kind::Anthropic, r#"data: {"type":"ping"}"#), None);
    }

    #[test]
    fn answers_sent_whole() {
        let openai = r#"{"choices":[{"message":{"content":"All","reasoning_content":"Why"}}]}"#;
        assert_eq!(
            whole(Kind::OpenAi, openai),
            Delta {
                text: "All".into(),
                thinking: "Why".into(),
                ..Delta::default()
            }
        );
        let messages =
            r#"{"content":[{"type":"thinking","thinking":"Hm"},{"type":"text","text":"Yes"}]}"#;
        assert_eq!(whole(Kind::Anthropic, messages).text, "Yes");
        assert_eq!(whole(Kind::Anthropic, messages).thinking, "Hm");
        assert_eq!(error_from_body(r#"{"detail":"Not found"}"#), "Not found");
        assert_eq!(error_from_body("  Bad gateway\n"), "Bad gateway");
    }

    #[test]
    fn reasoning_between_tags_is_set_apart_even_cut() {
        let mut s = ThinkSplitter::default();
        let mut text = String::new();
        let mut thinking = String::new();
        for piece in [
            "<th",
            "ink>Let me",
            " see</th",
            "ink>\n\nThe ans",
            "wer <",
            "b>",
        ] {
            let d = s.feed(Delta::text(piece));
            text += &d.text;
            thinking += &d.thinking;
        }
        let d = s.flush();
        text += &d.text;
        thinking += &d.thinking;
        assert_eq!(thinking, "Let me see");
        assert_eq!(text, "\n\nThe answer <b>");
    }
}
