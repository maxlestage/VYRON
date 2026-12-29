//! The requests: the only place where the token is read.

use crate::lfs::{MAX_REDIRECTS, Place};
use crate::runs::Log;
use crate::{Address, Fault, Kind, Why};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::de::DeserializeOwned;
use std::fmt;
use std::io::{ErrorKind, Read};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use ureq::http::{HeaderMap, HeaderValue, Response};
use ureq::{Body, RequestBuilder, SendBody};
use vyron_net::{Client, Wait};

/// The largest answer read. A page of a hundred projects takes under 1 MB.
const MAX_BODY: u64 = 8 * 1024 * 1024;

/// How much of the end of a log is kept: that of a job of an hour is under
/// 2 MB, and what went wrong is at its end.
const MAX_KEPT: usize = 4 * 1024 * 1024;

/// The longest log read to get to its end.
const MAX_LOG: u64 = 512 * 1024 * 1024;

/// The longest token accepted: signed ones are long, a file pasted by
/// mistake is longer.
const MAX_TOKEN: usize = 8 * 1024;

/// How long a request may take, all of it.
pub(crate) const WITHIN: Duration = Duration::from_secs(20);

/// How long to wait when a server does not say. GitHub asks for a minute at
/// least.
const A_MINUTE: Duration = Duration::from_secs(60);

/// The longest wait believed: a server with a wrong clock says years.
const A_DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// A token, that nothing shows: neither `Debug` nor an error has it.
#[derive(Clone)]
pub struct Token(String);

impl Token {
    /// The token a person pasted. A text that cannot be one (empty, with a
    /// space or an accent inside) is a [`Fault::BadToken`], and never leaves.
    pub fn new(pasted: &str) -> Result<Token, Fault> {
        let token = pasted.trim();
        if token.is_empty()
            || token.len() > MAX_TOKEN
            || !token.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(Fault::BadToken);
        }
        Ok(Token(token.to_owned()))
    }

    /// The header the server reads it in. It is marked sensitive: the HTTP
    /// client does not show it either.
    fn header(&self, kind: Kind) -> Result<HeaderValue, Fault> {
        let written = match kind {
            // The password of no name.
            Kind::Azure => STANDARD.encode(format!(":{}", self.0)),
            _ => self.0.clone(),
        };
        let mut value = HeaderValue::from_str(&format!("{} {written}", kind.scheme()))
            .map_err(|_| Fault::BadToken)?;
        value.set_sensitive(true);
        Ok(value)
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(hidden)")
    }
}

/// The API of one server.
pub(crate) struct Api {
    agent: ureq::Agent,
    /// Every request goes under this address, and nowhere else.
    base: String,
    /// Whether the requests go through the proxy of this machine.
    proxied: bool,
    address: Address,
    account: Option<Signed>,
    headers: &'static [(&'static str, &'static str)],
}

/// How something is sent.
#[derive(Clone, Copy)]
pub(crate) enum Way {
    Post,
    Put,
}

/// How the requests are signed.
struct Signed {
    kind: Kind,
    /// Kept to be recognised in what a server sends back: some kinds send it
    /// in another form than the one the person pasted.
    token: Token,
    header: HeaderValue,
}

/// An answer, whatever its status.
pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) headers: HeaderMap,
    pub(crate) body: Vec<u8>,
}

impl Api {
    /// The API at `base`, on the server of `address`.
    pub(crate) fn new(
        base: String,
        address: &Address,
        account: Option<(Kind, &Token)>,
    ) -> Result<Api, Fault> {
        let signed = match account {
            Some((kind, token)) => Some(Signed {
                kind,
                token: token.clone(),
                header: token.header(kind)?,
            }),
            None => None,
        };
        let agent = Client::new(Wait::Within(WITHIN))
            .no_redirects()
            // A server on this machine is not behind the proxy.
            .direct(address.loopback())
            .agent();
        Ok(Api {
            proxied: proxied(&agent, &base),
            agent,
            base,
            address: address.clone(),
            account: signed,
            headers: account.map_or(&[], |(kind, _)| kind.headers(address)),
        })
    }

    /// The API of this server, for what anyone can see.
    pub(crate) fn open(kind: Kind, address: &Address) -> Result<Api, Fault> {
        let api = Api::new(kind.api(address), address, None)?;
        Ok(Api {
            headers: kind.headers(address),
            ..api
        })
    }

