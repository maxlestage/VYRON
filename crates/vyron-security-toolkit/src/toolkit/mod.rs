//! Security Toolkit: the everyday tools of a security distribution, made
//! simple and kept on the side of defence. What one's own machine or
//! server lets in from the network (ports and the services behind them),
//! how well its HTTPS is set up (protocols, certificate), whether its
//! domain can be used to send mail in its name (SPF, DMARC, DKIM) and
//! what else it exposes (DNSSEC, CAA), the names under it that public
//! certificate logs give away, how strong a password is and whether it
//! has leaked (without it ever leaving the computer), what kind of hash a
//! string is and the checksums of a file, whether an e-mail is what it
//! says (its headers), and what a key or certificate is and whether a
//! private key lies unprotected, and the traces attacks leave in a
//! server's logs.
//!
//! Nothing here attacks: there are no exploits, no password cracking, no
//! payloads. Active checks (the ports) are for targets of one's own or
//! that one may test; the interface asks before any that is not this
//! computer.

pub mod beside;
pub mod dns;
pub mod hashes;
pub mod keys;
pub mod mail;
pub mod passwords;
pub mod ports;
pub mod subdomains;
pub mod tls;
pub mod traces;

use std::net::IpAddr;

/// How a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// To fix.
    Bad,
    /// To look at.
    Warn,
    /// Good to know.
    Info,
    /// As it should be.
    Good,
}

/// One thing found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Which, for its title and advice: `tls_expired`, `spf_missing`…
    pub id: &'static str,
    /// How it is.
    pub level: Level,
    /// What was seen.
    pub detail: String,
}

impl Finding {
    /// A finding.
    pub fn new(id: &'static str, level: Level, detail: impl Into<String>) -> Finding {
        Finding {
            id,
            level,
            detail: detail.into(),
        }
    }
}

/// The host of what was typed: an address, a host and port, a URL.
pub fn host_of(target: &str) -> String {
    let mut t = target.trim();
    if let Some(i) = t.find("://") {
        t = &t[i + 3..];
    }
    let t = t.split(['/', '?', '#']).next().unwrap_or("");
    let t = t.rsplit('@').next().unwrap_or("");
    if let Some(rest) = t.strip_prefix('[') {
        return rest.split(']').next().unwrap_or("").to_ascii_lowercase();
    }
    // One colon: a port. More: an IPv6 address.
    let host = if t.matches(':').count() == 1 {
        t.split(':').next().unwrap_or("")
    } else {
        t
    };
    host.trim_end_matches('.').to_ascii_lowercase()
}

/// The port of what was typed, if it says one.
pub fn port_of(target: &str) -> Option<u16> {
    let mut t = target.trim();
    if let Some(i) = t.find("://") {
        t = &t[i + 3..];
    }
    let t = t.split(['/', '?', '#']).next().unwrap_or("");
    let t = t.rsplit('@').next().unwrap_or("");
    if let Some(rest) = t.strip_prefix('[') {
        return rest.split("]:").nth(1)?.parse().ok();
    }
    if t.matches(':').count() == 1 {
        t.split(':').nth(1)?.parse().ok()
    } else {
        None
    }
}

/// Whether a host is this computer.
pub fn is_loopback(host: &str) -> bool {
    let h = host.trim().trim_matches(['[', ']']).to_ascii_lowercase();
    h == "localhost"
        || h.ends_with(".localhost")
        || h.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Whether a host is on a private network: this computer, the local
/// network, names that never leave it.
pub fn is_private(host: &str) -> bool {
    let h = host.trim().trim_matches(['[', ']']).to_ascii_lowercase();
    if is_loopback(&h) {
        return true;
    }
    if [".local", ".lan", ".home.arpa", ".internal"]
        .iter()
        .any(|s| h.ends_with(s))
    {
        return true;
    }
    match h.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => v4.is_private() || v4.is_link_local(),
        Ok(IpAddr::V6(v6)) => {
            let first = v6.segments()[0];
            (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
        Err(_) => false,
    }
}

/// Whether a name looks like a domain or a host one may type.
pub fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && (host.parse::<IpAddr>().is_ok()
            || host.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            }))
}

