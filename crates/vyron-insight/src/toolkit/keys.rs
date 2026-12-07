//! Keys and certificates pasted or opened: what each block is
//! (certificate, request, public or private key, SSH key), how strong,
//! until when it is valid, and above all whether a private key is there
//! without a passphrase, which should never be shared, committed or
//! pasted into a chat. Everything is read on this computer.

use super::tls::{Cert, parse_cert};
use super::{Finding, Level};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// What a block is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A certificate.
    Certificate(Box<Cert>),
    /// A certificate signing request.
    Request,
    /// A public key: its algorithm and size.
    PublicKey(String, usize),
    /// A private key: whether it is protected by a passphrase.
    PrivateKey {
        /// Its kind, as written: `RSA PRIVATE KEY`, `OPENSSH PRIVATE KEY`…
        label: String,
        /// Whether a passphrase protects it.
        encrypted: bool,
    },
    /// An SSH public key: its algorithm, size and comment.
    SshPublic {
        /// `ssh-ed25519`, `ssh-rsa`…
        algorithm: String,
        /// Its size in bits, when known.
        bits: usize,
        /// The comment after it, often `user@machine`.
        comment: String,
    },
    /// Something else in a PEM block.
    Other(String),
}

/// One block found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// What it is.
    pub kind: Kind,
    /// Its place: the first, second… block.
    pub index: usize,
}

fn pem_blocks(text: &str) -> Vec<(String, Vec<String>, String)> {
    let mut out = Vec::new();
    let mut current: Option<(String, Vec<String>, String)> = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(label) = line
            .strip_prefix("-----BEGIN ")
            .and_then(|l| l.strip_suffix("-----"))
        {
            current = Some((label.to_owned(), Vec::new(), String::new()));
        } else if let Some(label) = line
            .strip_prefix("-----END ")
            .and_then(|l| l.strip_suffix("-----"))
        {
            if let Some(block) = current.take()
                && block.0 == label
            {
                out.push(block);
            }
        } else if let Some((_, headers, body)) = &mut current {
            if line.contains(':') {
                headers.push(line.to_owned());
            } else {
                body.push_str(line);
            }
        }
    }
    out
}

fn read_u32(b: &[u8], at: &mut usize) -> Option<usize> {
    let v = b.get(*at..*at + 4)?;
    *at += 4;
    Some(u32::from_be_bytes([v[0], v[1], v[2], v[3]]) as usize)
}

fn read_string<'a>(b: &'a [u8], at: &mut usize) -> Option<&'a [u8]> {
    let n = read_u32(b, at)?;
    let v = b.get(*at..at.checked_add(n)?)?;
    *at += n;
    Some(v)
}

/// The bits of a big number, as SSH writes it.
fn mpint_bits(n: &[u8]) -> usize {
    let n: &[u8] = match n.iter().position(|&b| b != 0) {
        Some(i) => &n[i..],
        None => return 0,
    };
    (n.len() - 1) * 8 + (8 - n[0].leading_zeros() as usize)
}

/// The algorithm and size of an SSH public key's bytes.
pub fn ssh_key_size(blob: &[u8]) -> Option<(String, usize)> {
    let mut at = 0;
    let algorithm = String::from_utf8(read_string(blob, &mut at)?.to_vec()).ok()?;
    let bits = match algorithm.as_str() {
        "ssh-rsa" => {
            read_string(blob, &mut at)?; // e
            mpint_bits(read_string(blob, &mut at)?)
        }
        "ssh-dss" => mpint_bits(read_string(blob, &mut at)?),
        "ssh-ed25519" | "sk-ssh-ed25519@openssh.com" => 256,
        a if a.starts_with("ecdsa-sha2-nistp") || a.starts_with("sk-ecdsa-sha2-nistp") => a
            .rsplit("nistp")
            .next()
            .and_then(|n| n.split('@').next())
            .and_then(|n| n.parse().ok())
            .unwrap_or(0),
        _ => 0,
    };
    Some((algorithm, bits))
}

/// Whether an `OPENSSH PRIVATE KEY` is protected by a passphrase.
fn openssh_encrypted(der: &[u8]) -> bool {
    let Some(rest) = der.strip_prefix(b"openssh-key-v1\0") else {
        return true;
    };
    let mut at = 0;
    read_string(rest, &mut at).is_none_or(|cipher| cipher != b"none")
}