    /// The same, signed in the same way, at `base`, on the same server under
    /// `address`.
    pub(crate) fn at(&self, base: String, address: &Address) -> Result<Api, Fault> {
        let account = self.account.as_ref();
        Api::new(base, address, account.map(|a| (a.kind, &a.token)))
    }

    /// Asks for `path`, that starts with `/`, and gives any answer.
    pub(crate) fn ask(&self, path: &str) -> Result<Answer, Fault> {
        let request = self.agent.get(format!("{}{path}", self.base));
        let request = self.signed(request, "application/json");
        self.answer(request.call())
    }

    /// The headers of every request: the account of the person among them.
    fn signed<B>(&self, request: RequestBuilder<B>, accept: &str) -> RequestBuilder<B> {
        let mut request = request.header("Accept", accept);
        for (name, value) in self.headers {
            request = request.header(*name, *value);
        }
        if let Some(account) = &self.account {
            request = request.header("Authorization", account.header.clone());
        }
        request
    }

    /// Reads what came back.
    fn answer(&self, response: Result<Response<Body>, ureq::Error>) -> Result<Answer, Fault> {
        let mut response = response.map_err(|error| fault(error, self.proxied))?;
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_vec()
            .map_err(|error| fault(error, self.proxied))?;
        Ok(Answer {
            status: response.status().as_u16(),
            headers: response.headers().clone(),
            body,
        })
    }

    /// Asks for `path`, and gives a good answer. `needs` is the right it
    /// takes, named when the server refuses.
    pub(crate) fn get(&self, path: &str, needs: Option<&'static str>) -> Result<Answer, Fault> {
        let answer = self.ask(path)?;
        self.good(answer, needs)
    }

    /// Asks for something to be done at `path`: once, and nothing is followed
    /// nor tried again. `refused` tells an answer that says no for a reason
    /// of its own, and not for a missing right.
    pub(crate) fn post(
        &self,
        path: &str,
        needs: Option<&'static str>,
        refused: &dyn Fn(&Answer) -> bool,
    ) -> Result<(), Fault> {
        let request = self.agent.post(format!("{}{path}", self.base));
        let request = self.signed(request, "application/json");
        let answer = self.answer(request.send_empty())?;
        match answer.status {
            200..=204 => Ok(()),
            400 | 409 | 422 => Err(Fault::NotNow),
            _ if refused(&answer) => Err(Fault::NotNow),
            _ => self.good(answer, needs).map(|_| ()),
        }
    }

    /// Asks for something to be made at `path`, as `what` says: once, and
    /// nothing is followed nor tried again.
    pub(crate) fn make(
        &self,
        path: &str,
        what: &serde_json::Value,
        needs: Option<&'static str>,
    ) -> Result<Answer, Fault> {
        let request = self.agent.post(format!("{}{path}", self.base));
        let request = self.signed(request, "application/json");
        let request = request.header("Content-Type", "application/json");
        let answer = self.answer(request.send(what.to_string().as_bytes()))?;
        match answer.status {
            200 | 201 => Ok(answer),
            400 | 409 | 422 => Err(Fault::NotNow),
            _ => self.good(answer, needs).and(Err(Fault::Unreadable)),
        }
    }

    /// Asks for something to be done at `path`, as `what` says: once, and
    /// nothing is followed nor tried again. Whatever the reason of a refusal
    /// that is not about a right, it is not to be done now.
    pub(crate) fn tell(
        &self,
        way: Way,
        path: &str,
        what: &serde_json::Value,
        needs: Option<&'static str>,
    ) -> Result<(), Fault> {
        let url = format!("{}{path}", self.base);
        let request = match way {
            Way::Post => self.agent.post(url),
            Way::Put => self.agent.put(url),
        };
        let request = self.signed(request, "application/json");
        let request = request.header("Content-Type", "application/json");
        let answer = self.answer(request.send(what.to_string().as_bytes()))?;
        match answer.status {
            200..=204 => Ok(()),
            400 | 405 | 406 | 409 | 412 | 413 | 422 | 423 => Err(Fault::NotNow),
            _ => self.good(answer, needs).map(|_| ()),
        }
    }