/// Every finding, by its id.
pub const IDS: [&str; 65] = [
    "p_telnet",
    "p_ftp",
    "p_smb",
    "p_vnc",
    "p_docker",
    "p_database",
    "p_remote_desktop",
    "p_cluster",
    "p_internal",
    "p_mail_clear",
    "p_http",
    "p_ssh",
    "p_dev",
    "tls_untrusted",
    "tls_trusted",
    "tls_expired",
    "tls_expiring",
    "tls_valid",
    "tls_not_yet",
    "tls_weak_key",
    "tls_weak_signature",
    "tls_self_signed",
    "tls_old_versions",
    "tls_no_13",
    "dns_no_mx",
    "spf_missing",
    "spf_ok",
    "spf_soft",
    "spf_open",
    "spf_lookups",
    "spf_many",
    "dmarc_missing",
    "dmarc_ok",
    "dmarc_none",
    "dmarc_no_reports",
    "dkim_unknown",
    "dkim_ok",
    "mta_sts_missing",
    "caa_missing",
    "caa_ok",
    "dnssec_ok",
    "dnssec_off",
    "mail_spf_fail",
    "mail_dkim_fail",
    "mail_dmarc_fail",
    "mail_auth_missing",
    "mail_auth_ok",
    "mail_dkim_other",
    "mail_reply_to",
    "mail_return_path",
    "mail_display_name",
    "mail_lookalike",
    "mail_delay",
    "key_private",
    "key_private_protected",
    "key_weak",
    "trace_bruteforce",
    "trace_breach",
    "trace_root_login",
    "trace_password_login",
    "trace_exposed",
    "trace_probes",
    "trace_injection",
    "trace_scanners",
    "trace_ok",
];

/// Every way a password is weakened, by its id.
pub const PASSWORD_WARNINGS: [&str; 7] = [
    "short",
    "common",
    "word_digits",
    "sequence",
    "repeat",
    "date",
    "one_kind",
];

/// Text of the network kept printable and short.
pub(crate) fn printable(bytes: &[u8], most: usize) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut out: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if out.chars().count() > most {
        out = out.chars().take(most).collect::<String>() + "…";
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hosts_and_ports_from_what_is_typed() {
        assert_eq!(host_of("https://Nora@Example.com:8443/a?b"), "example.com");
        assert_eq!(port_of("https://example.com:8443/a"), Some(8443));
        assert_eq!(host_of("example.com."), "example.com");
        assert_eq!(port_of("example.com"), None);
        assert_eq!(host_of("[::1]:8080"), "::1");
        assert_eq!(port_of("[::1]:8080"), Some(8080));
        assert_eq!(host_of("fe80::1"), "fe80::1");
        assert_eq!(port_of("fe80::1"), None);
    }

    #[test]
    fn knows_what_is_local() {
        for h in ["localhost", "127.0.0.1", "::1", "app.localhost"] {
            assert!(is_loopback(h), "{h}");
            assert!(is_private(h), "{h}");
        }
        for h in [
            "192.168.1.10",
            "10.0.0.2",
            "172.20.1.1",
            "nas.local",
            "fd00::1",
        ] {
            assert!(!is_loopback(h), "{h}");
            assert!(is_private(h), "{h}");
        }
        for h in ["example.com", "8.8.8.8", "172.32.0.1", "2001:db8::1"] {
            assert!(!is_private(h), "{h}");
        }
        assert!(valid_host("mail.example.com"));
        assert!(valid_host("10.0.0.1"));
        assert!(!valid_host("exa mple.com"));
        assert!(!valid_host("-bad.example.com"));
        assert!(!valid_host(""));
    }

    #[test]
    fn keeps_network_text_printable() {
        assert_eq!(
            printable(b"SSH-2.0-OpenSSH_9.6\r\n\x00", 80),
            "SSH-2.0-OpenSSH_9.6"
        );
        assert_eq!(printable(b"abcdef", 3), "abc…");
    }
}
