//! The one HTTP client of VYRON.
//!
//! Every request VYRON makes (models, dependencies, extensions, updates,
//! the HTTP client, the security tools) goes through an agent made here,
//! so that all of them:
//!
//! - trust the certificates of the system, those of a company proxy too;
//! - say who they are with the same `User-Agent`: `VYRON/<version>`, then
//!   what asks, when a service wants to know;
//! - give back a status of error as a response, for the caller to read;
//! - wait for as long as their use needs, chosen from a few kinds.

use std::time::Duration;

/// Who asks, at the start of every `User-Agent`.
pub const USER_AGENT: &str = concat!("VYRON/", env!("CARGO_PKG_VERSION"));

/// How long a request may take, by what it is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// A question and its answer, all of it within this time (connecting
    /// included).
    Within(Duration),
    /// A large file: 20 s to connect, then as long as the reading needs,
    /// up to ten minutes.
    Download,
    /// A file of this many bytes, that can be a very large one: the same, and
    /// a second more for each 50 KB. The server may
    /// say nothing for a minute at most.
    DownloadOf(u64),
    /// An answer written as it comes (a model): 10 s to connect, `first`
    /// for it to begin, `whole` for all of it (none: it takes the time it
    /// takes).
    Stream {
        /// For the answer to begin.
        first: Duration,
        /// For all of it.
        whole: Option<Duration>,
    },
}

/// How long the reading of any file may take.
const TEN_MINUTES: Duration = Duration::from_secs(600);
/// The slowest link a very large file is still waited for on: how many bytes
/// come in a second.
const A_SECOND: u64 = 50_000;

/// How long the reading of a file of this many bytes may take.
fn reading(bytes: u64) -> Duration {
    TEN_MINUTES + Duration::from_secs(bytes / A_SECOND)
}

/// What to make an agent of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    wait: Wait,
    what: Option<&'static str>,
    redirects: bool,
    direct: bool,
    any_method: bool,
}

impl Client {
    /// A client that waits as `wait` says; it follows redirects and goes
    /// through the proxy of the environment, if any.
    pub fn new(wait: Wait) -> Client {
        Client {
            wait,
            what: None,
            redirects: true,
            direct: false,
            any_method: false,
        }
    }

    /// Says what asks after [`USER_AGENT`]: `VYRON/0.1.0 Security Lab`.
    pub fn named(mut self, what: &'static str) -> Client {
        self.what = Some(what);
        self
    }

    /// Does not follow redirects: they are answers to read.
    pub fn no_redirects(mut self) -> Client {
        self.redirects = false;
        self
    }

    /// Goes straight to the server, whatever proxy is set: for a server
    /// on this machine.
    pub fn direct(mut self, direct: bool) -> Client {
        self.direct = direct;
        self
    }

    /// Accepts methods outside the usual ones (`PURGE`, `PROPFIND`…).
    pub fn any_method(mut self) -> Client {
        self.any_method = true;
        self
    }

    /// The `User-Agent` it sends.
    pub fn user_agent(&self) -> String {
        match self.what {
            Some(what) => format!("{USER_AGENT} {what}"),
            None => USER_AGENT.to_owned(),
        }
    }

