//! The assistant of VYRON: a conversation with a language model.
//!
//! The model is wherever the person wants it: free and without a key
//! (Pollinations), on their own machine (Ollama, LM Studio…), or at one of
//! the providers of the [catalog](CATALOG). Three protocols are spoken: that
//! of OpenAI, that most providers speak, that of Ollama, and the Messages
//! protocol of Anthropic. The answer comes back as it is written, a piece at
//! a time, with the reasoning of the models that think set apart from it.
//!
//! Nothing here runs by itself: a conversation is sent only when asked, and
//! only once its secrets are masked: see [`Outgoing`].

mod catalog;
mod level;
mod outgoing;
mod parse;
mod prices;

pub use catalog::{CATALOG, CUSTOM, Entry, Kind, Listing, find};
pub use level::{Level, reasoning};
pub use outgoing::{Outgoing, OutgoingTexts};
pub use parse::{Delta, ThinkSplitter, error_from_body, error_message};
pub use prices::{Price, price};

use serde_json::{Map, Value, json};
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Where the model is, and how to reach it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    /// The provider, in the catalog.
    pub entry: &'static Entry,
    /// Its address, without a final `/`: the usual one, or that the person
    /// gave.
    pub endpoint: String,
    /// The name of the model, as the provider knows it.
    pub model: String,
    /// The key, if the provider asks for one.
    pub key: Option<String>,
    /// How much the model thinks.
    pub level: Level,
}

impl Provider {
    /// The provider of this entry, at its usual address.
    pub fn new(entry: &'static Entry) -> Provider {
        Provider {
            entry,
            endpoint: entry.base.to_owned(),
            model: String::new(),
            key: None,
            level: Level::default(),
        }
    }

    /// Whether the model is told how much to think, by a setting of its
    /// own (else the level only plays on the length of the answer).
    pub fn thinks_natively(&self) -> bool {
        !reasoning(self.entry, &self.model, self.level).is_empty()
    }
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
    /// The next piece of the reasoning of the model.
    Thinking(String),
    /// The tokens the provider counted for the answer: sent, received.
    Usage(u64, u64),
    /// The answer is complete.
    Done,
    /// It went wrong: why, in a sentence.
    Error(String),
}

/// A model a provider offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// Its name.
    pub id: String,
    /// It costs nothing.
    pub free: bool,
    /// Its size on the disk, in bytes, for one of this machine.
    pub size: Option<u64>,
    /// More about it: its context, what it is.
    pub detail: Option<String>,
    /// What it costs, when it is known.
    pub price: Option<Price>,
}

/// The usual models of a provider, when they cannot be listed.
pub fn usual_models(entry: &Entry) -> Vec<Model> {
    entry
        .models
        .iter()
        .map(|id| Model {
            id: (*id).to_owned(),
            free: entry.free,
            size: None,
            detail: None,
            price: price(entry.id, id),
        })
        .collect()
}

/// The messages of the Messages protocol: turns that alternate, the first
/// from the person.
fn alternate(messages: &[Message]) -> Vec<Value> {
    let mut out: Vec<(Role, String)> = Vec::new();
    for m in messages.iter().filter(|m| m.role != Role::System) {
        if m.content.trim().is_empty() {
            continue;
        }
        match out.last_mut() {
            Some((role, content)) if *role == m.role => {
                content.push_str("\n\n");
                content.push_str(&m.content);
            }
            _ => out.push((m.role, m.content.clone())),
        }
    }
    if out.first().is_some_and(|(r, _)| *r != Role::User) {
        out.insert(0, (Role::User, "…".to_owned()));
    }
    out.into_iter()
        .map(|(role, content)| json!({ "role": role.name(), "content": content }))
        .collect()
}

/// A number that changes at each call, for the providers that would answer
/// the same request from their cache.
fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64 % (1 << 31))
}

/// The body of the request for a conversation; `think`: with the setting
/// of how much the model thinks.
fn request_body(provider: &Provider, messages: &Outgoing, think: bool) -> Value {
    let messages = messages.messages();
    let entry = provider.entry;
    let extra = if think {
        reasoning(entry, &provider.model, provider.level)
    } else {
        Map::new()
    };
    let all = || -> Vec<Value> {
        messages
            .iter()
            .map(|m| json!({ "role": m.role.name(), "content": m.content }))
            .collect()
    };
    let mut body = match entry.kind {
        Kind::Anthropic => {
            let system: Vec<&str> = messages
                .iter()
                .filter(|m| m.role == Role::System)
                .map(|m| m.content.as_str())
                .collect();
            let mut body = json!({
                "model": provider.model,
                "max_tokens": if think { provider.level.max_tokens() } else { 8192 },
                "messages": alternate(messages),
                "stream": true,
            });
            if !system.is_empty() {
                body["system"] = Value::String(system.join("\n\n"));
            }
            if think {
                // The conversation already sent is read again faster.
                body["cache_control"] = json!({ "type": "ephemeral" });
            }
            body
        }
        Kind::Ollama => json!({
            "model": provider.model,
            "messages": all(),
            "stream": true,
        }),
        Kind::OpenAi => {
            let mut body = json!({
                "model": provider.model,
                "messages": all(),
                "stream": true,
            });
            if ["openai", "deepseek", "together", "xai"].contains(&entry.id) {
                body["stream_options"] = json!({ "include_usage": true });
            }
            if entry.id == "openrouter" {
                body["usage"] = json!({ "include": true });
            }
            if entry.id == "pollinations" {
                // A new seed, or a question asked again gets the same answer
                // from its cache; and the conversation stays out of its
                // public feed.
                body["seed"] = json!(seed());
                body["private"] = json!(true);
            }
            body
        }
    };
    if let Value::Object(map) = &mut body {
        map.extend(extra);
    }
    body
}

