//! The providers VYRON knows: where each one is, the protocol it speaks,
//! how its models are listed, and where its key is read.

/// The protocol a provider speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `POST {base}/chat/completions`, answered in server-sent events: the
    /// protocol of OpenAI, that most providers speak.
    OpenAi,
    /// The protocol of Ollama: `POST {base}/api/chat`, answered a JSON
    /// object per line.
    Ollama,
    /// The Messages protocol of Anthropic: `POST {base}/messages`, answered
    /// in typed server-sent events.
    Anthropic,
}

/// How the models of a provider are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listing {
    /// `GET {base}/models` → `data[].id`.
    OpenAi,
    /// `GET {base}/api/tags` → `models[].name`.
    Ollama,
    /// `GET https://text.pollinations.ai/models` → `[].name`.
    Pollinations,
    /// `GET https://models.github.ai/catalog/models` → `[].id`.
    GitHub,
    /// No list: the usual models only.
    None,
}

/// A provider of the catalog.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its name in the settings: `groq`.
    pub id: &'static str,
    /// Its name for people: `Groq`.
    pub name: &'static str,
    /// Its usual address, without a final `/`.
    pub base: &'static str,
    /// The protocol it speaks.
    pub kind: Kind,
    /// How its models are listed.
    pub listing: Listing,
    /// It has a free offer (with or without a key).
    pub free: bool,
    /// It runs on this machine.
    pub local: bool,
    /// The environment variable its key is read from; empty: no key.
    pub key_variable: &'static str,
    /// The key is needed: without it, nothing can be asked.
    pub needs_key: bool,
    /// Where a key is made.
    pub key_url: &'static str,
    /// Its models when they cannot be listed.
    pub models: &'static [&'static str],
    /// The end of the names of its free models (`:free` at OpenRouter).
    pub free_suffix: &'static str,
    /// The path of the conversation, when it is not that of the protocol:
    /// empty, the address is that of the conversation.
    pub chat_path: Option<&'static str>,
    /// Headers it wants with each request.
    pub headers: &'static [(&'static str, &'static str)],
    /// The longest conversation it takes, in characters; 0: no limit
    /// known.
    pub prompt_limit: usize,
}

const fn entry(id: &'static str, name: &'static str, base: &'static str) -> Entry {
    Entry {
        id,
        name,
        base,
        kind: Kind::OpenAi,
        listing: Listing::OpenAi,
        free: false,
        local: false,
        key_variable: "",
        needs_key: true,
        key_url: "",
        models: &[],
        free_suffix: "",
        chat_path: None,
        headers: &[],
        prompt_limit: 0,
    }
}

/// The name of the provider of any server that speaks the protocol of
/// OpenAI, at the address the person gives.
pub const CUSTOM: &str = "custom";