    /// The agent that makes the requests.
    pub fn agent(&self) -> ureq::Agent {
        let config = ureq::Agent::config_builder()
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .user_agent(self.user_agent())
            .http_status_as_error(false)
            .allow_non_standard_methods(self.any_method);
        let config = if self.redirects {
            config
        } else {
            config.max_redirects(0)
        };
        let config = if self.direct {
            config.proxy(None)
        } else {
            config
        };
        let config = match self.wait {
            Wait::Within(all) => config.timeout_global(Some(all)),
            Wait::Download => config
                .timeout_connect(Some(Duration::from_secs(20)))
                .timeout_recv_body(Some(TEN_MINUTES)),
            Wait::DownloadOf(bytes) => config
                .timeout_connect(Some(Duration::from_secs(20)))
                .timeout_recv_response(Some(Duration::from_secs(60)))
                .timeout_per_read(Some(Duration::from_secs(60)))
                .timeout_recv_body(Some(reading(bytes))),
            Wait::Stream { first, whole } => config
                .timeout_connect(Some(Duration::from_secs(10)))
                .timeout_recv_response(Some(first))
                .timeout_recv_body(whole),
        };
        config.build().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A server on this machine that answers each request with `answer`
    /// and gives back what it was sent.
    fn serve(answer: &'static str, requests: usize) -> (String, std::sync::mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(requests) {
                let mut stream = stream.unwrap();
                let mut seen = Vec::new();
                let mut buf = [0u8; 1024];
                while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = stream.read(&mut buf).unwrap();
                    if n == 0 {
                        break;
                    }
                    seen.extend_from_slice(&buf[..n]);
                }
                stream.write_all(answer.as_bytes()).unwrap();
                tx.send(String::from_utf8_lossy(&seen).into_owned())
                    .unwrap();
            }
        });
        (address, rx)
    }

    fn header<'a>(request: &'a str, name: &str) -> Option<&'a str> {
        request.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case(name).then(|| v.trim())
        })
    }

    #[test]
    fn every_request_says_it_comes_from_vyron() {
        let (address, seen) = serve(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
            2,
        );
        let plain = Client::new(Wait::Within(Duration::from_secs(10))).direct(true);
        plain.agent().get(&address).call().unwrap();
        let request = seen.recv().unwrap();
        assert_eq!(header(&request, "user-agent"), Some(USER_AGENT));
        assert!(USER_AGENT.starts_with("VYRON/"));

        let named = plain.named("Security Lab");
        assert_eq!(named.user_agent(), format!("{USER_AGENT} Security Lab"));
        named.agent().get(&address).call().unwrap();
        let request = seen.recv().unwrap();
        assert_eq!(
            header(&request, "user-agent"),
            Some(format!("{USER_AGENT} Security Lab").as_str())
        );
    }

    #[test]
    fn a_status_of_error_is_an_answer_to_read() {
        let (address, _seen) = serve(
            "HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\nConnection: close\r\n\r\ngone",
            1,
        );
        let mut answer = Client::new(Wait::Within(Duration::from_secs(10)))
            .direct(true)
            .agent()
            .get(&address)
            .call()
            .unwrap();
        assert_eq!(answer.status(), 404);
        assert_eq!(answer.body_mut().read_to_string().unwrap(), "gone");
    }

    #[test]
    fn a_redirect_is_followed_or_read() {
        let (address, _seen) = serve(
            "HTTP/1.1 301 Moved\r\nLocation: /elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            1,
        );
        let answer = Client::new(Wait::Within(Duration::from_secs(10)))
            .direct(true)
            .no_redirects()
            .agent()
            .get(&address)
            .call()
            .unwrap();
        assert_eq!(answer.status(), 301);
        assert_eq!(
            answer
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok()),
            Some("/elsewhere")
        );
    }

    #[test]
    fn a_very_large_file_has_the_time_to_come() {
        let minutes = |bytes| {
            let agent = Client::new(Wait::DownloadOf(bytes)).agent();
            let waits = agent.config().timeouts();
            assert_eq!(waits.connect, Some(Duration::from_secs(20)));
            // Nothing else cuts it.
            assert_eq!((waits.global, waits.per_call), (None, None));
            waits.recv_body.unwrap().as_secs() / 60
        };
        assert_eq!(minutes(0), 10);
        assert_eq!(minutes(1_000_000), 10);
        assert_eq!(minutes(2_000_000_000), 10 + 666);
        // A size nobody has is no error.
        assert!(minutes(u64::MAX) > 10);
    }

    #[test]
    fn it_gives_up_when_the_server_says_nothing() {
        // A server that accepts and never answers.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let hold = std::thread::spawn(move || {
            let (_stream, _) = listener.accept().unwrap();
            std::thread::sleep(Duration::from_secs(3));
        });
        let start = std::time::Instant::now();
        let result = Client::new(Wait::Within(Duration::from_millis(300)))
            .direct(true)
            .agent()
            .get(&address)
            .call();
        assert!(result.is_err());
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
        hold.join().unwrap();
    }
}