    /// Asks for what is at `path` to be changed as `what` says.
    pub(crate) fn change(
        &self,
        path: &str,
        what: &serde_json::Value,
        needs: Option<&'static str>,
    ) -> Result<Answer, Fault> {
        let request = self.agent.patch(format!("{}{path}", self.base));
        let request = self.signed(request, "application/json");
        let request = request.header("Content-Type", "application/json");
        let answer = self.answer(request.send(what.to_string().as_bytes()))?;
        match answer.status {
            400 | 409 | 422 => Err(Fault::NotNow),
            _ => self.good(answer, needs),
        }
    }

    /// Asks for what is at `path` to be taken away.
    pub(crate) fn remove(&self, path: &str, needs: Option<&'static str>) -> Result<(), Fault> {
        let request = self.agent.delete(format!("{}{path}", self.base));
        let answer = self.answer(self.signed(request, "application/json").call())?;
        match answer.status {
            200..=204 => Ok(()),
            _ => self.good(answer, needs).map(|_| ()),
        }
    }

    /// The address of something under this API.
    pub(crate) fn whole(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// Where the server says to send files, when it is a place of its own:
    /// the same server, or `uploads.` before its name, as GitHub has it. The
    /// token goes there, and nowhere else.
    pub(crate) fn takes_files_at(&self, url: &str) -> Option<String> {
        let url = url.split('{').next().unwrap_or_default();
        let (origin, host) = (self.address.origin(), self.address.host());
        let own = [format!("{origin}/"), format!("https://uploads.{host}/")];
        let is_there = own.iter().any(|place| url.starts_with(place.as_str()));
        (is_there && !url.contains("..")).then(|| url.to_owned())
    }

    /// Sends the `size` bytes of `file`, that are `what`, to `url`, that is the address of
    /// [`Api::whole`] or of [`Api::takes_files_at`]: once, and nothing is
    /// followed nor tried again.
    pub(crate) fn send_file(
        &self,
        way: Way,
        url: &str,
        (what, file, size): (&str, &mut dyn Read, u64),
        needs: Option<&'static str>,
    ) -> Result<Answer, Fault> {
        let agent = Client::new(Wait::UploadOf(size))
            .no_redirects()
            .direct(self.address.loopback())
            .agent();
        let request = match way {
            Way::Post => agent.post(url),
            Way::Put => agent.put(url),
        };
        let request = self
            .signed(request, "application/json")
            .header("Content-Type", what)
            .header("Content-Length", size);
        let answer = self.answer(request.send(SendBody::from_reader(file)))?;
        match answer.status {
            200 | 201 => Ok(answer),
            400 | 409 | 422 => Err(Fault::NotNow),
            _ => self.good(answer, needs).and(Err(Fault::Unreadable)),
        }
    }

    /// Asks for the text at `path`, that can be long, and keeps its end.
    ///
    /// The server can answer with an address: it is asked in turn, without
    /// anything of the person. It is signed most of the time: whoever has it
    /// has the text, and no fault has it.
    pub(crate) fn text(
        &self,
        path: &str,
        needs: Option<&'static str>,
        go_on: &dyn Fn() -> bool,
    ) -> Result<Log, Fault> {
        let client = || Client::new(Wait::DownloadOf(MAX_LOG)).no_redirects();
        let here = format!("{}{path}", self.base);
        let agent = client().direct(self.address.loopback()).agent();
        let request = self.signed(agent.get(&here), "*/*");
        let mut response = request.call().map_err(|error| fault(error, self.proxied))?;
        let first = response.status().as_u16();
        if !matches!(first, 200 | 300..=399 | 404 | 410) {
            let answer = self.answer(Ok(response))?;
            return self.good(answer, needs).and(Err(Fault::Unreadable));
        }
        let host = self.address.host();
        let clear = self.address.loopback();
        let read = |text: &str| Place::read(text, clear, host).map_err(|_| Fault::Unreadable);
        let mut place = read(&here)?;
        let mut proxied = self.proxied;
        for _ in 0..=MAX_REDIRECTS {
            match response.status().as_u16() {
                200 => {
                    let kind = response.headers().get("content-type");
                    if kind.is_some_and(|kind| kind.as_bytes().starts_with(b"text/html")) {
                        // The page where one signs in, most often.
                        return Err(Fault::Moved { to: None });
                    }
                    return end_of(response.body_mut().as_reader(), proxied, go_on);
                }
                300..=399 => {}
                // A signed address that is over is refused in these ways.
                400 | 403 | 404 | 410 => return Err(Fault::NoLog),
                status => return Err(Fault::Status(status)),
            }
            if !go_on() {
                return Err(Fault::Stopped);
            }
            let to = response.headers().get("location");
            let to = to
                .and_then(|to| to.to_str().ok())
                .ok_or(Fault::Unreadable)?;
            place = read(&place.towards(to))?;
            let agent = client().direct(place.is_here()).agent();
            let next = place.text();
            proxied = self::proxied(&agent, &next);
            response = agent
                .get(next)
                .call()
                .map_err(|error| fault(error, proxied))?;
        }
        Err(Fault::Moved { to: None })
    }

    /// This answer, when it is a good one; see [`Api::get`].
    pub(crate) fn good(
        &self,
        answer: Answer,
        needs: Option<&'static str>,
    ) -> Result<Answer, Fault> {
        let kind = self.account.as_ref().map(|account| account.kind);
        if let Some(fault) = kind.and_then(|kind| kind.refuses(&self.address, &answer)) {
            return Err(fault);
        }
        match answer.status {
            200 => Ok(answer),
            300..=399 => Err(Fault::Moved {
                to: elsewhere(&answer.headers, &self.base).filter(|to| !self.repeats_token(to)),
            }),
            // The API refuses in JSON. Another page is that of something in
            // front of it, that no token will please.
            401 if answer.is_json() => Err(Fault::BadToken),
            403 | 429 => match asked_to_wait(&answer, SystemTime::now()) {
                Some(wait) => Err(Fault::TooMany { wait }),
                None if answer.is_json() => Err(Fault::MissingRight { needs }),
                None => Err(Fault::Status(answer.status)),
            },
            404 => Err(Fault::NotFound),
            status => Err(Fault::Status(status)),
        }
    }

    /// Whether a text of the server has the token in it, as it was pasted or
    /// as it was sent.
    fn repeats_token(&self, text: &str) -> bool {
        self.account.as_ref().is_some_and(|account| {
            let sent = account.header.to_str().ok();
            let sent = sent.and_then(|header| header.split_once(' '));
            has_secret(text, &account.token.0)
                || sent.is_some_and(|(_, sent)| has_secret(text, sent))
        })
    }
}

/// Reads a text to its end, and keeps the last of it, from the start of a
/// line.
fn end_of(mut text: impl Read, proxied: bool, go_on: &dyn Fn() -> bool) -> Result<Log, Fault> {
    let mut kept: Vec<u8> = Vec::new();
    let mut part = vec![0; 64 * 1024];
    let (mut all, mut cut) = (0u64, false);
    loop {
        if !go_on() {
            return Err(Fault::Stopped);
        }
        let got = text
            .read(&mut part)
            .map_err(|error| fault(error.into(), proxied))?;
        if got == 0 {
            break;
        }
        all += got as u64;
        if all > MAX_LOG {
            return Err(Fault::Unreadable);
        }
        kept.extend_from_slice(&part[..got]);
        if kept.len() > 2 * MAX_KEPT {
            kept.drain(..kept.len() - MAX_KEPT);
            cut = true;
        }
    }
    if kept.len() > MAX_KEPT {
        kept.drain(..kept.len() - MAX_KEPT);
        cut = true;
    }
    if cut {
        let line = kept.iter().position(|b| *b == b'\n').map_or(0, |at| at + 1);
        kept.drain(..line);
    }
    let text = String::from_utf8_lossy(&kept).into_owned();
    Ok(Log { text, cut })
}

/// Whether this address has the secret in it: letters are small there, and
/// dots may cut it.
fn has_secret(address: &str, secret: &str) -> bool {
    let letters = |text: &str| -> String {
        let kept = text.chars().filter(char::is_ascii_alphanumeric);
        kept.map(|c| c.to_ascii_lowercase()).collect()
    };
    letters(address).contains(&letters(secret))
}

impl Answer {
    /// Reads the JSON of the answer. A page of another kind (the login page
    /// of a proxy, say) is not from this kind of server.
    pub(crate) fn read<T: DeserializeOwned>(&self) -> Result<T, Fault> {
        serde_json::from_slice(&self.body).map_err(|_| {
            if self.is_json() {
                Fault::Unreadable
            } else {
                Fault::NotThisServer
            }
        })
    }