/// Every provider, the free ones first.
pub static CATALOG: &[Entry] = &[
    Entry {
        listing: Listing::Pollinations,
        free: true,
        needs_key: false,
        chat_path: Some(""),
        // Its free offer refuses more.
        prompt_limit: 16_000,
        models: &["openai", "openai-fast"],
        ..entry(
            "pollinations",
            "Pollinations",
            "https://text.pollinations.ai/openai",
        )
    },
    Entry {
        kind: Kind::Ollama,
        listing: Listing::Ollama,
        free: true,
        local: true,
        needs_key: false,
        ..entry("ollama", "Ollama", "http://localhost:11434")
    },
    Entry {
        free: true,
        local: true,
        needs_key: false,
        ..entry("lmstudio", "LM Studio", "http://localhost:1234/v1")
    },
    Entry {
        free: true,
        free_suffix: ":free",
        key_variable: "OPENROUTER_API_KEY",
        key_url: "https://openrouter.ai/keys",
        headers: &[
            ("HTTP-Referer", "https://github.com/maxlestage/VYRON"),
            ("X-Title", "VYRON"),
        ],
        models: &[
            "qwen/qwen3-coder:free",
            "deepseek/deepseek-r1:free",
            "meta-llama/llama-3.3-70b-instruct:free",
        ],
        ..entry("openrouter", "OpenRouter", "https://openrouter.ai/api/v1")
    },
    Entry {
        free: true,
        key_variable: "GROQ_API_KEY",
        key_url: "https://console.groq.com/keys",
        models: &[
            "llama-3.3-70b-versatile",
            "openai/gpt-oss-120b",
            "qwen/qwen3-32b",
        ],
        ..entry("groq", "Groq", "https://api.groq.com/openai/v1")
    },
    Entry {
        free: true,
        key_variable: "GEMINI_API_KEY",
        key_url: "https://aistudio.google.com/apikey",
        models: &["gemini-2.5-flash", "gemini-2.5-pro"],
        ..entry(
            "gemini",
            "Google Gemini",
            "https://generativelanguage.googleapis.com/v1beta/openai",
        )
    },
    Entry {
        free: true,
        key_variable: "MISTRAL_API_KEY",
        key_url: "https://console.mistral.ai/api-keys",
        models: &[
            "mistral-small-latest",
            "devstral-small-latest",
            "mistral-large-latest",
        ],
        ..entry("mistral", "Mistral AI", "https://api.mistral.ai/v1")
    },
    Entry {
        listing: Listing::None,
        free: true,
        key_variable: "CODESTRAL_API_KEY",
        key_url: "https://console.mistral.ai/codestral",
        models: &["codestral-latest"],
        ..entry("codestral", "Codestral", "https://codestral.mistral.ai/v1")
    },
    Entry {
        free: true,
        key_variable: "CEREBRAS_API_KEY",
        key_url: "https://cloud.cerebras.ai",
        models: &["gpt-oss-120b", "qwen-3-32b", "llama-3.3-70b"],
        ..entry("cerebras", "Cerebras", "https://api.cerebras.ai/v1")
    },
    Entry {
        listing: Listing::GitHub,
        free: true,
        key_variable: "GITHUB_TOKEN",
        key_url: "https://github.com/settings/tokens",
        models: &[
            "openai/gpt-4.1",
            "openai/gpt-4.1-mini",
            "deepseek/DeepSeek-R1",
        ],
        ..entry(
            "github",
            "GitHub Models",
            "https://models.github.ai/inference",
        )
    },
    Entry {
        free: true,
        key_variable: "HF_TOKEN",
        key_url: "https://huggingface.co/settings/tokens",
        models: &["Qwen/Qwen2.5-Coder-32B-Instruct", "deepseek-ai/DeepSeek-R1"],
        ..entry(
            "huggingface",
            "Hugging Face",
            "https://router.huggingface.co/v1",
        )
    },
    Entry {
        free: true,
        key_variable: "TOGETHER_API_KEY",
        key_url: "https://api.together.ai/settings/api-keys",
        models: &["meta-llama/Llama-3.3-70B-Instruct-Turbo-Free"],
        ..entry("together", "Together AI", "https://api.together.xyz/v1")
    },
    Entry {
        free: true,
        key_variable: "NVIDIA_API_KEY",
        key_url: "https://build.nvidia.com",
        models: &["qwen/qwen2.5-coder-32b-instruct", "deepseek-ai/deepseek-r1"],
        ..entry(
            "nvidia",
            "NVIDIA NIM",
            "https://integrate.api.nvidia.com/v1",
        )
    },
    Entry {
        free: true,
        key_variable: "SAMBANOVA_API_KEY",
        key_url: "https://cloud.sambanova.ai/apis",
        models: &["Meta-Llama-3.3-70B-Instruct", "DeepSeek-R1"],
        ..entry("sambanova", "SambaNova", "https://api.sambanova.ai/v1")
    },
    Entry {
        listing: Listing::None,
        free: true,
        key_variable: "COHERE_API_KEY",
        key_url: "https://dashboard.cohere.com/api-keys",
        models: &["command-a-03-2025", "command-r-plus"],
        ..entry("cohere", "Cohere", "https://api.cohere.ai/compatibility/v1")
    },
    Entry {
        kind: Kind::Ollama,
        listing: Listing::Ollama,
        key_variable: "OLLAMA_API_KEY",
        key_url: "https://ollama.com/settings/keys",
        models: &["gpt-oss:120b"],
        ..entry("ollama-cloud", "Ollama Cloud", "https://ollama.com")
    },
    Entry {
        kind: Kind::Anthropic,
        key_variable: "ANTHROPIC_API_KEY",
        key_url: "https://console.anthropic.com/settings/keys",
        ..entry("anthropic", "Anthropic", "https://api.anthropic.com/v1")
    },
    Entry {
        key_variable: "OPENAI_API_KEY",
        key_url: "https://platform.openai.com/api-keys",
        models: &["gpt-5", "gpt-5-mini"],
        ..entry("openai", "OpenAI", "https://api.openai.com/v1")
    },
    Entry {
        key_variable: "DEEPSEEK_API_KEY",
        key_url: "https://platform.deepseek.com/api_keys",
        models: &["deepseek-chat", "deepseek-reasoner"],
        ..entry("deepseek", "DeepSeek", "https://api.deepseek.com/v1")
    },
    Entry {
        key_variable: "XAI_API_KEY",
        key_url: "https://console.x.ai",
        models: &["grok-4", "grok-3-mini"],
        ..entry("xai", "xAI", "https://api.x.ai/v1")
    },
    Entry {
        listing: Listing::None,
        key_variable: "PERPLEXITY_API_KEY",
        key_url: "https://www.perplexity.ai/settings/api",
        models: &["sonar", "sonar-pro", "sonar-reasoning"],
        ..entry("perplexity", "Perplexity", "https://api.perplexity.ai")
    },
    Entry {
        needs_key: false,
        key_variable: "VYRON_AI_KEY",
        ..entry(CUSTOM, "OpenAI-compatible", "http://localhost:8080/v1")
    },
];

/// The provider of this name; the first of the catalog for a name it does
/// not know.
pub fn find(id: &str) -> &'static Entry {
    CATALOG.iter().find(|e| e.id == id).unwrap_or(&CATALOG[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_holds_together() {
        let mut ids: Vec<&str> = CATALOG.iter().map(|e| e.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), CATALOG.len(), "a name is used twice");
        for e in CATALOG {
            assert!(!e.base.ends_with('/'), "{}", e.id);
            assert!(e.base.starts_with("http"), "{}", e.id);
            assert_eq!(
                e.needs_key,
                !e.key_variable.is_empty() && e.id != CUSTOM,
                "{}",
                e.id
            );
            assert!(
                e.listing != Listing::None || !e.models.is_empty(),
                "{}",
                e.id
            );
        }
        assert_eq!(find("groq").name, "Groq");
        assert_eq!(find("nobody").id, "pollinations");
    }
}
