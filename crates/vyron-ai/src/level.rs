//! How much the model thinks before it answers, and how each provider is
//! told: `output_config.effort` in the Messages protocol, `reasoning_effort`
//! for OpenAI, Gemini, Groq…, `reasoning` at OpenRouter, `think` for Ollama.
//! A model with no such setting gets nothing: the level then only plays on
//! the length of the answer, and on a hint in the instructions.

use crate::catalog::{Entry, Kind};
use serde_json::{Map, Value, json};

/// How much the model thinks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Level {
    /// Quick, direct answers.
    Low,
    /// The balance between speed and care.
    #[default]
    Medium,
    /// The model thinks more: code, analysis, hard problems.
    High,
    /// More still.
    Extra,
    /// All the model has, when being right matters more than the cost.
    Max,
}

impl Level {
    /// Every level, from the quickest.
    pub const ALL: [Level; 5] = [
        Level::Low,
        Level::Medium,
        Level::High,
        Level::Extra,
        Level::Max,
    ];

    /// Its name in the settings.
    pub fn id(self) -> &'static str {
        match self {
            Level::Low => "low",
            Level::Medium => "medium",
            Level::High => "high",
            Level::Extra => "extra",
            Level::Max => "max",
        }
    }

    /// The level of this name, if there is one.
    pub fn parse(id: &str) -> Option<Level> {
        Level::ALL.into_iter().find(|l| l.id() == id)
    }

    /// Its place in [`Level::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }

    /// `reasoning_effort` of the protocol of OpenAI.
    fn effort(self) -> &'static str {
        match self {
            Level::Low => "low",
            Level::Medium => "medium",
            _ => "high",
        }
    }

    /// `output_config.effort` of the Messages protocol.
    fn messages_effort(self) -> &'static str {
        match self {
            Level::Low => "low",
            Level::Medium => "medium",
            Level::High => "high",
            Level::Extra => "xhigh",
            Level::Max => "max",
        }
    }

    /// The longest answer, in tokens.
    pub fn max_tokens(self) -> u32 {
        match self {
            Level::Low => 4096,
            Level::Medium => 8192,
            Level::High => 32_000,
            Level::Extra => 48_000,
            Level::Max => 64_000,
        }
    }
}

/// The version of a model of the Messages protocol, read from its name
/// (`…-opus-4-6`, `…-sonnet-5`); not for a dated name.
fn messages_version(model: &str) -> Option<(u32, u32)> {
    for family in ["opus-", "sonnet-", "haiku-", "fable-", "mythos-"] {
        let Some(at) = model.find(family) else {
            continue;
        };
        let mut parts = model[at + family.len()..].split('-');
        let major: u32 = parts.next()?.parse().ok()?;
        let minor = match parts.next() {
            Some(p) if p.len() <= 2 => p.parse().ok()?,
            _ => 0,
        };
        return Some((major, minor));
    }
    None
}

/// Models of Ollama that think when asked.
const OLLAMA_THINKERS: [&str; 17] = [
    "qwen3",
    "deepseek-r1",
    "deepseek-v3.1",
    "deepseek-v3.2",
    "deepseek-v4",
    "magistral",
    "glm-5",
    "kimi-k2.6",
    "kimi-k2.7",
    "kimi-k3",
    "minimax-m3",
    "mimo",
    "nemotron-3",
    "muse",
    "beam",
    "mistral-large-4",
    "gemma4",
];

