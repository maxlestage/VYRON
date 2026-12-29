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

pub mod line;

use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
use std::time::Duration;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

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
    /// Sending a file of this many bytes: 20 s to connect, as long as the
    /// sending needs, as in [`Wait::DownloadOf`], then two minutes for the
    /// server to say what it made of it.
    UploadOf(u64),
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
    only_public: bool,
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
            only_public: false,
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

    /// Reaches the servers of the Internet only: neither this computer nor the
    /// network around it, whatever the name says ([`led_home`]). Through a
    /// proxy, ask [`is_at_home`] too.
    pub fn only_public(mut self) -> Client {
        self.only_public = true;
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
            Wait::UploadOf(bytes) => config
                .timeout_connect(Some(Duration::from_secs(20)))
                .timeout_send_body(Some(reading(bytes)))
                .timeout_recv_response(Some(Duration::from_secs(120)))
                .timeout_recv_body(Some(Duration::from_secs(60))),
            Wait::Stream { first, whole } => config
                .timeout_connect(Some(Duration::from_secs(10)))
                .timeout_recv_response(Some(first))
                .timeout_recv_body(whole),
        };
        if self.only_public {
            let connector = DefaultConnector::default();
            return ureq::Agent::with_parts(config.build(), connector, Public::default());
        }
        config.build().into()
    }
}

/// Why a request that may only reach the Internet was not made: the name leads
/// to this computer, or to the network around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AtHome;

impl std::fmt::Display for AtHome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("this name leads to a private network")
    }
}

impl std::error::Error for AtHome {}

/// Whether a request failed because it would have left the Internet for this
/// computer, or for the network around it: [`Client::only_public`].
pub fn led_home(error: &ureq::Error) -> bool {
    match error {
        ureq::Error::Io(e) => e.get_ref().is_some_and(|e| e.is::<AtHome>()),
        _ => false,
    }
}

/// Whether a server, `name:port`, is on this computer or on the network around
/// it, as far as this computer knows within this time. For a request that goes
/// through a proxy: it is the proxy that finds the server, and it may be there.
pub fn is_at_home(server: &str, within: Duration) -> bool {
    let (say, said) = std::sync::mpsc::channel();
    let server = server.to_owned();
    // The system may take minutes to say it does not know a name.
    let asked = std::thread::Builder::new()
        .name("vyron-net-name".into())
        .spawn(move || {
            let found = server.to_socket_addrs();
            let _ = say.send(found.is_ok_and(|mut all| all.any(|at| !is_public(at.ip()))));
        });
    asked.is_ok() && said.recv_timeout(within).unwrap_or(false)
}

/// Finds the servers by their names, and refuses those that are not on the
/// Internet. Here and not before: a name can lead elsewhere from one moment to
/// the next, and it is what is found here that is called.
#[derive(Debug, Default)]
struct Public(DefaultResolver);

impl Resolver for Public {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.0.resolve(uri, config, timeout)?;
        // The proxy of the person is where they put it.
        let proxy = config.proxy().is_some_and(|proxy| {
            uri.host() == Some(proxy.host()) && uri.port_u16() == Some(proxy.port())
        });
        if !proxy && found.iter().any(|at| !is_public(at.ip())) {
            return Err(ureq::Error::Io(std::io::Error::other(AtHome)));
        }
        Ok(found)
    }
}

/// Whether an address is one of the Internet: not of this machine, of the
/// network around it, nor kept for something else.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_documentation()
                || a == 0
                // The addresses of a provider's own network.
                || (a == 100 && (64..128).contains(&b))
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (18..20).contains(&b))
                // Many machines at once, and those kept aside.
                || a >= 224)
        }
        IpAddr::V6(ip) => {
            let part = ip.segments();
            let inside = |high: u16, low: u16| {
                let [a, b] = high.to_be_bytes();
                let [c, d] = low.to_be_bytes();
                is_public(IpAddr::V4(Ipv4Addr::new(a, b, c, d)))
            };
            match part {
                // An address of the other kind, written in this one.
                [0, 0, 0, 0, 0, 0xffff, high, low] | [0x64, 0xff9b, 0, 0, 0, 0, high, low] => {
                    inside(high, low)
                }
                [0x2002, high, low, ..] => inside(high, low),
                // Tunnels and examples.
                [0x2001, 0 | 0x0db8, ..] => false,
                // Those of the Internet begin with 2 or 3.
                [first, ..] => first & 0xe000 == 0x2000,
            }
        }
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
    fn what_is_at_home_is_not_of_the_internet() {
        for home in [
            "127.0.0.1",
            "10.1.2.3",
            "172.20.0.1",
            "192.168.1.254",
            "169.254.169.254",
            "100.100.1.1",
            "0.0.0.0",
            "192.0.2.7",
            "198.18.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fe80::1",
            "fd00::1",
            "ff02::1",
            "::ffff:192.168.1.1",
            "64:ff9b::a00:1",
            "2002:c0a8:101::1",
            "2001:db8::1",
        ] {
            assert!(!is_public(home.parse().unwrap()), "{home}");
        }
        for far in [
            "1.1.1.1",
            "172.32.0.1",
            "100.128.0.1",
            "192.0.1.1",
            "2606:4700:4700::1111",
            "::ffff:1.1.1.1",
            "64:ff9b::101:101",
        ] {
            assert!(is_public(far.parse().unwrap()), "{far}");
        }
        assert!(is_at_home("localhost:80", Duration::from_secs(20)));
        assert!(is_at_home("192.168.1.1:80", Duration::from_secs(20)));
        assert!(!is_at_home("1.1.1.1:443", Duration::from_secs(20)));
    }

    #[test]
    fn a_name_that_leads_home_is_not_called() {
        let (address, seen) = serve(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
            2,
        );
        let client = Client::new(Wait::Within(Duration::from_secs(10))).direct(true);
        let named = address.replace("127.0.0.1", "localhost");
        for address in [&address, &named] {
            let refused = client.clone().only_public().agent().get(address).call();
            let refused = refused.unwrap_err();
            assert!(led_home(&refused), "{refused}");
        }
        // Nothing came to it before this one.
        client.agent().get(&address).call().unwrap();
        assert!(seen.recv().unwrap().starts_with("GET / "));
        assert!(seen.try_recv().is_err());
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
