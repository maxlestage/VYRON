//! Which ports of a machine answer from the network, the service behind
//! each and what it says of itself, and which of them should not be
//! reachable: a scan of full TCP connections, slow and polite, like the
//! basic scan of the usual tools.

use super::{Finding, Level, printable};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

/// The ports most often open, the first scanned.
pub const TOP: [u16; 100] = [
    21, 22, 23, 25, 53, 80, 81, 88, 110, 111, 135, 139, 143, 161, 389, 443, 445, 465, 514, 587,
    631, 636, 873, 993, 995, 1080, 1194, 1433, 1521, 1723, 1883, 2049, 2181, 2375, 2376, 2379,
    3000, 3128, 3268, 3306, 3389, 3690, 4000, 4200, 4369, 4443, 4848, 5000, 5060, 5173, 5432, 5601,
    5672, 5900, 5901, 5984, 5985, 6000, 6379, 6443, 6666, 7001, 7474, 7687, 8000, 8008, 8009, 8080,
    8081, 8086, 8088, 8443, 8500, 8888, 9000, 9042, 9090, 9092, 9100, 9200, 9300, 9418, 9443, 9999,
    10000, 10250, 11211, 15672, 25565, 27017, 27018, 28017, 50000, 50070, 5353, 6660, 7000, 8001,
    8200, 9001,
];

/// The most ports in one scan.
pub const MOST: usize = 5000;

/// The service usually behind a port.
pub fn service(port: u16) -> &'static str {
    match port {
        21 => "FTP",
        22 => "SSH",
        23 => "Telnet",
        25 | 465 | 587 => "SMTP",
        53 => "DNS",
        80 | 81 | 8008 | 8080 | 8081 | 8000 | 8001 | 8088 => "HTTP",
        88 => "Kerberos",
        110 => "POP3",
        111 => "RPC",
        135 => "MS-RPC",
        139 | 445 => "SMB",
        143 => "IMAP",
        161 => "SNMP",
        389 | 3268 => "LDAP",
        443 | 4443 | 8443 | 9443 => "HTTPS",
        514 => "Syslog",
        631 | 9100 => "Printer",
        636 => "LDAPS",
        873 => "rsync",
        993 => "IMAPS",
        995 => "POP3S",
        1080 => "SOCKS",
        1194 => "OpenVPN",
        1433 => "SQL Server",
        1521 => "Oracle",
        1723 => "PPTP",
        1883 => "MQTT",
        2049 => "NFS",
        2181 => "ZooKeeper",
        2375 => "Docker (HTTP)",
        2376 => "Docker (TLS)",
        2379 => "etcd",
        3000 | 4200 | 5173 => "Dev server",
        3128 => "Proxy",
        3306 => "MySQL",
        3389 => "RDP",
        3690 => "Subversion",
        4369 => "Erlang",
        4848 => "GlassFish",
        5000 => "Dev server / UPnP",
        5060 => "SIP",
        5353 => "mDNS",
        5432 => "PostgreSQL",
        5601 => "Kibana",
        5672 => "AMQP",
        5900..=5903 => "VNC",
        5984 => "CouchDB",
        5985 => "WinRM",
        6000 => "X11",
        6379 => "Redis",
        6443 => "Kubernetes API",
        6660..=6669 | 7000 => "IRC",
        7001 => "WebLogic",
        7474 | 7687 => "Neo4j",
        8009 => "AJP",
        8086 => "InfluxDB",
        8200 => "Vault",
        8500 => "Consul",
        8888 => "Jupyter",
        9000 | 9001 => "Admin console",
        9042 => "Cassandra",
        9090 => "Prometheus",
        9092 => "Kafka",
        9200 | 9300 => "Elasticsearch",
        9418 => "Git",
        9999 | 10000 => "Admin console",
        10250 => "Kubelet",
        11211 => "Memcached",
        15672 => "RabbitMQ",
        25565 => "Minecraft",
        27017 | 27018 | 28017 => "MongoDB",
        50000 => "Jenkins agent",
        50070 => "Hadoop",
        _ => "?",
    }
}