/// The address of a path of the provider.
fn url(endpoint: &str, path: &str) -> String {
    format!("{}/{path}", endpoint.trim().trim_end_matches('/'))
}

/// The address of the conversation.
fn chat_url(provider: &Provider) -> String {
    let base = provider.endpoint.trim().trim_end_matches('/');
    match provider.entry.chat_path {
        Some(path) => format!("{base}{path}"),
        None => match provider.entry.kind {
            Kind::OpenAi => url(base, "chat/completions"),
            Kind::Ollama => url(base, "api/chat"),
            Kind::Anthropic => url(base, "messages"),
        },
    }
}

/// Whether what is sent to this model stays on this computer: a program made
/// to run models here, and not one that Ollama passes on to its cloud.
pub fn stays_here(p: &Provider) -> bool {
    p.entry.local && is_local(&p.endpoint) && !in_ollama_cloud(p)
}

/// The model taken in a list when the person chose none: the first, but one
/// that stays on this computer before one Ollama passes on to its cloud.
pub fn first_model(entry: &'static Entry, list: &[Model]) -> Option<String> {
    let mut p = Provider::new(entry);
    let here = list.iter().find(|m| {
        p.model.clone_from(&m.id);
        !in_ollama_cloud(&p)
    });
    here.or(list.first()).map(|m| m.id.clone())
}

/// Gives `provider` a model when the person chose none ([`first_model`]):
/// whether it has one now. Asks the provider for its list: not on the thread
/// of a window.
pub fn choose_model(provider: &mut Provider) -> bool {
    if provider.model.trim().is_empty() {
        let mut list = models(provider).unwrap_or_default();
        if list.is_empty() {
            list = usual_models(provider.entry);
        }
        provider.model = first_model(provider.entry, &list).unwrap_or_default();
    }
    !provider.model.is_empty()
}

/// Whether Ollama runs this model on its own servers (`gpt-oss:120b-cloud`).
pub fn in_ollama_cloud(p: &Provider) -> bool {
    let model = p.model.trim();
    p.entry.id == "ollama" && (model.ends_with("-cloud") || model.ends_with(":cloud"))
}