    pub(crate) fn is_json(&self) -> bool {
        let first = self.body.iter().find(|b| !b.is_ascii_whitespace());
        matches!(first, Some(b'{' | b'['))
    }

    /// A header, when it is text.
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name)?.to_str().ok().map(str::trim)
    }

    /// Whether the server says that another page follows. The three kinds
    /// say it in `Link`; GitLab in `X-Next-Page` too. The address in the
    /// link is not used: it may be that of another server, by mistake (a
    /// server that does not know its own address) or not.
    pub(crate) fn has_next(&self) -> bool {
        let links = self.headers.get_all("link");
        links
            .iter()
            .filter_map(|link| link.to_str().ok())
            .any(names_a_next_page)
            || self
                .header("x-next-page")
                .is_some_and(|page| page.parse::<u32>().is_ok())
    }
}

/// Whether a `Link` header has one of relation `next`.
fn names_a_next_page(link: &str) -> bool {
    link.split('<')
        .filter_map(|part| part.split_once('>'))
        .flat_map(|(_, parameters)| parameters.split([';', ',']))
        .filter_map(|parameter| parameter.trim().strip_prefix("rel="))
        .flat_map(|relations| relations.trim_matches('"').split_ascii_whitespace())
        .any(|relation| relation.eq_ignore_ascii_case("next"))
}