/// The ports of a list typed: `top`, `1-1024`, `22,80,443`, `top,8443`.
/// None if it cannot be read, or asks for too many.
pub fn parse(spec: &str) -> Option<Vec<u16>> {
    let spec = spec.trim();
    let mut out: Vec<u16> = Vec::new();
    if spec.is_empty() {
        return Some(TOP.to_vec());
    }
    for part in spec.split([',', ' ', ';']).filter(|p| !p.is_empty()) {
        if part.eq_ignore_ascii_case("top") {
            out.extend(TOP);
        } else if let Some((a, b)) = part.split_once('-') {
            let (a, b): (u16, u16) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
            if a == 0 || b < a || usize::from(b - a) >= MOST {
                return None;
            }
            out.extend(a..=b);
        } else {
            let p: u16 = part.parse().ok()?;
            if p == 0 {
                return None;
            }
            out.push(p);
        }
        if out.len() > MOST * 2 {
            return None;
        }
    }
    out.sort_unstable();
    out.dedup();
    (!out.is_empty() && out.len() <= MOST).then_some(out)
}

/// A port that answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    /// Its number.
    pub port: u16,
    /// The service usually behind it.
    pub service: &'static str,
    /// What it said of itself.
    pub banner: Option<String>,
}

/// What a port open means, for a machine reached from elsewhere (`public`)
/// or only from itself.
pub fn risk(port: u16, public: bool) -> Option<Finding> {
    let (id, level) = match port {
        23 => ("p_telnet", Level::Bad),
        21 => ("p_ftp", Level::Bad),
        139 | 445 => ("p_smb", Level::Bad),
        5900..=5903 => ("p_vnc", Level::Bad),
        2375 => ("p_docker", Level::Bad),
        3306 | 5432 | 1433 | 1521 | 27017 | 27018 | 28017 | 6379 | 9200 | 9300 | 5984 | 11211
        | 9042 | 7474 | 7687 | 8086 => ("p_database", Level::Bad),
        3389 | 5985 => ("p_remote_desktop", Level::Warn),
        6443 | 10250 | 2379 | 8500 | 8200 => ("p_cluster", Level::Warn),
        111 | 135 | 389 | 2049 | 161 | 873 | 6000 | 8009 => ("p_internal", Level::Warn),
        25 | 110 | 143 => ("p_mail_clear", Level::Info),
        80 | 81 => ("p_http", Level::Info),
        22 => ("p_ssh", Level::Info),
        3000 | 4200 | 5000 | 5173 | 8000 | 8080 | 8888 | 9000 | 9090 | 9999 | 10000 | 4848
        | 5601 | 15672 => ("p_dev", Level::Warn),
        _ => return None,
    };
    let level = if public { level } else { Level::Info };
    Some(Finding::new(
        id,
        level,
        format!("{port} ({})", service(port)),
    ))
}

/// The address of a host to connect to: its first IPv4 address, else its
/// first.
pub fn resolve(host: &str) -> Option<SocketAddr> {
    let addrs: Vec<SocketAddr> = (host, 0).to_socket_addrs().ok()?.collect();
    addrs
        .iter()
        .find(|a| a.is_ipv4())
        .or(addrs.first())
        .copied()
}

fn speaks_http(port: u16) -> bool {
    matches!(
        service(port),
        "HTTP" | "Dev server" | "Dev server / UPnP" | "Jupyter" | "Admin console" | "Prometheus"
    ) || matches!(port, 5601 | 9200 | 15672 | 8500 | 8200 | 4848)
}

/// What a service says of itself: its greeting, or for the web the first
/// line of its answer and the name of its server.
fn banner(stream: &mut TcpStream, host: &str, port: u16, wait: Duration) -> Option<String> {
    let _ = stream.set_read_timeout(Some(wait));
    let _ = stream.set_write_timeout(Some(wait));
    let mut buf = vec![0u8; 512];
    if !speaks_http(port)
        && let Ok(n) = stream.read(&mut buf)
        && n > 0
    {
        return Some(printable(&buf[..n], 120));
    }
    if speaks_http(port) {
        let ask = format!("HEAD / HTTP/1.0\r\nHost: {host}\r\nUser-Agent: VYRON\r\n\r\n");
        stream.write_all(ask.as_bytes()).ok()?;
        let n = stream.read(&mut buf).ok()?;
        let text = String::from_utf8_lossy(&buf[..n]);
        let first = text.lines().next().unwrap_or("").trim().to_owned();
        let server = text
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim()
                    .eq_ignore_ascii_case("server")
                    .then(|| v.trim().to_owned())
            })
            .unwrap_or_default();
        let both = [first, server]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        return (!both.is_empty()).then(|| printable(both.as_bytes(), 120));
    }
    None
}

