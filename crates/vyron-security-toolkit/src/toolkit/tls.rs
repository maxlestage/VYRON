//! How well a server's HTTPS (or any TLS) is set up: whether its
//! certificate is trusted and for how long, its chain, its key and
//! signature, which versions of the protocol it accepts (the old ones
//! too, asked with a greeting of their own), the protocol and cipher
//! agreed.

use super::{Finding, Level};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

/// A certificate, as shown.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cert {
    /// Whom it is for.
    pub subject: String,
    /// Who signed it.
    pub issuer: String,
    /// The names it is valid for.
    pub names: Vec<String>,
    /// From when, in seconds since 1970.
    pub not_before: i64,
    /// Until when, in seconds since 1970.
    pub not_after: i64,
    /// Its key: `RSA`, `EC`, `Ed25519`…
    pub key: String,
    /// The size of its key, in bits.
    pub bits: usize,
    /// How it is signed.
    pub signature: String,
    /// Signed with SHA-1 (or MD5): forgeable.
    pub weak_signature: bool,
    /// Signed by itself.
    pub self_signed: bool,
    /// Its SHA-256 fingerprint.
    pub sha256: String,
}

/// Reads a certificate.
pub fn parse_cert(der: &[u8]) -> Option<Cert> {
    use x509_parser::prelude::*;
    let (_, cert) = parse_x509_certificate(der).ok()?;
    let names = cert
        .subject_alternative_name()
        .ok()
        .flatten()
        .map(|ext| {
            ext.value
                .general_names
                .iter()
                .filter_map(|n| match n {
                    GeneralName::DNSName(d) => Some((*d).to_owned()),
                    GeneralName::IPAddress(ip) => match ip.len() {
                        4 => Some(std::net::Ipv4Addr::new(ip[0], ip[1], ip[2], ip[3]).to_string()),
                        16 => <[u8; 16]>::try_from(*ip)
                            .ok()
                            .map(|b| std::net::Ipv6Addr::from(b).to_string()),
                        _ => None,
                    },
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let (key, bits) = match cert.public_key().parsed() {
        Ok(x509_parser::public_key::PublicKey::RSA(rsa)) => ("RSA".to_owned(), rsa.key_size()),
        Ok(x509_parser::public_key::PublicKey::EC(ec)) => ("EC".to_owned(), ec.key_size()),
        Ok(x509_parser::public_key::PublicKey::DSA(_)) => ("DSA".to_owned(), 0),
        _ => {
            let oid = cert.public_key().algorithm.algorithm.to_id_string();
            let name = match oid.as_str() {
                "1.3.101.112" => "Ed25519",
                "1.3.101.113" => "Ed448",
                _ => "?",
            };
            (name.to_owned(), if name == "Ed25519" { 256 } else { 0 })
        }
    };
    let sig = cert.signature_algorithm.algorithm.to_id_string();
    let signature = match sig.as_str() {
        "1.2.840.113549.1.1.4" => "MD5 with RSA",
        "1.2.840.113549.1.1.5" => "SHA-1 with RSA",
        "1.2.840.113549.1.1.11" => "SHA-256 with RSA",
        "1.2.840.113549.1.1.12" => "SHA-384 with RSA",
        "1.2.840.113549.1.1.13" => "SHA-512 with RSA",
        "1.2.840.113549.1.1.10" => "RSA-PSS",
        "1.2.840.10045.4.1" => "ECDSA with SHA-1",
        "1.2.840.10045.4.3.2" => "ECDSA with SHA-256",
        "1.2.840.10045.4.3.3" => "ECDSA with SHA-384",
        "1.2.840.10045.4.3.4" => "ECDSA with SHA-512",
        "1.3.101.112" => "Ed25519",
        _ => "",
    };
    let signature = if signature.is_empty() {
        sig.clone()
    } else {
        signature.to_owned()
    };
    let subject = cert.subject().to_string();
    let issuer = cert.issuer().to_string();
    Some(Cert {
        self_signed: subject == issuer,
        weak_signature: signature.contains("SHA-1") || signature.contains("MD5"),
        subject,
        issuer,
        names,
        not_before: cert.validity().not_before.timestamp(),
        not_after: cert.validity().not_after.timestamp(),
        key,
        bits,
        signature,
        sha256: Sha256::digest(der)
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(":"),
    })
}

/// What was learnt of a server.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    /// The host asked.
    pub host: String,
    /// Its port.
    pub port: u16,
    /// The protocol agreed: `TLSv1_3`.
    pub protocol: String,
    /// The cipher agreed.
    pub cipher: String,
    /// Why the certificate is not trusted, if it is not.
    pub untrusted: Option<String>,
    /// The certificates sent, the server's first.
    pub chain: Vec<Cert>,
    /// The versions asked, and whether each is accepted (None: not known).
    pub versions: Vec<(&'static str, Option<bool>)>,
}

#[derive(Debug)]
struct Anything(Arc<CryptoProvider>);

impl ServerCertVerifier for Anything {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

fn provider() -> Arc<CryptoProvider> {
    CryptoProvider::get_default()
        .cloned()
        .unwrap_or_else(|| Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
}

/// An error of the connection, in the words that `Strings::plain` knows:
/// each system has its own for the same cause.
fn cause(e: &std::io::Error) -> String {
    use std::io::ErrorKind;
    match e.kind() {
        ErrorKind::ConnectionRefused => "Connection refused".into(),
        ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe => {
            "Connection reset by peer".into()
        }
        // What a read that waited too long gives on Unix is `WouldBlock`.
        ErrorKind::TimedOut | ErrorKind::WouldBlock => "connection timed out".into(),
        ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable | ErrorKind::NetworkDown => {
            "Network is unreachable".into()
        }
        _ => e.to_string(),
    }
}

/// Whether an error of [`check`] means that the server answered, but that no
/// TLS connection could be agreed with it: the words of rustls, and those of
/// a server that hangs up.
pub fn not_agreed(error: &str) -> bool {
    [
        "received corrupt message",
        "received fatal alert",
        "peer ",
        "unexpected end of file",
    ]
    .iter()
    .any(|words| error.starts_with(words))
}

fn address(host: &str, port: u16) -> Result<SocketAddr, String> {
    let addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        // The same words on every system, for `Strings::plain`.
        .map_err(|e| format!("failed to lookup address information: {e}"))?
        .collect();
    addrs
        .iter()
        .find(|a| a.is_ipv4())
        .or(addrs.first())
        .copied()
        .ok_or_else(|| format!("{host}: no address"))
}

/// A handshake with these settings: the connection, once agreed.
fn handshake(
    config: ClientConfig,
    host: &str,
    to: SocketAddr,
    timeout: Duration,
) -> Result<StreamOwned<ClientConnection, TcpStream>, String> {
    let name = ServerName::try_from(host.to_owned()).map_err(|e| e.to_string())?;
    let conn = ClientConnection::new(Arc::new(config), name).map_err(|e| e.to_string())?;
    let sock = TcpStream::connect_timeout(&to, timeout).map_err(|e| cause(&e))?;
    let _ = sock.set_read_timeout(Some(timeout));
    let _ = sock.set_write_timeout(Some(timeout));
    let mut stream = StreamOwned::new(conn, sock);
    while stream.conn.is_handshaking() {
        stream
            .conn
            .complete_io(&mut stream.sock)
            .map_err(|e| cause(&e))?;
    }
    Ok(stream)
}

fn only(version: &'static rustls::SupportedProtocolVersion) -> Result<ClientConfig, String> {
    let p = provider();
    Ok(ClientConfig::builder_with_provider(p.clone())
        .with_protocol_versions(&[version])
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Anything(p)))
        .with_no_client_auth())
}

/// The greeting of an old version of the protocol (`0x0301` for TLS 1.0,
/// `0x0302` for 1.1), with the ciphers of its time.
pub fn legacy_hello(host: &str, version: u16) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend(version.to_be_bytes());
    body.extend([0x5a; 32]);
    body.push(0);
    let suites: [u16; 8] = [
        0xc013, 0xc014, 0xc009, 0xc00a, 0x002f, 0x0035, 0x000a, 0x0005,
    ];
    body.extend(((suites.len() * 2) as u16).to_be_bytes());
    for s in suites {
        body.extend(s.to_be_bytes());
    }
    body.extend([1, 0]);
    let mut ext = Vec::new();
    if host.parse::<std::net::IpAddr>().is_err() {
        let n = host.len() as u16;
        ext.extend([0, 0]);
        ext.extend((n + 5).to_be_bytes());
        ext.extend((n + 3).to_be_bytes());
        ext.push(0);
        ext.extend(n.to_be_bytes());
        ext.extend(host.as_bytes());
    }
    ext.extend([0x00, 0x0a, 0x00, 0x06, 0x00, 0x04, 0x00, 0x17, 0x00, 0x18]);
    ext.extend([0x00, 0x0b, 0x00, 0x02, 0x01, 0x00]);
    ext.extend([0xff, 0x01, 0x00, 0x01, 0x00]);
    body.extend((ext.len() as u16).to_be_bytes());
    body.extend(ext);
    let mut hs = vec![1];
    hs.extend(&(body.len() as u32).to_be_bytes()[1..]);
    hs.extend(body);
    let mut record = vec![0x16, 0x03, 0x01];
    record.extend((hs.len() as u16).to_be_bytes());
    record.extend(hs);
    record
}

/// The version a server answered a greeting with, if it agreed.
pub fn server_hello_version(answer: &[u8]) -> Option<u16> {
    (answer.len() >= 11 && answer[0] == 0x16 && answer[5] == 2)
        .then(|| u16::from_be_bytes([answer[9], answer[10]]))
}

/// Whether a server accepts an old version of the protocol.
fn accepts_legacy(host: &str, to: SocketAddr, version: u16, timeout: Duration) -> Option<bool> {
    let mut sock = TcpStream::connect_timeout(&to, timeout).ok()?;
    let _ = sock.set_read_timeout(Some(timeout));
    sock.write_all(&legacy_hello(host, version)).ok()?;
    let mut buf = [0u8; 1024];
    match sock.read(&mut buf) {
        Ok(0) | Err(_) => Some(false),
        Ok(n) => match server_hello_version(&buf[..n]) {
            Some(v) => Some(v == version),
            None => Some(false),
        },
    }
}

/// Checks the TLS of a server.
pub fn check(host: &str, port: u16, timeout: Duration) -> Result<Report, String> {
    let to = address(host, port)?;
    let p = provider();
    let any = ClientConfig::builder_with_provider(p.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Anything(p.clone())))
        .with_no_client_auth();
    let stream = handshake(any, host, to, timeout)?;
    let chain: Vec<Cert> = stream
        .conn
        .peer_certificates()
        .unwrap_or_default()
        .iter()
        .filter_map(|c| parse_cert(c.as_ref()))
        .collect();
    let protocol = stream
        .conn
        .protocol_version()
        .map(|v| format!("{v:?}"))
        .unwrap_or_default();
    let cipher = stream
        .conn
        .negotiated_cipher_suite()
        .map(|c| format!("{:?}", c.suite()))
        .unwrap_or_default();
    drop(stream);

    let untrusted = {
        use rustls_platform_verifier::BuilderVerifierExt;
        let verified = ClientConfig::builder_with_provider(p)
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_platform_verifier()
            .map_err(|e| e.to_string())?
            .with_no_client_auth();
        handshake(verified, host, to, timeout).err()
    };

    let mut versions = Vec::new();
    for (name, v) in [
        ("TLS 1.3", &rustls::version::TLS13),
        ("TLS 1.2", &rustls::version::TLS12),
    ] {
        let ok = only(v)
            .ok()
            .map(|c| handshake(c, host, to, timeout).is_ok());
        versions.push((name, ok));
    }
    versions.push(("TLS 1.1", accepts_legacy(host, to, 0x0302, timeout)));
    versions.push(("TLS 1.0", accepts_legacy(host, to, 0x0301, timeout)));

    Ok(Report {
        host: host.to_owned(),
        port,
        protocol,
        cipher,
        untrusted,
        chain,
        versions,
    })
}

/// What is right and wrong in a report, at a moment (seconds since 1970).
pub fn findings(r: &Report, now: i64) -> Vec<Finding> {
    let mut out = Vec::new();
    match &r.untrusted {
        Some(why) => out.push(Finding::new("tls_untrusted", Level::Bad, why.clone())),
        None => out.push(Finding::new("tls_trusted", Level::Good, r.protocol.clone())),
    }
    if let Some(leaf) = r.chain.first() {
        let days = (leaf.not_after - now).div_euclid(86_400);
        if leaf.not_after < now {
            out.push(Finding::new("tls_expired", Level::Bad, format!("{days}")));
        } else if days < 21 {
            out.push(Finding::new("tls_expiring", Level::Warn, format!("{days}")));
        } else {
            out.push(Finding::new("tls_valid", Level::Good, format!("{days}")));
        }
        if leaf.not_before > now {
            out.push(Finding::new("tls_not_yet", Level::Bad, String::new()));
        }
        let weak_key = (leaf.key == "RSA" && leaf.bits < 2048)
            || (leaf.key == "EC" && leaf.bits < 256)
            || leaf.key == "DSA";
        if weak_key {
            out.push(Finding::new(
                "tls_weak_key",
                Level::Bad,
                format!("{} {}", leaf.key, leaf.bits),
            ));
        }
        if leaf.weak_signature {
            out.push(Finding::new(
                "tls_weak_signature",
                Level::Bad,
                leaf.signature.clone(),
            ));
        }
        if leaf.self_signed && r.chain.len() == 1 {
            out.push(Finding::new(
                "tls_self_signed",
                Level::Warn,
                leaf.issuer.clone(),
            ));
        }
    }
    let accepted = |name: &str| {
        r.versions
            .iter()
            .find(|(n, _)| *n == name)
            .and_then(|(_, a)| *a)
    };
    let old: Vec<&str> = ["TLS 1.0", "TLS 1.1"]
        .into_iter()
        .filter(|n| accepted(n) == Some(true))
        .collect();
    if !old.is_empty() {
        out.push(Finding::new("tls_old_versions", Level::Bad, old.join(", ")));
    }
    if accepted("TLS 1.3") == Some(false) {
        out.push(Finding::new("tls_no_13", Level::Warn, String::new()));
    }
    out.sort_by_key(|f| f.level);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greets_in_old_versions() {
        let hello = legacy_hello("example.com", 0x0301);
        assert_eq!(&hello[..3], &[0x16, 0x03, 0x01]);
        assert_eq!(
            usize::from(u16::from_be_bytes([hello[3], hello[4]])),
            hello.len() - 5
        );
        assert_eq!(hello[5], 1);
        assert_eq!(&hello[9..11], &[0x03, 0x01]);
        assert!(hello.windows(11).any(|w| w == b"example.com"));
        // No name for an address.
        assert!(
            !legacy_hello("10.0.0.1", 0x0302)
                .windows(8)
                .any(|w| w == b"10.0.0.1")
        );
        let answer = [
            0x16, 0x03, 0x01, 0x00, 0x30, 0x02, 0x00, 0x00, 0x2c, 0x03, 0x01,
        ];
        assert_eq!(server_hello_version(&answer), Some(0x0301));
        assert_eq!(server_hello_version(&[0x15, 0x03, 0x01, 0, 2, 2, 70]), None);
    }

    #[test]
    fn judges_a_report() {
        let now = 1_800_000_000;
        let leaf = Cert {
            subject: "CN=example.com".into(),
            issuer: "CN=example.com".into(),
            not_before: now - 10,
            not_after: now + 5 * 86_400,
            key: "RSA".into(),
            bits: 1024,
            signature: "SHA-1 with RSA".into(),
            weak_signature: true,
            self_signed: true,
            ..Cert::default()
        };
        let r = Report {
            untrusted: Some("UnknownIssuer".into()),
            chain: vec![leaf],
            versions: vec![
                ("TLS 1.3", Some(false)),
                ("TLS 1.2", Some(true)),
                ("TLS 1.1", Some(true)),
                ("TLS 1.0", Some(false)),
            ],
            ..Report::default()
        };
        let ids: Vec<&str> = findings(&r, now).iter().map(|f| f.id).collect();
        for id in [
            "tls_untrusted",
            "tls_expiring",
            "tls_weak_key",
            "tls_weak_signature",
            "tls_self_signed",
            "tls_old_versions",
            "tls_no_13",
        ] {
            assert!(ids.contains(&id), "{id}: {ids:?}");
        }
        let f = findings(&r, now);
        assert_eq!(f[0].level, Level::Bad);
        assert_eq!(
            f.iter()
                .find(|f| f.id == "tls_old_versions")
                .unwrap()
                .detail,
            "TLS 1.1"
        );

        let good = Report {
            protocol: "TLSv1_3".into(),
            chain: vec![Cert {
                not_after: now + 90 * 86_400,
                key: "EC".into(),
                bits: 256,
                ..Cert::default()
            }],
            versions: vec![("TLS 1.3", Some(true)), ("TLS 1.0", Some(false))],
            ..Report::default()
        };
        let f = findings(&good, now);
        assert!(f.iter().all(|f| f.level == Level::Good), "{f:?}");
        assert_eq!(f.iter().find(|f| f.id == "tls_valid").unwrap().detail, "90");
    }

    #[test]
    fn reads_a_certificate() {
        // A certificate made for the test, read back.
        let der = include_bytes!("test_cert.der");
        let c = parse_cert(der).unwrap();
        assert!(c.subject.contains("vyron.test"), "{}", c.subject);
        assert!(c.names.iter().any(|n| n == "vyron.test"), "{:?}", c.names);
        assert_eq!(c.key, "EC");
        assert_eq!(c.bits, 256);
        assert!(c.self_signed);
        assert!(!c.weak_signature);
        assert!(c.not_after > c.not_before);
        assert_eq!(c.sha256.len(), 32 * 3 - 1);
    }
}