/// Whether an address is on this machine.
pub fn is_local(endpoint: &str) -> bool {
    let rest = endpoint
        .trim()
        .split_once("://")
        .map_or(endpoint, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // A name of a person before the host is not the host.
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.rsplit_once(':').map_or(host, |(h, _)| h),
    };
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// `response`: how long to wait for the answer to begin; `body`: for all
/// of it (none for an answer streamed, which takes the time it takes).
fn agent(endpoint: &str, response: Duration, body: Option<Duration>) -> ureq::Agent {
    vyron_net::Client::new(vyron_net::Wait::Stream {
        first: response,
        whole: body,
    })
    // A model on this machine is reached directly, whatever proxy is set.
    .direct(is_local(endpoint))
    .agent()
}

/// Whether a key may go to `endpoint`: anywhere but over plain http to
/// another computer, where anyone on the way reads it.
fn key_may_go_to(endpoint: &str) -> bool {
    let endpoint = endpoint.trim();
    let scheme = endpoint
        .split_once("://")
        .map_or("", |(scheme, _)| scheme)
        .to_ascii_lowercase();
    scheme != "http" || is_local(endpoint)
}

/// The headers of a request to the provider; an error when its key would
/// go in clear to another computer.
fn headers(provider: &Provider) -> Result<Vec<(&'static str, String)>, String> {
    let mut out: Vec<(&'static str, String)> = provider
        .entry
        .headers
        .iter()
        .map(|(k, v)| (*k, (*v).to_owned()))
        .collect();
    let key = provider.key.as_deref().filter(|k| !k.is_empty());
    if key.is_some() && !key_may_go_to(&provider.endpoint) {
        return Err(format!(
            "{}: the key is never sent in clear (http) to another computer; use an https address",
            provider.endpoint.trim()
        ));
    }
    if provider.entry.kind == Kind::Anthropic {
        out.push(("anthropic-version", "2023-06-01".to_owned()));
        if let Some(key) = key {
            out.push(("x-api-key", key.to_owned()));
        }
    } else if let Some(key) = key {
        out.push(("Authorization", format!("Bearer {key}")));
    }
    Ok(out)
}

/// Why a request could not be sent, in a sentence.
fn unreachable(endpoint: &str, error: &ureq::Error) -> String {
    format!("{endpoint}: {error}")
}

/// Statuses after which the request is sent again, a little later.
const RETRY: [u16; 7] = [408, 429, 500, 502, 503, 504, 529];

/// How long to wait before sending again: what the provider asks, within
/// reason, or a little more at each attempt.
fn retry_delay(attempt: u32, retry_after: Option<&str>) -> Duration {
    match retry_after.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(seconds) => Duration::from_secs(seconds.clamp(1, 20)),
        None => Duration::from_secs(2 * u64::from(attempt)),
    }
}

/// Waits, unless cancelled meanwhile: whether to go on.
fn wait(delay: Duration, cancel: &AtomicBool) -> bool {
    let end = std::time::Instant::now() + delay;
    while std::time::Instant::now() < end {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    !cancel.load(Ordering::Relaxed)
}

/// Sends a conversation and hands each piece of the answer to `on_event`
/// as it comes, until it is complete, fails, or `cancel` is set. Blocks:
/// run it on a thread of its own.
///
/// A provider that refuses the setting of how much to think is asked again
/// without it; a busy one, a little later, twice at most.
pub fn stream(
    provider: &Provider,
    messages: &Outgoing,
    cancel: &AtomicBool,
    mut on_event: impl FnMut(Event),
) {
    let kind = provider.entry.kind;
    // A local model may first have to be loaded.
    let wait_for = if is_local(&provider.endpoint) {
        600
    } else {
        120
    };
    let headers = match headers(provider) {
        Ok(headers) => headers,
        Err(e) => {
            on_event(Event::Error(e));
            return;
        }
    };
    let agent = agent(&provider.endpoint, Duration::from_secs(wait_for), None);
    let send = |think: bool| {
        let mut request = agent
            .post(chat_url(provider))
            .header("Content-Type", "application/json");
        for (name, value) in &headers {
            request = request.header(*name, value);
        }
        request.send(request_body(provider, messages, think).to_string())
    };
    let mut think = true;
    let mut attempt = 0;
    let mut response = loop {
        let response = match send(think) {
            Ok(r) => r,
            Err(e) => {
                on_event(Event::Error(unreachable(&provider.endpoint, &e)));
                return;
            }
        };
        let status = response.status().as_u16();
        if (status == 400 || status == 422)
            && think
            && (kind == Kind::Anthropic || provider.thinks_natively())
        {
            think = false;
            continue;
        }
        if RETRY.contains(&status) && attempt < 2 {
            attempt += 1;
            let after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok());
            if !wait(retry_delay(attempt, after), cancel) {
                return;
            }
            continue;
        }
        break response;
    };
    if cancel.load(Ordering::Relaxed) {
        return;
    }
    let status = response.status();
    if !status.is_success() {
        let text = response.body_mut().read_to_string().unwrap_or_default();
        on_event(Event::Error(format!(
            "{} — {}",
            status.as_u16(),
            error_from_body(&text)
        )));
        return;
    }
    let mut splitter = ThinkSplitter::default();
    let mut usage: Option<(u64, u64)> = None;
    let mut count = |delta: &Delta| {
        if let Some((i, o)) = delta.usage {
            let (ti, to) = usage.get_or_insert((0, 0));
            // OpenAI-like counts come once, whole; the Messages protocol
            // sends what was sent, then what was received.
            *ti = (*ti).max(i);
            *to = (*to).max(o);
        }
    };
    let emit = |delta: Delta, on_event: &mut dyn FnMut(Event)| {
        if !delta.thinking.is_empty() {
            on_event(Event::Thinking(delta.thinking));
        }
        if !delta.text.is_empty() {
            on_event(Event::Text(delta.text));
        }
    };
    let whole = kind != Kind::Ollama
        && response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("application/json"));
    // Some servers answer whole, whatever was asked.
    if whole {
        let text = response.body_mut().read_to_string().unwrap_or_default();
        let delta = parse::whole(kind, &text);
        if let Some(error) = delta.error {
            on_event(Event::Error(error));
            return;
        }
        count(&delta);
        let delta = splitter.feed(delta);
        emit(delta, &mut on_event);
        emit(splitter.flush(), &mut on_event);
        if let Some((i, o)) = usage {
            on_event(Event::Usage(i, o));
        }
        on_event(Event::Done);
        return;
    }
    let reader = BufReader::new(response.body_mut().as_reader());
    for line in reader.lines() {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        match line {
            Ok(line) => {
                let Some(delta) = parse::line(kind, &line) else {
                    continue;
                };
                if let Some(error) = delta.error {
                    on_event(Event::Error(error));
                    return;
                }
                let done = delta.done;
                count(&delta);
                emit(splitter.feed(delta), &mut on_event);
                if done {
                    break;
                }
            }
            Err(e) => {
                on_event(Event::Error(e.to_string()));
                return;
            }
        }
    }
    // A count that comes after the end (OpenAI sends it last).
    emit(splitter.flush(), &mut on_event);
    if let Some((i, o)) = usage {
        on_event(Event::Usage(i, o));
    }
    on_event(Event::Done);
}