/// The other server, or the other organization, a redirect leads to.
pub(crate) fn elsewhere(headers: &HeaderMap, from: &str) -> Option<String> {
    let location = headers.get("location")?.to_str().ok()?;
    // Without a scheme, it is a page of the same server.
    location.split_once("://")?;
    let to = Address::parse(location).ok()?;
    let from = Address::parse(from).ok()?;
    (to.account() != from.account()).then(|| to.account().to_owned())
}

/// How long a refusal asks to wait, if that is what it says.
///
/// `429` always says it. GitHub also says it with `403`, that means a
/// missing right elsewhere: its headers tell them apart, or the text.
/// Read on 2026-12-23: docs.github.com/en/rest/using-the-rest-api/
/// rate-limits-for-the-rest-api and docs.gitlab.com/administration/settings/
/// user_and_ip_rate_limits.
pub(crate) fn asked_to_wait(answer: &Answer, now: SystemTime) -> Option<Duration> {
    let used_up = answer.header("x-ratelimit-remaining") == Some("0");
    let said = answer
        .header("retry-after")
        .and_then(|text| retry_after(text, now));
    // The end of the hour, on GitHub, only matters once all is used up.
    let reset = answer
        .header("x-ratelimit-reset")
        .filter(|_| used_up)
        .or_else(|| {
            answer
                .header("ratelimit-reset")
                .filter(|_| answer.status == 429)
        })
        .and_then(|text| text.parse::<u64>().ok())
        .map(|at| until(at, now));
    let limited = answer.status == 429 || used_up || said.is_some() || {
        let text = String::from_utf8_lossy(&answer.body).to_lowercase();
        text.contains("rate limit") || text.contains("login attempts exceeded")
    };
    limited.then(|| {
        said.or(reset)
            .unwrap_or(A_MINUTE)
            .clamp(Duration::from_secs(1), A_DAY)
    })
}

/// `Retry-After`: a number of seconds, or a date.
fn retry_after(text: &str, now: SystemTime) -> Option<Duration> {
    if let Ok(seconds) = text.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let date = jiff::fmt::rfc2822::parse(text).ok()?;
    let at = u64::try_from(date.timestamp().as_second()).ok()?;
    Some(until(at, now))
}

/// The time left until `at`, in seconds since 1970.
fn until(at: u64, now: SystemTime) -> Duration {
    let now = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    Duration::from_secs(at).saturating_sub(now)
}

/// Whether what is asked at `base` goes through the proxy set on this machine.
pub(crate) fn proxied(agent: &ureq::Agent, base: &str) -> bool {
    let Some(proxy) = agent.config().proxy() else {
        return false;
    };
    // A proxy that wants the address of the server found first (SOCKS) is of
    // a sort the client does not use.
    !proxy.resolve_target() && base.parse().is_ok_and(|uri| !proxy.is_no_proxy(&uri))
}