/// What tells this provider how much its model should think: empty when
/// the model has no such setting.
pub fn reasoning(entry: &Entry, model: &str, level: Level) -> Map<String, Value> {
    let m = model.to_lowercase();
    let value = match entry.kind {
        Kind::Anthropic => match messages_version(&m) {
            // Effort and adaptive thinking: from version 4.6.
            Some((major, minor)) if major > 4 || (major == 4 && minor >= 6) => {
                // « Extra » came with 4.7.
                let effort = if level == Level::Extra && (major, minor) == (4, 6) {
                    "high"
                } else {
                    level.messages_effort()
                };
                json!({
                    "thinking": { "type": "adaptive", "display": "summarized" },
                    "output_config": { "effort": effort },
                })
            }
            _ => Value::Null,
        },
        Kind::Ollama => {
            if m.contains("gpt-oss") {
                json!({ "think": level.effort() })
            } else if OLLAMA_THINKERS.iter().any(|t| m.contains(t)) {
                json!({ "think": level != Level::Low })
            } else {
                Value::Null
            }
        }
        Kind::OpenAi => match entry.id {
            "openrouter" => json!({ "reasoning": { "effort": level.effort() } }),
            _ if m.contains("gpt-oss") => json!({ "reasoning_effort": level.effort() }),
            // Its free model thinks before it writes, but each answer is
            // short: thinking less leaves room for the text.
            "pollinations" => json!({
                "reasoning_effort": if level <= Level::Medium { "low" } else { "medium" }
            }),
            "openai"
                if m.starts_with("gpt-5")
                    || m.starts_with("o1")
                    || m.starts_with("o3")
                    || m.starts_with("o4") =>
            {
                json!({ "reasoning_effort": level.effort() })
            }
            "gemini"
                if m.contains("gemini-2.5")
                    || m.strip_prefix("gemini-")
                        .and_then(|r| r.chars().next())
                        .is_some_and(|c| ('3'..='9').contains(&c)) =>
            {
                json!({ "reasoning_effort": level.effort() })
            }
            "groq" if m.contains("qwen3") => json!({
                "reasoning_effort": if level == Level::Low { "none" } else { "default" }
            }),
            "xai" if m.contains("grok-3-mini") => json!({
                "reasoning_effort": if level >= Level::High { "high" } else { "low" }
            }),
            _ => Value::Null,
        },
    };
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::find;

    #[test]
    fn levels_by_name() {
        for l in Level::ALL {
            assert_eq!(Level::parse(l.id()), Some(l));
            assert_eq!(Level::ALL[l.index()], l);
        }
        assert_eq!(Level::parse("loud"), None);
    }

    #[test]
    fn each_provider_is_told_its_way() {
        let r = reasoning(find("anthropic"), "x-opus-4-7", Level::Extra);
        assert_eq!(r["output_config"]["effort"], "xhigh");
        assert_eq!(r["thinking"]["type"], "adaptive");
        let r = reasoning(find("anthropic"), "x-sonnet-4-6", Level::Extra);
        assert_eq!(r["output_config"]["effort"], "high");
        assert!(reasoning(find("anthropic"), "x-sonnet-4-5", Level::High).is_empty());
        assert!(reasoning(find("anthropic"), "x-opus-4-20250514", Level::High).is_empty());
        assert_eq!(
            reasoning(find("anthropic"), "x-haiku-5", Level::Max)["output_config"]["effort"],
            "max"
        );

        assert_eq!(
            reasoning(find("ollama"), "qwen3:8b", Level::Low)["think"],
            false
        );
        assert_eq!(
            reasoning(find("ollama"), "gpt-oss:20b", Level::Max)["think"],
            "high"
        );
        assert!(reasoning(find("ollama"), "llama3.2", Level::High).is_empty());

        assert_eq!(
            reasoning(find("openrouter"), "any", Level::Low)["reasoning"]["effort"],
            "low"
        );
        assert_eq!(
            reasoning(find("pollinations"), "openai", Level::Max)["reasoning_effort"],
            "medium"
        );
        assert_eq!(
            reasoning(find("openai"), "gpt-5-mini", Level::High)["reasoning_effort"],
            "high"
        );
        assert!(reasoning(find("openai"), "gpt-4.1", Level::High).is_empty());
        assert_eq!(
            reasoning(find("gemini"), "gemini-3-pro", Level::Medium)["reasoning_effort"],
            "medium"
        );
        assert!(reasoning(find("gemini"), "gemini-2.0-flash", Level::High).is_empty());
        assert_eq!(
            reasoning(find("groq"), "qwen/qwen3-32b", Level::Low)["reasoning_effort"],
            "none"
        );
        assert!(reasoning(find("mistral"), "mistral-small-latest", Level::Max).is_empty());
    }
}