/// Whether a provider can have models of embeddings: its protocol has them,
/// and its address is not that of the conversation alone.
pub fn embeds(entry: &Entry) -> bool {
    entry.kind != Kind::Anthropic && entry.chat_path != Some("")
}

/// The vectors of texts, by the model of embeddings of the provider
/// (`provider.model`): one a text, in their order. Providers that speak
/// the protocol of OpenAI answer at `embeddings`, Ollama at `api/embed`;
/// the Messages protocol has none.
pub fn embed(provider: &Provider, texts: &OutgoingTexts) -> Result<Vec<Vec<f32>>, String> {
    let address = match provider.entry.kind {
        Kind::OpenAi => url(&provider.endpoint, "embeddings"),
        Kind::Ollama => url(&provider.endpoint, "api/embed"),
        Kind::Anthropic => return Err(format!("{} gives no embeddings", provider.entry.name)),
    };
    let texts = texts.texts();
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let time = Duration::from_secs(if is_local(&provider.endpoint) {
        300
    } else {
        60
    });
    let mut request = agent(&address, time, Some(time))
        .post(&address)
        .header("Content-Type", "application/json");
    for (name, value) in headers(provider)? {
        request = request.header(name, value);
    }
    let body = json!({ "model": provider.model, "input": texts });
    let mut response = request
        .send(body.to_string())
        .map_err(|e| unreachable(&address, &e))?;
    let status = response.status();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("{} — {}", status.as_u16(), error_from_body(&text)));
    }
    let value: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if let Some(message) = error_message(&value) {
        return Err(message);
    }
    let vector = |v: &Value| -> Option<Vec<f32>> {
        v.as_array()?
            .iter()
            .map(|x| x.as_f64().map(|f| f as f32))
            .collect()
    };
    let vectors: Option<Vec<Vec<f32>>> = match value.get("embeddings") {
        // Ollama: in the order of the texts.
        Some(list) => list.as_array().and_then(|l| l.iter().map(vector).collect()),
        // OpenAI: each with its index.
        None => value
            .get("data")
            .and_then(Value::as_array)
            .and_then(|data| {
                let mut indexed: Vec<(u64, Vec<f32>)> = data
                    .iter()
                    .enumerate()
                    .map(|(i, d)| {
                        let index = d.get("index").and_then(Value::as_u64).unwrap_or(i as u64);
                        Some((index, vector(d.get("embedding")?)?))
                    })
                    .collect::<Option<_>>()?;
                indexed.sort_by_key(|(i, _)| *i);
                Some(indexed.into_iter().map(|(_, v)| v).collect())
            }),
    };
    match vectors {
        Some(v) if v.len() == texts.len() => Ok(v),
        _ => Err("the answer holds no embeddings for these texts".into()),
    }
}

/// The models a provider offers, read from it; the free ones first.
pub fn models(provider: &Provider) -> Result<Vec<Model>, String> {
    let entry = provider.entry;
    let address = match entry.listing {
        Listing::None => return Ok(usual_models(entry)),
        Listing::OpenAi if entry.kind == Kind::Anthropic => {
            url(&provider.endpoint, "models?limit=1000")
        }
        Listing::OpenAi => url(&provider.endpoint, "models"),
        Listing::Ollama => url(&provider.endpoint, "api/tags"),
        Listing::Pollinations => "https://text.pollinations.ai/models".to_owned(),
        Listing::GitHub => "https://models.github.ai/catalog/models".to_owned(),
    };
    let time = Duration::from_secs(15);
    let mut request = agent(&address, time, Some(time)).get(&address);
    if entry.listing != Listing::Pollinations {
        for (name, value) in headers(provider)? {
            request = request.header(name, value);
        }
    }
    let mut response = request.call().map_err(|e| unreachable(&address, &e))?;
    let status = response.status();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("{} — {}", status.as_u16(), error_from_body(&text)));
    }
    let value: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if let Some(message) = error_message(&value) {
        return Err(message);
    }
    let list = match &value {
        Value::Array(list) => list.as_slice(),
        _ => value
            .get("data")
            .or_else(|| value.get("models"))
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice),
    };
    let text_of = |m: &Value, key: &str| m.get(key).and_then(Value::as_str).map(str::to_owned);
    let mut out: Vec<Model> = list
        .iter()
        .filter_map(|m| {
            let id = match entry.listing {
                Listing::Ollama | Listing::Pollinations => {
                    text_of(m, "name").or_else(|| text_of(m, "model"))
                }
                _ => text_of(m, "id").or_else(|| text_of(m, "name")),
            }
            .or_else(|| m.as_str().map(str::to_owned))?;
            let id = id.strip_prefix("models/").unwrap_or(&id).to_owned();
            let priced_nothing = m.get("pricing").is_some_and(|p| {
                ["prompt", "completion"]
                    .iter()
                    .all(|k| p.get(k).and_then(Value::as_str) == Some("0"))
            });
            let free = if entry.free_suffix.is_empty() {
                entry.free
            } else {
                id.ends_with(entry.free_suffix) || priced_nothing
            };
            let size = m.get("size").and_then(Value::as_u64);
            let size = size.filter(|_| entry.local && entry.listing == Listing::Ollama);
            let detail = match entry.listing {
                Listing::Ollama if entry.local => None,
                Listing::Pollinations => text_of(m, "description"),
                Listing::GitHub => text_of(m, "publisher"),
                _ => m
                    .get("context_length")
                    .and_then(Value::as_u64)
                    .map(|n| format!("{}k tokens", n / 1000)),
            };
            // OpenRouter gives its prices per token.
            let per_token = |k: &str| {
                m.get("pricing")?
                    .get(k)?
                    .as_str()?
                    .parse::<f64>()
                    .ok()
                    .map(|v| v * 1e6)
            };
            let price = match (per_token("prompt"), per_token("completion")) {
                (Some(input), Some(output)) => Some(Price { input, output }),
                _ => price(entry.id, &id),
            };
            Some(Model {
                id,
                free,
                size,
                detail,
                price,
            })
        })
        .collect();
    // On this machine, the order of Ollama: the last used first.
    if !entry.local {
        out.sort_by(|a, b| b.free.cmp(&a.free).then_with(|| a.id.cmp(&b.id)));
    }
    out.dedup_by(|a, b| a.id == b.id);
    Ok(out)
}

