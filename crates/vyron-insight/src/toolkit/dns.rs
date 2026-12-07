//! What the DNS of a domain says, and whether its mail can be forged: its
//! addresses, name servers, mail servers, SPF, DMARC and DKIM records,
//! CAA, MTA-STS and TLS reports, and whether its answers are signed
//! (DNSSEC). Asked over HTTPS of public resolvers, the way a browser does.

use super::{Finding, Level};
use std::time::Duration;

/// An answer of the resolver.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Answer {
    /// 0: found; 3: no such name.
    pub status: u32,
    /// The answer is signed and was checked (DNSSEC).
    pub secure: bool,
    /// The records of the type asked: their data.
    pub records: Vec<String>,
}

/// The numbers of the types of records.
pub fn type_number(kind: &str) -> u16 {
    match kind {
        "A" => 1,
        "NS" => 2,
        "CNAME" => 5,
        "MX" => 15,
        "TXT" => 16,
        "AAAA" => 28,
        "CAA" => 257,
        _ => 0,
    }
}

/// Reads the JSON answer of a resolver, keeping the records of a type.
pub fn parse(json: &str, kind: &str) -> Option<Answer> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let want = type_number(kind);
    let records = v
        .get("Answer")
        .and_then(|a| a.as_array())
        .map(|a| {
            a.iter()
                .filter(|r| r.get("type").and_then(|t| t.as_u64()) == Some(u64::from(want)))
                .filter_map(|r| r.get("data")?.as_str())
                .map(|d| {
                    if kind == "TXT" {
                        txt(d)
                    } else {
                        d.trim_end_matches('.').to_owned()
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Answer {
        status: v.get("Status")?.as_u64()? as u32,
        secure: v.get("AD").and_then(|a| a.as_bool()).unwrap_or(false),
        records,
    })
}

/// A TXT record as one text: `"v=spf1 " "-all"` is `v=spf1 -all`.
pub fn txt(data: &str) -> String {
    let d = data.trim();
    if !d.starts_with('"') {
        return d.to_owned();
    }
    let mut out = String::new();
    let mut inside = false;
    let mut escaped = false;
    for c in d.chars() {
        if escaped {
            out.push(c);
            escaped = false;
        } else if c == '\\' && inside {
            escaped = true;
        } else if c == '"' {
            inside = !inside;
        } else if inside {
            out.push(c);
        }
    }
    out
}

/// Asks a name, of a type.
pub fn query(name: &str, kind: &str) -> Result<Answer, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut last = String::new();
    for base in [
        "https://cloudflare-dns.com/dns-query",
        "https://dns.google/resolve",
    ] {
        let res = agent
            .get(base)
            .query("name", name)
            .query("type", kind)
            .header("Accept", "application/dns-json")
            .call();
        match res {
            Ok(mut r) if r.status() == 200 => {
                let body = r.body_mut().read_to_string().map_err(|e| e.to_string())?;
                if let Some(a) = parse(&body, kind) {
                    return Ok(a);
                }
                last = "unreadable answer".into();
            }
            Ok(r) => last = format!("HTTP {}", r.status()),
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

/// The selectors of DKIM keys most often used.
pub const DKIM_SELECTORS: [&str; 12] = [
    "default",
    "google",
    "selector1",
    "selector2",
    "k1",
    "k2",
    "s1",
    "s2",
    "mail",
    "dkim",
    "zoho",
    "protonmail",
];

/// What the DNS of a domain says.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Domain {
    /// The domain.
    pub name: String,
    /// Its IPv4 addresses.
    pub a: Vec<String>,
    /// Its IPv6 addresses.
    pub aaaa: Vec<String>,
    /// Its name servers.
    pub ns: Vec<String>,
    /// Its mail servers.
    pub mx: Vec<String>,
    /// Its SPF records (there should be one).
    pub spf: Vec<String>,
    /// Its DMARC records.
    pub dmarc: Vec<String>,
    /// The DKIM keys found: selector and record.
    pub dkim: Vec<(String, String)>,
    /// Its CAA records.
    pub caa: Vec<String>,
    /// Its MTA-STS record.
    pub mta_sts: Option<String>,
    /// Its TLS-RPT record.
    pub tls_rpt: Option<String>,
    /// Its answers are signed (DNSSEC).
    pub dnssec: bool,
}

/// Asks everything of a domain, a few questions at once.
pub fn lookup(domain: &str) -> Result<Domain, String> {
    let d = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    let first = query(&d, "A")?;
    if first.status == 3 {
        return Err(format!("{d}: NXDOMAIN"));
    }
    let asks: Vec<(String, &str)> = vec![
        (d.clone(), "AAAA"),
        (d.clone(), "NS"),
        (d.clone(), "MX"),
        (d.clone(), "TXT"),
        (format!("_dmarc.{d}"), "TXT"),
        (d.clone(), "CAA"),
        (format!("_mta-sts.{d}"), "TXT"),
        (format!("_smtp._tls.{d}"), "TXT"),
    ];
    let dkim: Vec<(String, &str)> = DKIM_SELECTORS
        .iter()
        .map(|s| (format!("{s}._domainkey.{d}"), "TXT"))
        .collect();
    let all: Vec<(String, &str)> = asks.into_iter().chain(dkim).collect();
    let answers: Vec<Option<Answer>> = std::thread::scope(|scope| {
        let handles: Vec<_> = all
            .iter()
            .map(|(name, kind)| scope.spawn(move || query(name, kind).ok()))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().ok().flatten())
            .collect()
    });
    let records = |i: usize| {
        answers[i]
            .as_ref()
            .map(|a| a.records.clone())
            .unwrap_or_default()
    };
    let txt = records(3);
    let mut mx: Vec<String> = records(2);
    mx.sort_by_key(|m| {
        m.split_whitespace()
            .next()
            .and_then(|p| p.parse::<u32>().ok())
            .unwrap_or(0)
    });
    Ok(Domain {
        name: d.clone(),
        a: first.records.clone(),
        aaaa: records(0),
        ns: records(1),
        mx,
        spf: txt
            .iter()
            .filter(|t| t.to_ascii_lowercase().starts_with("v=spf1"))
            .cloned()
            .collect(),
        dmarc: records(4)
            .into_iter()
            .filter(|t| t.to_ascii_lowercase().starts_with("v=dmarc1"))
            .collect(),
        caa: records(5),
        mta_sts: records(6)
            .into_iter()
            .find(|t| t.to_ascii_lowercase().starts_with("v=stsv1")),
        tls_rpt: records(7)
            .into_iter()
            .find(|t| t.to_ascii_lowercase().starts_with("v=tlsrptv1")),
        dkim: DKIM_SELECTORS
            .iter()
            .enumerate()
            .filter_map(|(k, s)| {
                let r = records(8 + k).into_iter().find(|t| t.contains("p="))?;
                Some(((*s).to_owned(), r))
            })
            .collect(),
        dnssec: first.secure,
    })
}

/// How many DNS lookups an SPF record makes (no more than 10 are allowed).
pub fn spf_lookups(spf: &str) -> usize {
    spf.split_whitespace()
        .map(|t| {
            t.trim_start_matches(['+', '-', '~', '?'])
                .to_ascii_lowercase()
        })
        .filter(|t| {
            t.starts_with("include:")
                || t == "a"
                || t.starts_with("a:")
                || t.starts_with("a/")
                || t == "mx"
                || t.starts_with("mx:")
                || t.starts_with("mx/")
                || t == "ptr"
                || t.starts_with("ptr:")
                || t.starts_with("exists:")
                || t.starts_with("redirect=")
        })
        .count()
}

/// The `all` of an SPF record: `-`, `~`, `?`, `+`, or None.
pub fn spf_all(spf: &str) -> Option<char> {
    spf.split_whitespace().find_map(|t| {
        let t = t.to_ascii_lowercase();
        match t.as_str() {
            "all" | "+all" => Some('+'),
            "-all" => Some('-'),
            "~all" => Some('~'),
            "?all" => Some('?'),
            _ => None,
        }
    })
}

/// A tag of a DMARC record: `p` of `v=DMARC1; p=reject`.
pub fn dmarc_tag(record: &str, tag: &str) -> Option<String> {
    record.split(';').find_map(|part| {
        let (k, v) = part.split_once('=')?;
        k.trim()
            .eq_ignore_ascii_case(tag)
            .then(|| v.trim().to_owned())
    })
}

/// What is right and wrong in what the DNS says.
pub fn findings(d: &Domain) -> Vec<Finding> {
    let mut out = Vec::new();
    let sends = !d.mx.is_empty();
    if !sends {
        out.push(Finding::new("dns_no_mx", Level::Info, String::new()));
    }
    match d.spf.as_slice() {
        [] => out.push(Finding::new(
            "spf_missing",
            if sends { Level::Bad } else { Level::Warn },
            String::new(),
        )),
        [one] => {
            match spf_all(one) {
                Some('-') => out.push(Finding::new("spf_ok", Level::Good, one.clone())),
                Some('~') => out.push(Finding::new("spf_soft", Level::Info, one.clone())),
                _ if one.to_ascii_lowercase().contains("redirect=") => {
                    out.push(Finding::new("spf_ok", Level::Good, one.clone()))
                }
                _ => out.push(Finding::new("spf_open", Level::Bad, one.clone())),
            }
            let n = spf_lookups(one);
            if n > 10 {
                out.push(Finding::new("spf_lookups", Level::Bad, n.to_string()));
            }
        }
        many => out.push(Finding::new("spf_many", Level::Bad, many.join(" | "))),
    }
    match d.dmarc.first() {
        None => out.push(Finding::new(
            "dmarc_missing",
            if sends { Level::Bad } else { Level::Warn },
            String::new(),
        )),
        Some(r) => {
            let p = dmarc_tag(r, "p").unwrap_or_default().to_ascii_lowercase();
            if p == "reject" || p == "quarantine" {
                out.push(Finding::new("dmarc_ok", Level::Good, r.clone()));
            } else {
                out.push(Finding::new("dmarc_none", Level::Warn, r.clone()));
            }
            if dmarc_tag(r, "rua").is_none() {
                out.push(Finding::new("dmarc_no_reports", Level::Info, String::new()));
            }
        }
    }
    if sends {
        if d.dkim.is_empty() {
            out.push(Finding::new("dkim_unknown", Level::Info, String::new()));
        } else {
            let names: Vec<&str> = d.dkim.iter().map(|(s, _)| s.as_str()).collect();
            out.push(Finding::new("dkim_ok", Level::Good, names.join(", ")));
        }
        if d.mta_sts.is_none() {
            out.push(Finding::new("mta_sts_missing", Level::Info, String::new()));
        }
    }
    if d.caa.is_empty() {
        out.push(Finding::new("caa_missing", Level::Info, String::new()));
    } else {
        out.push(Finding::new("caa_ok", Level::Good, d.caa.join(" | ")));
    }
    if d.dnssec {
        out.push(Finding::new("dnssec_ok", Level::Good, String::new()));
    } else {
        out.push(Finding::new("dnssec_off", Level::Warn, String::new()));
    }
    out.sort_by_key(|f| f.level);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_answers_of_resolvers() {
        let json = r#"{"Status":0,"TC":false,"AD":true,"Answer":[
            {"name":"example.com","type":5,"TTL":60,"data":"alias.example.net."},
            {"name":"example.com","type":16,"TTL":60,"data":"\"v=spf1 include:_spf.example.net \" \"-all\""},
            {"name":"example.com","type":16,"TTL":60,"data":"\"say \\\"hi\\\"\""}]}"#;
        let a = parse(json, "TXT").unwrap();
        assert_eq!(a.status, 0);
        assert!(a.secure);
        assert_eq!(
            a.records,
            vec!["v=spf1 include:_spf.example.net -all", "say \"hi\""]
        );
        let c = parse(json, "CNAME").unwrap();
        assert_eq!(c.records, vec!["alias.example.net"]);
        let none = parse(r#"{"Status":3}"#, "A").unwrap();
        assert_eq!(none.status, 3);
        assert!(none.records.is_empty());
        assert!(parse("nope", "A").is_none());
    }

    #[test]
    fn reads_spf_and_dmarc() {
        let spf = "v=spf1 a mx include:a.example include:b.example ip4:192.0.2.0/24 ~all";
        assert_eq!(spf_lookups(spf), 4);
        assert_eq!(spf_all(spf), Some('~'));
        assert_eq!(spf_all("v=spf1 +all"), Some('+'));
        assert_eq!(spf_all("v=spf1 include:x"), None);
        let r = "v=DMARC1; p=none; rua=mailto:dmarc@example.com";
        assert_eq!(dmarc_tag(r, "p").as_deref(), Some("none"));
        assert_eq!(
            dmarc_tag(r, "RUA").as_deref(),
            Some("mailto:dmarc@example.com")
        );
        assert_eq!(dmarc_tag(r, "sp"), None);
    }

    #[test]
    fn judges_a_domain() {
        let open = Domain {
            mx: vec!["10 mx.example.com".into()],
            spf: vec!["v=spf1 ?all".into()],
            dmarc: vec!["v=DMARC1; p=none".into()],
            ..Domain::default()
        };
        let ids: Vec<(&str, Level)> = findings(&open).iter().map(|f| (f.id, f.level)).collect();
        for want in [
            ("spf_open", Level::Bad),
            ("dmarc_none", Level::Warn),
            ("dmarc_no_reports", Level::Info),
            ("dkim_unknown", Level::Info),
            ("mta_sts_missing", Level::Info),
            ("caa_missing", Level::Info),
            ("dnssec_off", Level::Warn),
        ] {
            assert!(ids.contains(&want), "{want:?}: {ids:?}");
        }
        let many = Domain {
            mx: vec!["10 mx.example.com".into()],
            spf: vec!["v=spf1 -all".into(), "v=spf1 ~all".into()],
            ..Domain::default()
        };
        let ids: Vec<&str> = findings(&many).iter().map(|f| f.id).collect();
        assert!(ids.contains(&"spf_many") && ids.contains(&"dmarc_missing"));

        let good = Domain {
            mx: vec!["10 mx.example.com".into()],
            spf: vec!["v=spf1 include:_spf.example.net -all".into()],
            dmarc: vec!["v=DMARC1; p=reject; rua=mailto:r@example.com".into()],
            dkim: vec![("selector1".into(), "v=DKIM1; k=rsa; p=MIIB".into())],
            caa: vec!["0 issue \"letsencrypt.org\"".into()],
            mta_sts: Some("v=STSv1; id=1".into()),
            dnssec: true,
            ..Domain::default()
        };
        let f = findings(&good);
        assert!(f.iter().all(|f| f.level == Level::Good), "{f:?}");
        // A domain that sends no mail: SPF and DMARC still say so.
        let quiet = findings(&Domain::default());
        assert!(quiet.iter().any(|f| f.id == "dns_no_mx"));
        assert!(
            quiet
                .iter()
                .any(|f| f.id == "spf_missing" && f.level == Level::Warn)
        );
    }
}