fn public_key_size(der: &[u8]) -> (String, usize) {
    use x509_parser::prelude::FromDer;
    use x509_parser::public_key::PublicKey;
    use x509_parser::x509::SubjectPublicKeyInfo;
    match SubjectPublicKeyInfo::from_der(der) {
        Ok((_, spki)) => match spki.parsed() {
            Ok(PublicKey::RSA(rsa)) => ("RSA".into(), rsa.key_size()),
            Ok(PublicKey::EC(ec)) => ("EC".into(), ec.key_size()),
            Ok(PublicKey::DSA(_)) => ("DSA".into(), 0),
            _ => match spki.algorithm.algorithm.to_id_string().as_str() {
                "1.3.101.112" => ("Ed25519".into(), 256),
                "1.3.101.113" => ("Ed448".into(), 456),
                _ => ("?".into(), 0),
            },
        },
        Err(_) => ("?".into(), 0),
    }
}

/// The text of a file of keys: as it is, or, for a binary (DER)
/// certificate, written as PEM.
pub fn as_text(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    let body = STANDARD.encode(bytes);
    let lines: Vec<&str> = body
        .as_bytes()
        .chunks(64)
        .filter_map(|c| std::str::from_utf8(c).ok())
        .collect();
    format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
        lines.join("\n")
    )
}

/// Every block of the text: PEM blocks and SSH public keys.
pub fn parse(text: &str) -> Vec<Item> {
    let mut out = Vec::new();
    for (label, headers, body) in pem_blocks(text) {
        let der = STANDARD.decode(body.as_bytes()).unwrap_or_default();
        let kind = match label.as_str() {
            "CERTIFICATE" | "TRUSTED CERTIFICATE" | "X509 CERTIFICATE" => match parse_cert(&der) {
                Some(c) => Kind::Certificate(Box::new(c)),
                None => Kind::Other(label.clone()),
            },
            "CERTIFICATE REQUEST" | "NEW CERTIFICATE REQUEST" => Kind::Request,
            "PUBLIC KEY" => {
                let (a, b) = public_key_size(&der);
                Kind::PublicKey(a, b)
            }
            "ENCRYPTED PRIVATE KEY" => Kind::PrivateKey {
                label: label.clone(),
                encrypted: true,
            },
            "OPENSSH PRIVATE KEY" => Kind::PrivateKey {
                label: label.clone(),
                encrypted: openssh_encrypted(&der),
            },
            l if l.ends_with("PRIVATE KEY") => Kind::PrivateKey {
                label: label.clone(),
                encrypted: headers.iter().any(|h| h.contains("ENCRYPTED")),
            },
            _ => Kind::Other(label.clone()),
        };
        out.push(kind);
    }
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let (Some(algorithm), Some(blob)) = (words.next(), words.next()) else {
            continue;
        };
        if !(algorithm.starts_with("ssh-")
            || algorithm.starts_with("ecdsa-")
            || algorithm.starts_with("sk-"))
        {
            continue;
        }
        let Ok(bytes) = STANDARD.decode(blob) else {
            continue;
        };
        let Some((name, bits)) = ssh_key_size(&bytes) else {
            continue;
        };
        if name != algorithm {
            continue;
        }
        out.push(Kind::SshPublic {
            algorithm: name,
            bits,
            comment: words.collect::<Vec<_>>().join(" "),
        });
    }
    out.into_iter()
        .enumerate()
        .map(|(i, kind)| Item { kind, index: i + 1 })
        .collect()
}

fn weak(algorithm: &str, bits: usize) -> bool {
    match algorithm {
        "RSA" | "ssh-rsa" => bits < 2048,
        "DSA" | "ssh-dss" => true,
        "EC" => bits < 256,
        _ => false,
    }
}