/// Downloads a model into Ollama, handing its progress to `on_progress`:
/// what it does, and how much is done (from 0 to 1, when it is known).
/// Blocks: run it on a thread of its own.
pub fn ollama_pull(
    provider: &Provider,
    model: &str,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(&str, Option<f32>),
) -> Result<(), String> {
    let address = url(&provider.endpoint, "api/pull");
    let mut request = agent(&address, Duration::from_secs(60), None).post(&address);
    for (name, value) in headers(provider)? {
        request = request.header(name, value);
    }
    let mut response = request
        .header("Content-Type", "application/json")
        .send(json!({ "model": model, "stream": true }).to_string())
        .map_err(|e| unreachable(&provider.endpoint, &e))?;
    let status = response.status();
    if !status.is_success() {
        let text = response.body_mut().read_to_string().unwrap_or_default();
        return Err(format!("{} — {}", status.as_u16(), error_from_body(&text)));
    }
    let reader = BufReader::new(response.body_mut().as_reader());
    for line in reader.lines() {
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        let line = line.map_err(|e| e.to_string())?;
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(error) = value.get("error") {
            return Err(error
                .as_str()
                .map_or_else(|| error.to_string(), str::to_owned));
        }
        let n = |k: &str| value.get(k).and_then(Value::as_f64);
        let done = match (n("completed"), n("total")) {
            (Some(c), Some(t)) if t > 0.0 => Some((c / t) as f32),
            _ => None,
        };
        let what = value
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default();
        on_progress(what, done);
    }
    Ok(())
}