/// Why a request had no answer that can be read. The text of the error is
/// left out: it may have the address of a proxy, and its password.
///
/// Behind a proxy, the only connection made is to the proxy: when it is not
/// made, the server has nothing to do with it.
pub(crate) fn fault(error: ureq::Error, proxied: bool) -> Fault {
    use ureq::Error;
    let why = match error {
        Error::HostNotFound | Error::ConnectionFailed if proxied => Why::Proxy,
        Error::HostNotFound => Why::Name,
        Error::Timeout(_) => Why::Slow,
        Error::Rustls(error) => secure_link(&error),
        Error::Tls(_) | Error::Pem(_) | Error::TlsRequired => Why::Certificate,
        Error::ConnectProxyFailed(_) | Error::InvalidProxyUrl => Why::Proxy,
        Error::Io(error) => match error.kind() {
            ErrorKind::TimedOut | ErrorKind::WouldBlock => Why::Slow,
            // What a failed secure link gives.
            ErrorKind::InvalidData => error
                .get_ref()
                .and_then(|inner| inner.downcast_ref())
                .map_or(Why::Other, secure_link),
            ErrorKind::ConnectionRefused
            | ErrorKind::HostUnreachable
            | ErrorKind::NetworkUnreachable
                if proxied =>
            {
                Why::Proxy
            }
            ErrorKind::ConnectionRefused => Why::Refused,
            _ if no_such_name(&error) && proxied => Why::Proxy,
            _ if no_such_name(&error) => Why::Name,
            _ => Why::Other,
        },
        Error::BodyExceedsLimit(_) | Error::LargeResponseHeader(..) | Error::Protocol(_) => {
            return Fault::Unreadable;
        }
        Error::BadUri(_) | Error::Http(_) => return Fault::BadAddress,
        _ => Why::Other,
    };
    Fault::Unreachable(why)
}

/// Why a secure link was not made. A server that speaks in clear has no
/// certificate to blame.
fn secure_link(error: &rustls::Error) -> Why {
    use rustls::Error;
    match error {
        Error::InvalidCertificate(_)
        | Error::InvalidCertRevocationList(_)
        | Error::NoCertificatesPresented
        | Error::UnsupportedNameType
        // What the check of the system says when it fails by itself.
        | Error::General(_) => Why::Certificate,
        _ => Why::NotSecure,
    }
}

/// Whether a name was not found. The standard library has no kind for it:
/// Unix says it in these words, Windows with these numbers (`WSAHOST_NOT_FOUND`
/// to `WSANO_DATA`), that no other system uses.
fn no_such_name(error: &std::io::Error) -> bool {
    matches!(error.raw_os_error(), Some(11001..=11004))
        || error
            .to_string()
            .starts_with("failed to lookup address information")
}