/// How a scan goes.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// How long to wait for a port.
    pub timeout: Duration,
    /// How many ports at once.
    pub workers: usize,
    /// Whether open ports are asked what they are.
    pub banners: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            timeout: Duration::from_millis(800),
            workers: 32,
            banners: true,
        }
    }
}

/// Tries every port of a host, a few at a time, until done or stopped:
/// `each` hears of every port tried, with what it found if it is open.
pub fn scan(
    address: SocketAddr,
    host: &str,
    ports: &[u16],
    options: Options,
    stop: &AtomicBool,
    each: &(dyn Fn(u16, Option<Open>) + Sync),
) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..options.workers.clamp(1, 256).min(ports.len().max(1)) {
            scope.spawn(|| {
                loop {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&port) = ports.get(i) else { return };
                    let mut to = address;
                    to.set_port(port);
                    match TcpStream::connect_timeout(&to, options.timeout) {
                        Ok(mut stream) => {
                            let said = if options.banners {
                                banner(
                                    &mut stream,
                                    host,
                                    port,
                                    options.timeout.max(Duration::from_millis(600)),
                                )
                            } else {
                                None
                            };
                            each(
                                port,
                                Some(Open {
                                    port,
                                    service: service(port),
                                    banner: said,
                                }),
                            );
                        }
                        Err(_) => each(port, None),
                    }
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::Mutex;

    #[test]
    fn reads_the_ports_asked() {
        assert_eq!(parse("22, 80,443").unwrap(), vec![22, 80, 443]);
        assert_eq!(parse("1-3,2").unwrap(), vec![1, 2, 3]);
        assert_eq!(parse("").unwrap().len(), 100);
        let top = parse("top,65000").unwrap();
        assert!(top.contains(&65000) && top.contains(&22));
        assert!(parse("1-65535").is_none());
        assert!(parse("0").is_none());
        assert!(parse("80-20").is_none());
        assert!(parse("http").is_none());
        let mut sorted = TOP.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), TOP.len());
    }

    #[test]
    fn names_services_and_their_risk() {
        assert_eq!(service(5432), "PostgreSQL");
        assert_eq!(risk(6379, true).unwrap().id, "p_database");
        assert_eq!(risk(6379, true).unwrap().level, Level::Bad);
        assert_eq!(risk(6379, false).unwrap().level, Level::Info);
        assert_eq!(risk(23, true).unwrap().id, "p_telnet");
        assert!(risk(443, true).is_none());
    }

    #[test]
    fn finds_open_ports_and_what_they_say() {
        let a = TcpListener::bind("127.0.0.1:0").unwrap();
        let open = a.local_addr().unwrap().port();
        let greet = std::thread::spawn(move || {
            if let Ok((mut s, _)) = a.accept() {
                let _ = s.write_all(b"SSH-2.0-Demo_1.0\r\n");
                std::thread::sleep(Duration::from_millis(300));
            }
        });
        // A port surely closed: one taken then let go.
        let closed = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let found = Mutex::new(Vec::new());
        let tried = AtomicUsize::new(0);
        let address = resolve("127.0.0.1").unwrap();
        scan(
            address,
            "127.0.0.1",
            &[open, closed],
            Options::default(),
            &AtomicBool::new(false),
            &|_, o| {
                tried.fetch_add(1, Ordering::SeqCst);
                if let Some(o) = o {
                    found.lock().unwrap().push(o);
                }
            },
        );
        greet.join().unwrap();
        assert_eq!(tried.load(Ordering::SeqCst), 2);
        let found = found.into_inner().unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].port, open);
        assert_eq!(found[0].banner.as_deref(), Some("SSH-2.0-Demo_1.0"));
    }
}