/// Removes a model from Ollama.
pub fn ollama_delete(provider: &Provider, model: &str) -> Result<(), String> {
    let address = url(&provider.endpoint, "api/delete");
    let time = Duration::from_secs(30);
    let mut request = agent(&address, time, Some(time)).delete(&address);
    for (name, value) in headers(provider)? {
        request = request.header(name, value);
    }
    let mut response = request
        .header("Content-Type", "application/json")
        .force_send_body()
        .send(json!({ "model": model }).to_string())
        .map_err(|e| unreachable(&provider.endpoint, &e))?;
    let status = response.status();
    if status.is_success() {
        Ok(())
    } else {
        let text = response.body_mut().read_to_string().unwrap_or_default();
        Err(format!("{} — {}", status.as_u16(), error_from_body(&text)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn provider(id: &str, endpoint: &str, model: &str) -> Provider {
        Provider {
            endpoint: endpoint.to_owned(),
            model: model.to_owned(),
            ..Provider::new(find(id))
        }
    }

    /// A conversation without a secret, to try the protocols.
    fn plain(messages: &[Message]) -> Outgoing {
        Outgoing::masked_by(messages.to_vec(), str::to_owned)
    }

    /// Texts without a secret.
    fn plain_texts(texts: &[String]) -> OutgoingTexts {
        OutgoingTexts::masked_by(texts, String::clone)
    }

    #[test]
    fn only_what_the_mask_gives_is_sent() {
        let messages = vec![
            Message::new(Role::System, "Be brief."),
            Message::new(Role::User, "the word is plum"),
        ];
        let out = Outgoing::masked_by(messages, |t| t.replace("plum", "••••"));
        let body = request_body(&provider("groq", "", "m"), &out, true).to_string();
        assert!(!body.contains("plum") && body.contains("the word is ••••"));
        assert_eq!(out.messages()[0].role, Role::System);
        let texts = OutgoingTexts::masked_by(&["plum".to_owned()], |t| t.replace("plum", "••••"));
        assert_eq!(texts.texts(), ["••••"]);
    }

    #[test]
    fn the_body_holds_the_conversation() {
        let messages = [
            Message::new(Role::System, "Be brief."),
            Message::new(Role::User, "Hi"),
        ];
        let body = request_body(
            &provider("groq", "", "qwen/qwen3-32b"),
            &plain(&messages),
            true,
        );
        assert_eq!(body["model"], "qwen/qwen3-32b");
        assert_eq!(body["stream"], true);
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][1]["content"], "Hi");
        assert_eq!(body["reasoning_effort"], "default");
        let body = request_body(
            &provider("groq", "", "qwen/qwen3-32b"),
            &plain(&messages),
            false,
        );
        assert!(body.get("reasoning_effort").is_none());

        // The Messages protocol: the instructions apart, turns that alternate.
        let messages = [
            Message::new(Role::System, "Be brief."),
            Message::new(Role::Assistant, "Hello."),
            Message::new(Role::User, "Hi"),
            Message::new(Role::User, "Again"),
        ];
        let body = request_body(
            &provider("anthropic", "", "x-opus-5"),
            &plain(&messages),
            true,
        );
        assert_eq!(body["system"], "Be brief.");
        let turns = body["messages"].as_array().unwrap();
        assert_eq!(turns.len(), 3);
        assert_eq!(turns[0]["role"], "user");
        assert_eq!(turns[2]["content"], "Hi\n\nAgain");
        assert_eq!(body["max_tokens"], 8192);
        assert_eq!(body["output_config"]["effort"], "medium");

        let body = request_body(
            &provider("pollinations", "", "openai"),
            &plain(&messages),
            true,
        );
        assert_eq!(body["private"], true);
        assert!(body["seed"].is_u64());
    }

    #[test]
    fn addresses() {
        assert!(is_local("http://localhost:11434/v1"));
        assert!(is_local("http://127.0.0.1:1234/v1"));
        assert!(is_local("http://[::1]:8080/v1"));
        assert!(!is_local("https://api.example.com/v1"));
        assert!(!is_local("https://localhost.example.com/v1"));
        // Names that only look like this machine.
        assert!(!is_local("http://127.example.com/v1"));
        assert!(!is_local("http://localhost:80@example.com/v1"));
        let p = Provider::new(find("pollinations"));
        assert_eq!(chat_url(&p), "https://text.pollinations.ai/openai");
        let p = Provider::new(find("ollama"));
        assert_eq!(chat_url(&p), "http://localhost:11434/api/chat");
        let p = provider("anthropic", "https://api.anthropic.com/v1/", "");
        assert_eq!(chat_url(&p), "https://api.anthropic.com/v1/messages");
        assert_eq!(retry_delay(1, Some("0")), Duration::from_secs(1));
        assert_eq!(retry_delay(2, None), Duration::from_secs(4));
    }

    #[test]
    fn a_model_of_the_cloud_does_not_stay_here() {
        for (id, endpoint, model, here) in [
            ("ollama", "http://localhost:11434", "embeddinggemma", true),
            (
                "ollama",
                "http://localhost:11434",
                "gpt-oss:120b-cloud",
                false,
            ),
            ("ollama", "http://localhost:11434", "glm-5:cloud ", false),
            (
                "ollama",
                "http://gpu.example.com:11434",
                "embeddinggemma",
                false,
            ),
            ("custom", "http://localhost:8080/v1", "embed", false),
        ] {
            assert_eq!(stays_here(&provider(id, endpoint, model)), here, "{model}");
        }
    }

    #[test]
    fn a_model_of_this_computer_is_taken_before_one_of_the_cloud() {
        let list = |names: &[&str]| -> Vec<Model> {
            let of = |id: &&str| Model {
                id: (*id).to_owned(),
                free: true,
                size: None,
                detail: None,
                price: None,
            };
            names.iter().map(of).collect()
        };
        let first = |names: &[&str]| first_model(find("ollama"), &list(names));
        assert_eq!(
            first(&["glm-5:cloud", "tiny", "big"]).as_deref(),
            Some("tiny")
        );
        assert_eq!(first(&["glm-5:cloud"]).as_deref(), Some("glm-5:cloud"));
        assert_eq!(first(&[]), None);
    }

    #[test]
    fn keys_go_where_each_protocol_wants_them() {
        let mut p = provider("anthropic", "", "m");
        p.key = Some("k".into());
        let h = headers(&p).unwrap();
        assert!(h.contains(&("x-api-key", "k".to_owned())));
        assert!(h.iter().any(|(n, _)| *n == "anthropic-version"));
        let mut p = provider("openrouter", "", "m");
        p.key = Some("k".into());
        let h = headers(&p).unwrap();
        assert!(h.contains(&("Authorization", "Bearer k".to_owned())));
        assert!(h.iter().any(|(n, _)| *n == "X-Title"));
    }

    #[test]
    fn a_key_never_goes_in_clear_to_another_computer() {
        let mut p = provider("openai", "http://models.example.com/v1", "m");
        p.key = Some("sk-Tq4mWz8r".into());
        let error = headers(&p).unwrap_err();
        assert!(error.contains("https"), "{error}");
        // Nor is anything sent.
        let mut events = Vec::new();
        stream(&p, &plain(&[]), &AtomicBool::new(false), |e| events.push(e));
        assert!(matches!(events.as_slice(), [Event::Error(_)]));
        // https, this machine, or no key at all: as before.
        p.endpoint = "HTTPS://models.example.com/v1".into();
        assert!(headers(&p).is_ok());
        for local in [
            "http://localhost:11434",
            "http://127.0.0.1:8080/v1",
            "http://[::1]:1234",
        ] {
            p.endpoint = local.into();
            assert!(headers(&p).is_ok(), "{local}");
        }
        p.endpoint = "http://models.example.com/v1".into();
        p.key = None;
        assert!(headers(&p).is_ok());
    }

    /// A server that answers each request with the next of `responses`,
    /// and gives back the requests it received.
    fn serve(responses: Vec<String>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/v1", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for response in responses {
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
                requests.push(String::from_utf8_lossy(&request).to_string());
            }
            requests
        });
        (address, handle)
    }

    fn http(status: &str, kind: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn run(provider: &Provider) -> Vec<Event> {
        let mut got = Vec::new();
        stream(
            provider,
            &plain(&[Message::new(Role::User, "Hi")]),
            &AtomicBool::new(false),
            |e| got.push(e),
        );
        got
    }

    #[test]
    fn an_answer_comes_a_piece_at_a_time_its_reasoning_apart() {
        let events = "data: {\"choices\":[{\"delta\":{\"reasoning\":\"Hm.\"}}]}\n\n\
                      data: {\"choices\":[{\"delta\":{\"content\":\"<think>So</think>Hello\"}}]}\n\n\
                      data: {\"choices\":[{\"delta\":{\"content\":\", world\"}}]}\n\n\
                      data: [DONE]\n\n";
        let (endpoint, server) = serve(vec![http("200 OK", "text/event-stream", events)]);
        let mut p = provider("custom", &endpoint, "tiny");
        p.key = Some("secret".into());
        assert_eq!(
            run(&p),
            [
                Event::Thinking("Hm.".into()),
                Event::Thinking("So".into()),
                Event::Text("Hello".into()),
                Event::Text(", world".into()),
                Event::Done
            ]
        );
        let request = &server.join().unwrap()[0];
        assert!(request.starts_with("POST /v1/chat/completions"));
        assert!(request.contains("Bearer secret"));
        assert!(request.contains("\"model\":\"tiny\""));
    }

    #[test]
    fn ollama_in_its_own_protocol() {
        let lines = "{\"message\":{\"content\":\"\",\"thinking\":\"Let me\"},\"done\":false}\n\
                     {\"message\":{\"content\":\"Yes\"},\"done\":false}\n\
                     {\"message\":{\"content\":\"\"},\"done\":true}\n";
        let (endpoint, server) = serve(vec![http("200 OK", "application/x-ndjson", lines)]);
        let p = provider("ollama", endpoint.trim_end_matches("/v1"), "qwen3");
        assert_eq!(
            run(&p),
            [
                Event::Thinking("Let me".into()),
                Event::Text("Yes".into()),
                Event::Done
            ]
        );
        let request = &server.join().unwrap()[0];
        assert!(request.starts_with("POST /api/chat"));
        assert!(request.contains("\"think\":true"));
    }

    #[test]
    fn the_setting_of_thinking_refused_it_is_asked_again_without() {
        let refused = r#"{"error":{"message":"reasoning_effort is not supported"}}"#;
        let answer = r#"{"choices":[{"message":{"content":"Fine"}}]}"#;
        let (endpoint, server) = serve(vec![
            http("400 Bad Request", "application/json", refused),
            http("200 OK", "application/json", answer),
        ]);
        let p = provider("openai", &endpoint, "gpt-5");
        assert_eq!(run(&p), [Event::Text("Fine".into()), Event::Done]);
        let requests = server.join().unwrap();
        assert!(requests[0].contains("reasoning_effort"));
        assert!(!requests[1].contains("reasoning_effort"));
    }

    #[test]
    fn an_error_of_the_provider_is_told() {
        let body = r#"{"error":{"message":"Invalid API key"}}"#;
        let (endpoint, _server) = serve(vec![http("401 Unauthorized", "application/json", body)]);
        let p = provider("custom", &endpoint, "m");
        assert_eq!(run(&p), [Event::Error("401 — Invalid API key".into())]);
    }

    #[test]
    fn a_server_that_is_not_there() {
        // A port nobody listens on.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let p = provider("custom", &format!("http://127.0.0.1:{port}/v1"), "m");
        let got = run(&p);
        assert!(matches!(&got[..], [Event::Error(e)] if e.contains(&port.to_string())));
    }

    #[test]
    fn the_models_of_a_provider_the_free_ones_first() {
        let body = r#"{"object":"list","data":[
            {"id":"z/paid","pricing":{"prompt":"0.000001","completion":"0.000002"}},
            {"id":"b/model:free","context_length":131072},
            {"id":"a/zero","pricing":{"prompt":"0","completion":"0"}}]}"#;
        let (endpoint, _server) = serve(vec![http("200 OK", "application/json", body)]);
        let got = models(&provider("openrouter", &endpoint, "")).unwrap();
        let names: Vec<(&str, bool)> = got.iter().map(|m| (m.id.as_str(), m.free)).collect();
        assert_eq!(
            names,
            [("a/zero", true), ("b/model:free", true), ("z/paid", false)]
        );
        assert_eq!(got[1].detail.as_deref(), Some("131k tokens"));

        let body = r#"{"models":[{"name":"qwen3:8b","size":5200000000},{"name":"llama3.2"}]}"#;
        let (endpoint, server) = serve(vec![http("200 OK", "application/json", body)]);
        let got = models(&provider("ollama", endpoint.trim_end_matches("/v1"), "")).unwrap();
        assert_eq!(got[0].id, "qwen3:8b");
        // Written in the language of the person when it is shown.
        assert_eq!(got[0].size, Some(5_200_000_000));
        assert!(got.iter().all(|m| m.free));
        assert!(server.join().unwrap()[0].starts_with("GET /api/tags"));

        let listless = provider("codestral", "", "");
        assert_eq!(models(&listless).unwrap()[0].id, "codestral-latest");
    }

    #[test]
    fn ollama_downloads_and_removes_models() {
        let lines = "{\"status\":\"pulling manifest\"}\n\
                     {\"status\":\"pulling 6a0746a1ec1a\",\"total\":400,\"completed\":100}\n\
                     {\"status\":\"success\"}\n";
        let (endpoint, server) = serve(vec![
            http("200 OK", "application/x-ndjson", lines),
            http("200 OK", "application/json", ""),
        ]);
        let p = provider("ollama", endpoint.trim_end_matches("/v1"), "");
        let mut seen = Vec::new();
        ollama_pull(&p, "qwen3:8b", &AtomicBool::new(false), |what, done| {
            seen.push((what.to_owned(), done))
        })
        .unwrap();
        assert_eq!(
            seen,
            [
                ("pulling manifest".to_owned(), None),
                ("pulling 6a0746a1ec1a".to_owned(), Some(0.25)),
                ("success".to_owned(), None)
            ]
        );
        ollama_delete(&p, "qwen3:8b").unwrap();
        let requests = server.join().unwrap();
        assert!(requests[0].starts_with("POST /api/pull"));
        assert!(requests[0].contains("\"model\":\"qwen3:8b\""));
        assert!(requests[1].starts_with("DELETE /api/delete"));
        assert!(requests[1].contains("qwen3:8b"));
    }

    #[test]
    fn the_tokens_of_an_answer() {
        let events = "data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\n\
                      data: {\"choices\":[],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":3}}\n\n\
                      data: [DONE]\n\n";
        let (endpoint, server) = serve(vec![http("200 OK", "text/event-stream", events)]);
        let p = provider("openai", &endpoint, "gpt-4.1");
        assert_eq!(
            run(&p),
            [Event::Text("Hi".into()), Event::Usage(12, 3), Event::Done]
        );
        assert!(server.join().unwrap()[0].contains("\"include_usage\":true"));
    }

    #[test]
    #[ignore = "asks Pollinations, on the Internet"]
    fn pollinations_answers_for_free() {
        let mut p = Provider::new(find("pollinations"));
        p.model = "openai".into();
        assert!(!models(&p).unwrap().is_empty());
        let got = run(&p);
        assert!(got.iter().any(|e| matches!(e, Event::Text(_))), "{got:?}");
        assert_eq!(got.last(), Some(&Event::Done));
    }

    #[test]
    fn texts_become_vectors_at_openai_and_at_ollama() {
        let reply = |body: &str| {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
        };
        let (address, server) = serve(vec![
            // Out of order: the index puts them back.
            reply(r#"{"data":[{"index":1,"embedding":[0,1]},{"index":0,"embedding":[1,0.5]}]}"#),
            reply(r#"{"embeddings":[[0.25,0.75]]}"#),
            reply(r#"{"data":[{"index":0,"embedding":[1]}]}"#),
        ]);
        let mut provider = Provider::new(find("custom"));
        provider.endpoint = address.clone();
        provider.model = "embed-small".into();
        let texts = vec!["fn total()".to_owned(), "struct Cart".to_owned()];
        assert_eq!(
            embed(&provider, &plain_texts(&texts)).unwrap(),
            vec![vec![1.0, 0.5], vec![0.0, 1.0]]
        );
        let mut ollama = Provider::new(find("ollama"));
        ollama.endpoint = address.trim_end_matches("/v1").to_owned();
        ollama.model = "nomic-embed-text".into();
        assert_eq!(
            embed(&ollama, &plain_texts(&texts[..1])).unwrap(),
            vec![vec![0.25, 0.75]]
        );
        // One vector for two texts: refused.
        assert!(embed(&provider, &plain_texts(&texts)).is_err());
        let requests = server.join().unwrap();
        assert!(requests[0].starts_with("POST /v1/embeddings "));
        assert!(requests[0].contains(r#""input":["fn total()","struct Cart"]"#));
        assert!(requests[0].contains(r#""model":"embed-small""#));
        assert!(requests[1].starts_with("POST /api/embed "));
        assert!(embed(&Provider::new(find("anthropic")), &plain_texts(&texts)).is_err());
        assert!(embed(&provider, &plain_texts(&[])).unwrap().is_empty());
    }
}
