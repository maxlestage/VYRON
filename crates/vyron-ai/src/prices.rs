//! What models cost, in dollars per million tokens, to tell what an answer
//! cost. OpenRouter gives its prices with its models; for the others, the
//! public prices below, read on 8 November 2026.

/// The price of a model, in dollars per million tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Price {
    /// For the tokens sent.
    pub input: f64,
    /// For the tokens received.
    pub output: f64,
}

impl Price {
    /// What `input` tokens sent and `output` received cost.
    pub fn cost(&self, input: u64, output: u64) -> f64 {
        (input as f64 * self.input + output as f64 * self.output) / 1e6
    }
}

const fn p(input: f64, output: f64) -> Price {
    Price { input, output }
}

/// The models of the Messages protocol, by family and version.
const MESSAGES: &[(&str, Price)] = &[
    ("fable-5-1", p(10.0, 50.0)),
    ("fable-5", p(10.0, 50.0)),
    ("opus-5-5", p(4.0, 20.0)),
    ("opus-5", p(5.0, 25.0)),
    ("opus-4-8", p(5.0, 25.0)),
    ("opus-4-7", p(5.0, 25.0)),
    ("opus-4-6", p(5.0, 25.0)),
    ("sonnet-5-5", p(2.0, 10.0)),
    ("sonnet-5", p(2.0, 10.0)),
    ("sonnet-4-6", p(3.0, 15.0)),
    ("haiku-5-5", p(0.10, 0.50)),
    ("haiku-4-5", p(1.0, 5.0)),
];

/// Ollama Cloud, at day rate.
const OLLAMA_CLOUD: &[(&str, Price)] = &[
    ("beam", p(0.125, 0.40)),
    ("deepseek-v4.1-flash", p(0.30, 1.20)),
    ("deepseek-v4-pro", p(1.32, 3.96)),
    ("gemma4", p(0.14, 0.40)),
    ("glm-5.3", p(1.40, 4.40)),
    ("glm-5.3-flash", p(0.15, 0.50)),
    ("glm-5.2", p(1.40, 4.40)),
    ("gpt-oss:120b", p(0.15, 0.60)),
    ("gpt-oss:20b", p(0.07, 0.30)),
    ("kimi-k3.1-pro", p(2.0, 10.0)),
    ("kimi-k3", p(3.0, 15.0)),
    ("kimi-k2.7-code", p(0.95, 4.0)),
    ("kimi-k2.6", p(0.95, 4.0)),
    ("mimo-v2.6-flash", p(0.14, 0.28)),
    ("mimo-v2.6-pro", p(0.435, 0.87)),
    ("minimax-m3.1-flash", p(0.15, 0.60)),
    ("minimax-m3", p(0.60, 2.40)),
    ("minimax-m2.7", p(0.30, 1.20)),
    ("mistral-large-4", p(0.70, 2.10)),
    ("mistral-large-3", p(0.50, 1.50)),
    ("muse-spark-open", p(1.25, 4.25)),
    ("nemotron-3-nano", p(0.06, 0.24)),
    ("nemotron-3-super", p(0.015, 0.60)),
    ("nemotron-3-ultra", p(0.10, 3.0)),
];

fn find(table: &[(&str, Price)], name: &str) -> Option<Price> {
    table.iter().find(|(n, _)| *n == name).map(|(_, p)| *p)
}

/// The price of a model of a provider, when it is known.
pub fn price(provider: &str, model: &str) -> Option<Price> {
    let m = model.to_lowercase();
    match provider {
        "anthropic" => {
            // `…-opus-4-7`, `…-opus-4-7-20260101`: the family and version.
            let at = ["fable-", "opus-", "sonnet-", "haiku-"]
                .iter()
                .find_map(|f| m.find(f))?;
            let mut name = &m[at..];
            loop {
                if let Some(p) = find(MESSAGES, name) {
                    return Some(p);
                }
                name = &name[..name.rfind('-')?];
            }
        }
        "ollama-cloud" => {
            let m = m.trim_end_matches("-cloud");
            find(OLLAMA_CLOUD, m).or_else(|| find(OLLAMA_CLOUD, m.split(':').next()?))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_by_name() {
        assert_eq!(price("anthropic", "x-opus-4-7"), Some(p(5.0, 25.0)));
        assert_eq!(
            price("anthropic", "x-sonnet-5-5-20261001"),
            Some(p(2.0, 10.0))
        );
        assert_eq!(price("anthropic", "x-opus-3"), None);
        assert_eq!(price("ollama-cloud", "gpt-oss:120b"), Some(p(0.15, 0.60)));
        assert_eq!(price("ollama-cloud", "kimi-k3:latest"), Some(p(3.0, 15.0)));
        assert_eq!(price("groq", "anything"), None);
        let cost = p(2.0, 10.0).cost(1_000_000, 100_000);
        assert!((cost - 3.0).abs() < 1e-9);
    }
}