/// Writes `text` for a part of an address: a `/` in it is a letter like
/// the others.
pub(crate) fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_redirect_tells_the_server_or_the_organization_it_leads_to() {
        let to = |from: &str, location: &str| {
            let mut headers = HeaderMap::new();
            headers.insert("location", HeaderValue::from_str(location).unwrap());
            elsewhere(&headers, from)
        };
        let azure = "https://dev.azure.com/nora/_apis";
        for (from, location, expected) in [
            (
                "https://a.example.com/git",
                "https://b.example.com/git/x",
                Some("https://b.example.com"),
            ),
            (
                "https://a.example.com/git",
                "https://a.example.com/login",
                None,
            ),
            ("https://a.example.com/git", "/login", None),
            (
                azure,
                "https://dev.azure.com/other/_apis",
                Some("https://dev.azure.com/other"),
            ),
            (azure, "https://nora.visualstudio.com/_apis", None),
            // The page of a site, and of no organization.
            (azure, "https://dev.azure.com/_signin", None),
        ] {
            let said = to(from, location);
            assert_eq!(said.as_deref(), expected, "{location}");
        }
    }

    fn answer(status: u16, headers: &[(&'static str, &str)], body: &str) -> Answer {
        let headers = headers
            .iter()
            .map(|(name, value)| {
                (
                    ureq::http::HeaderName::from_static(name),
                    HeaderValue::from_str(value).unwrap(),
                )
            })
            .collect();
        Answer {
            status,
            headers,
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn the_time_to_wait_is_read_wherever_the_server_says_it() {
        let now = UNIX_EPOCH + Duration::from_secs(1_609_844_370);
        let wait = |status, headers: &[(&'static str, &str)], body: &str| {
            asked_to_wait(&answer(status, headers, body), now).map(|wait| wait.as_secs())
        };
        assert_eq!(wait(429, &[("retry-after", "30")], ""), Some(30));
        let date = "Tue, 05 Jan 2021 11:00:00 GMT";
        assert_eq!(wait(429, &[("retry-after", date)], ""), Some(30));
        assert_eq!(
            wait(429, &[("ratelimit-reset", "1609844400")], ""),
            Some(30)
        );
        let used_up = [
            ("x-ratelimit-remaining", "0"),
            ("x-ratelimit-reset", "1609844400"),
        ];
        assert_eq!(wait(403, &used_up, ""), Some(30));
        // The other limit of GitHub: the end of the hour says nothing of it.
        let left = [
            ("x-ratelimit-remaining", "4000"),
            ("x-ratelimit-reset", "1609847000"),
        ];
        assert_eq!(wait(429, &left, ""), Some(60));
        let body = r#"{"message":"You have exceeded a secondary rate limit."}"#;
        assert_eq!(wait(403, &left, body), Some(60));
        // Nonsense, a date gone by and a clock years ahead.
        assert_eq!(wait(429, &[("retry-after", "soon")], ""), Some(60));
        assert_eq!(wait(429, &[("ratelimit-reset", "12")], ""), Some(1));
        let far = [("retry-after", "18446744073709551615")];
        assert_eq!(wait(429, &far, ""), Some(24 * 60 * 60));
        // A right that is missing is not a limit.
        assert_eq!(wait(403, &left, r#"{"message":"Forbidden"}"#), None);
    }

    #[test]
    fn a_next_page_is_seen_in_the_links() {
        for (link, next) in [
            ("<https://a/x?page=2>; rel=\"next\"", true),
            (
                "<https://a/x?page=1>; rel=\"prev\", <https://a/x?a=1,2&page=3>; rel=\"next\"",
                true,
            ),
            ("<https://a/x?page=2>; title=\"x\"; rel=next", true),
            ("<https://a/x?page=9>; rel=\"last\"", false),
            ("<https://a/x?rel=next>; rel=\"first\"", false),
            ("rel=\"next\"", false),
            ("", false),
        ] {
            assert_eq!(names_a_next_page(link), next, "{link}");
        }
        assert!(answer(200, &[("x-next-page", "2")], "").has_next());
        assert!(!answer(200, &[("x-next-page", "")], "").has_next());
    }

    #[test]
    fn a_token_is_never_shown_and_never_a_broken_header() {
        let text = ["to", "ken", "123"].concat();
        let token = Token::new(&format!(" {text}\n")).unwrap();
        assert_eq!(format!("{token:?}"), "Token(hidden)");
        let header = token.header(Kind::GitHub).unwrap();
        assert_eq!(header.to_str().unwrap(), format!("Bearer {text}"));
        assert!(!format!("{header:?}").contains(&text));
        // The same, as the password of a name that is empty.
        let header = token.header(Kind::Azure).unwrap();
        assert_eq!(header.to_str().unwrap(), "Basic OnRva2VuMTIz");
        assert!(!format!("{header:?}").contains("OnRva2VuMTIz"));
        for wrong in ["", "  ", "two words", "a\r\nHost: b", "clé"] {
            assert!(matches!(Token::new(wrong), Err(Fault::BadToken)), "{wrong}");
        }
        assert!(Token::new(&"a".repeat(MAX_TOKEN + 1)).is_err());
    }

    #[test]
    fn a_token_sent_back_is_seen_in_both_its_forms() {
        let text = ["No", "ra", "123"].concat();
        let sent: String = text.chars().rev().collect();
        let address = Address::parse("git.example.com").unwrap();
        let mut api = Api::new(address.web(), &address, None).unwrap();
        assert!(!api.repeats_token("https://nora123.example.com"));
        // A kind that sends it in another form.
        api.account = Some(Signed {
            kind: Kind::GitHub,
            token: Token::new(&text).unwrap(),
            header: HeaderValue::from_str(&format!("Basic {sent}")).unwrap(),
        });
        for (to, repeats) in [
            ("https://nora123.example.com", true),
            ("https://no.ra-123.example.com", true),
            ("https://321aron.example.com", true),
            ("https://nora.example.com", false),
            ("https://basic.example.com", false),
        ] {
            assert_eq!(api.repeats_token(to), repeats, "{to}");
        }
    }

    #[test]
    fn a_failed_secure_link_blames_the_certificate_only_when_there_is_one() {
        let why = |error: rustls::Error| {
            let error = std::io::Error::new(ErrorKind::InvalidData, error);
            fault(ureq::Error::Io(error), false)
        };
        let certificate = Fault::Unreachable(Why::Certificate);
        let unknown = rustls::CertificateError::UnknownIssuer;
        assert_eq!(why(unknown.into()), certificate);
        assert_eq!(why(rustls::Error::NoCertificatesPresented), certificate);
        // An answer in clear, and a server that refuses the link.
        let not_secure = Fault::Unreachable(Why::NotSecure);
        let clear = rustls::InvalidMessage::InvalidContentType;
        assert_eq!(why(clear.into()), not_secure);
        let refused = rustls::AlertDescription::HandshakeFailure;
        assert_eq!(why(rustls::Error::AlertReceived(refused)), not_secure);
    }

    #[test]
    fn a_name_that_does_not_exist_is_said() {
        use std::net::ToSocketAddrs;
        // A name that no one may have; some networks answer to any name.
        let Err(error) = ("nothing.invalid", 443).to_socket_addrs() else {
            return;
        };
        let fault = fault(ureq::Error::Io(error), false);
        assert_eq!(fault, Fault::Unreachable(Why::Name));
    }

    /// Runs one test of this file alone in another process, that has this
    /// proxy: the proxy is read in the environment, which all the tests of a
    /// process share. Says whether this is that process.
    fn alone_behind(proxy: &str, name: &str) -> bool {
        const INSIDE: &str = "VYRON_FORGE_TEST_PROXY";
        if std::env::var_os(INSIDE).is_some() {
            return true;
        }
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        for unset in ["all_proxy", "HTTPS_PROXY", "https_proxy", "no_proxy"] {
            command.env_remove(unset);
        }
        let output = command
            .args(["--exact", &format!("http::tests::{name}"), "--nocapture"])
            .env(INSIDE, "1")
            .env("ALL_PROXY", proxy)
            .env("NO_PROXY", "near.example.com")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{said}");
        assert!(said.contains("1 passed"), "{said}");
        false
    }

    fn api(address: &str) -> Api {
        let address = Address::parse(address).unwrap();
        Api::new(address.web(), &address, None).unwrap()
    }

    #[test]
    fn a_proxy_that_is_down_is_not_taken_for_the_server() {
        // A port that was free a moment ago.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        if !alone_behind(&proxy, "a_proxy_that_is_down_is_not_taken_for_the_server") {
            return;
        }
        let behind = api("https://git.example.com");
        assert!(behind.proxied);
        let fault = behind.ask("/").err().unwrap();
        assert_eq!(fault, Fault::Unreachable(Why::Proxy));
        // Those that do not go through it are not concerned.
        assert!(!api("https://near.example.com").proxied);
        assert!(!api("http://127.0.0.1:3000").proxied);
    }

    #[test]
    fn a_proxy_whose_name_is_unknown_is_said() {
        let name = "a_proxy_whose_name_is_unknown_is_said";
        if !alone_behind("http://nothing.invalid:3128", name) {
            return;
        }
        // Some networks answer to any name.
        if std::net::ToSocketAddrs::to_socket_addrs("nothing.invalid:3128").is_ok() {
            return;
        }
        let fault = api("https://git.example.com").ask("/").err().unwrap();
        assert_eq!(fault, Fault::Unreachable(Why::Proxy));
    }

    #[test]
    fn a_text_is_one_part_of_an_address() {
        assert_eq!(encode("a/b c&d=é#%"), "a%2Fb%20c%26d%3D%C3%A9%23%25");
    }
}