/// What the blocks show, the most worrying first.
pub fn findings(items: &[Item], now: i64) -> Vec<Finding> {
    let mut out = Vec::new();
    for item in items {
        let n = item.index;
        match &item.kind {
            Kind::PrivateKey { label, encrypted } => {
                if *encrypted {
                    out.push(Finding::new(
                        "key_private_protected",
                        Level::Info,
                        format!("#{n} {label}"),
                    ));
                } else {
                    out.push(Finding::new(
                        "key_private",
                        Level::Bad,
                        format!("#{n} {label}"),
                    ));
                }
            }
            Kind::Certificate(c) => {
                let days = (c.not_after - now).div_euclid(86_400);
                let who = c
                    .names
                    .first()
                    .cloned()
                    .unwrap_or_else(|| c.subject.clone());
                if c.not_after < now {
                    out.push(Finding::new(
                        "tls_expired",
                        Level::Bad,
                        format!("#{n} {who}: {days}"),
                    ));
                } else if days < 21 {
                    out.push(Finding::new(
                        "tls_expiring",
                        Level::Warn,
                        format!("#{n} {who}: {days}"),
                    ));
                } else {
                    out.push(Finding::new(
                        "tls_valid",
                        Level::Good,
                        format!("#{n} {who}: {days}"),
                    ));
                }
                if c.not_before > now {
                    out.push(Finding::new(
                        "tls_not_yet",
                        Level::Bad,
                        format!("#{n} {who}"),
                    ));
                }
                if weak(&c.key, c.bits) {
                    out.push(Finding::new(
                        "tls_weak_key",
                        Level::Bad,
                        format!("#{n} {} {}", c.key, c.bits),
                    ));
                }
                if c.weak_signature {
                    out.push(Finding::new(
                        "tls_weak_signature",
                        Level::Bad,
                        format!("#{n} {}", c.signature),
                    ));
                }
                if c.self_signed {
                    out.push(Finding::new(
                        "tls_self_signed",
                        Level::Warn,
                        format!("#{n} {who}"),
                    ));
                }
            }
            Kind::PublicKey(a, bits) if weak(a, *bits) => {
                out.push(Finding::new(
                    "key_weak",
                    Level::Bad,
                    format!("#{n} {a} {bits}"),
                ));
            }
            Kind::SshPublic {
                algorithm, bits, ..
            } if weak(algorithm, *bits) => {
                out.push(Finding::new(
                    "key_weak",
                    Level::Bad,
                    format!("#{n} {algorithm} {bits}"),
                ));
            }
            _ => {}
        }
    }
    out.sort_by_key(|f| f.level);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ssh_string(out: &mut Vec<u8>, b: &[u8]) {
        out.extend_from_slice(&(b.len() as u32).to_be_bytes());
        out.extend_from_slice(b);
    }

    fn rsa_line(bits: usize) -> String {
        let mut blob = Vec::new();
        ssh_string(&mut blob, b"ssh-rsa");
        ssh_string(&mut blob, &[1, 0, 1]);
        let mut n = vec![0u8];
        n.push(0x80);
        n.extend(std::iter::repeat_n(0x11, bits / 8 - 1));
        ssh_string(&mut blob, &n);
        format!("ssh-rsa {} nora@laptop", STANDARD.encode(blob))
    }

    fn openssh_private(cipher: &[u8]) -> String {
        let mut der = b"openssh-key-v1\0".to_vec();
        ssh_string(&mut der, cipher);
        ssh_string(&mut der, b"none");
        let body = STANDARD.encode(der);
        // Built at run time, so no key-looking block sits in the code.
        let label = ["OPENSSH", "PRIVATE", "KEY"].join(" ");
        format!("-----BEGIN {label}-----\n{body}\n-----END {label}-----\n")
    }

    #[test]
    fn ssh_public_keys_are_measured() {
        let items = parse(&format!("{}\n{}\n", rsa_line(1024), rsa_line(4096)));
        assert_eq!(items.len(), 2);
        match &items[1].kind {
            Kind::SshPublic {
                algorithm,
                bits,
                comment,
            } => {
                assert_eq!(algorithm, "ssh-rsa");
                assert_eq!(*bits, 4096);
                assert_eq!(comment, "nora@laptop");
            }
            k => panic!("{k:?}"),
        }
        let f = findings(&items, 0);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].id, "key_weak");
        assert!(f[0].detail.contains("1024"));
    }

    #[test]
    fn a_private_key_without_passphrase_is_flagged() {
        let open = parse(&openssh_private(b"none"));
        assert_eq!(findings(&open, 0)[0].id, "key_private");
        assert_eq!(findings(&open, 0)[0].level, Level::Bad);
        let locked = parse(&openssh_private(b"aes256-ctr"));
        assert_eq!(findings(&locked, 0)[0].id, "key_private_protected");
    }

    #[test]
    fn a_certificate_is_read() {
        let der = include_bytes!("test_cert.der");
        let pem = format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
            STANDARD.encode(der)
        );
        let items = parse(&pem);
        assert_eq!(items.len(), 1);
        assert_eq!(parse(&as_text(der)), items);
        let Kind::Certificate(c) = &items[0].kind else {
            panic!("{:?}", items[0].kind);
        };
        let ids: Vec<&str> = findings(&items, c.not_after + 86_400)
            .iter()
            .map(|f| f.id)
            .collect();
        assert!(ids.contains(&"tls_expired"));
        assert!(ids.contains(&"tls_self_signed"));
        assert!(parse("nothing here").is_empty());
    }
}
