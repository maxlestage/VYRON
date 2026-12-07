//! The headers of an e-mail, read to tell whether it is what it says:
//! who really sent it, which servers it went through and how long it
//! waited in each, what the receiving server found of its SPF, DKIM and
//! DMARC, and the signs of phishing (an answer that goes elsewhere, a
//! name that pretends to be another address, a domain written with
//! look-alike letters). Everything is read from the text pasted: nothing
//! is sent anywhere.

use super::{Finding, Level};

/// A server the message went through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hop {
    /// The server that handed it over, as it named itself.
    pub from: String,
    /// The server that received it.
    pub by: String,
    /// The address of the server that handed it over, when written.
    pub ip: Option<String>,
    /// When it was received, in seconds since 1970.
    pub when: Option<i64>,
    /// How long it waited since the hop before, in seconds.
    pub delay: Option<i64>,
}

/// What the headers say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Headers {
    /// The name shown for the sender.
    pub from_name: String,
    /// The address of the sender.
    pub from: String,
    /// Where answers go, when it is set.
    pub reply_to: Option<String>,
    /// Where bounces go.
    pub return_path: Option<String>,
    /// The subject.
    pub subject: String,
    /// The date the sender gave.
    pub date: String,
    /// The identifier of the message.
    pub message_id: String,
    /// The servers it went through, the first one first.
    pub hops: Vec<Hop>,
    /// What the receiving server found of SPF.
    pub spf: Option<String>,
    /// Of DKIM.
    pub dkim: Option<String>,
    /// Of DMARC.
    pub dmarc: Option<String>,
    /// The domains that signed it (DKIM `d=`).
    pub signed_by: Vec<String>,
}

/// The header fields, unfolded, until the first empty line.
pub fn fields(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            if out.is_empty() {
                continue;
            }
            break;
        }
        if line.starts_with([' ', '\t']) {
            if let Some((_, v)) = out.last_mut() {
                v.push(' ');
                v.push_str(line.trim());
            }
            continue;
        }
        if let Some((name, value)) = line.split_once(':')
            && !name.is_empty()
            && !name.contains(' ')
        {
            out.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
    }
    out
}

/// The name and address of `Name <address>` or of a bare address.
pub fn address(value: &str) -> (String, String) {
    let value = value.trim();
    if let (Some(open), Some(close)) = (value.rfind('<'), value.rfind('>'))
        && open < close
    {
        let name = value[..open].trim().trim_matches('"').trim().to_owned();
        return (name, value[open + 1..close].trim().to_ascii_lowercase());
    }
    let bare = value
        .split_whitespace()
        .find(|w| w.contains('@'))
        .unwrap_or(value)
        .trim_matches(['(', ')', '"', '<', '>'])
        .to_ascii_lowercase();
    (String::new(), bare)
}

/// The domain of an address.
pub fn domain_of(address: &str) -> String {
    address
        .rsplit('@')
        .next()
        .unwrap_or("")
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

/// The domain an organisation registered: `mail.shop.example.co.uk`
/// gives `example.co.uk`. A close guess, without the whole public
/// suffix list.
pub fn organisation(domain: &str) -> String {
    let labels: Vec<&str> = domain.split('.').filter(|l| !l.is_empty()).collect();
    let n = labels.len();
    if n <= 2 {
        return labels.join(".");
    }
    let second = labels[n - 2];
    let take = if labels[n - 1].len() == 2
        && ["co", "com", "org", "net", "gov", "ac", "edu", "gouv", "gob"].contains(&second)
    {
        3
    } else {
        2
    };
    labels[n - take..].join(".")
}

/// What a method found, in `Authentication-Results`: `spf=pass …`.
pub fn result_of(value: &str, method: &str) -> Option<String> {
    let lower = value.to_ascii_lowercase();
    let key = format!("{method}=");
    let mut from = 0;
    while let Some(i) = lower[from..].find(&key) {
        let at = from + i;
        let before = lower[..at].chars().next_back();
        if before.is_none_or(|c| c == ';' || c.is_whitespace()) {
            let rest = &lower[at + key.len()..];
            let word: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if !word.is_empty() {
                return Some(word);
            }
        }
        from = at + key.len();
    }
    None
}

fn hop(value: &str) -> Hop {
    let (route, date) = match value.rfind(';') {
        Some(i) => (&value[..i], value[i + 1..].trim()),
        None => (value, ""),
    };
    let word_after = |key: &str| -> String {
        let lower = route.to_ascii_lowercase();
        let mut it = lower
            .split_whitespace()
            .zip(route.split_whitespace())
            .skip_while(|(w, _)| *w != key);
        it.next();
        it.next()
            .map(|(_, w)| w.trim_matches(['(', ')', ';']).to_owned())
            .unwrap_or_default()
    };
    let ip = route.find('[').and_then(|i| {
        let rest = &route[i + 1..];
        let end = rest.find(']')?;
        let ip = rest[..end].trim_start_matches("IPv6:");
        ip.parse::<std::net::IpAddr>().ok().map(|a| a.to_string())
    });
    Hop {
        from: word_after("from"),
        by: word_after("by"),
        ip,
        when: when(date),
        delay: None,
    }
}

/// The time of an e-mail date, in seconds since 1970.
pub fn when(date: &str) -> Option<i64> {
    let date = date.trim();
    if date.is_empty() {
        return None;
    }
    // Some servers add the zone's name after the offset: `(UTC)`.
    let date = match date.find(" (") {
        Some(i) => &date[..i],
        None => date,
    };
    jiff::fmt::rfc2822::parse(date)
        .ok()
        .map(|z| z.timestamp().as_second())
}

/// Reads the headers pasted, or nothing if there is no sender.
pub fn parse(text: &str) -> Option<Headers> {
    let fields = fields(text);
    let get = |name: &str| {
        fields
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
    };
    let (from_name, from) = address(&get("from")?);
    if !from.contains('@') {
        return None;
    }
    let mut h = Headers {
        from_name,
        from,
        reply_to: get("reply-to")
            .map(|v| address(&v).1)
            .filter(|a| a.contains('@')),
        return_path: get("return-path")
            .map(|v| address(&v).1)
            .filter(|a| a.contains('@')),
        subject: get("subject").unwrap_or_default(),
        date: get("date").unwrap_or_default(),
        message_id: get("message-id").unwrap_or_default(),
        ..Headers::default()
    };
    // The newest `Received` is at the top.
    let mut hops: Vec<Hop> = fields
        .iter()
        .filter(|(n, _)| n == "received")
        .map(|(_, v)| hop(v))
        .collect();
    hops.reverse();
    let mut last: Option<i64> = when(&h.date);
    for hop in &mut hops {
        if let (Some(before), Some(now)) = (last, hop.when) {
            hop.delay = Some(now - before);
        }
        if hop.when.is_some() {
            last = hop.when;
        }
    }
    h.hops = hops;
    // The first `Authentication-Results` is the one the last server
    // wrote; those below it may be forged by the sender.
    if let Some(results) = get("authentication-results") {
        h.spf = result_of(&results, "spf");
        h.dkim = result_of(&results, "dkim");
        h.dmarc = result_of(&results, "dmarc");
    } else if let Some(spf) = get("received-spf") {
        h.spf = spf
            .split_whitespace()
            .next()
            .map(|w| w.to_ascii_lowercase());
    }
    for (_, v) in fields.iter().filter(|(n, _)| n == "dkim-signature") {
        for tag in v.split(';') {
            if let Some(d) = tag.trim().strip_prefix("d=") {
                let d = d.trim().to_ascii_lowercase();
                if !d.is_empty() && !h.signed_by.contains(&d) {
                    h.signed_by.push(d);
                }
            }
        }
    }
    Some(h)
}

/// What the headers show, the most worrying first.
pub fn findings(h: &Headers) -> Vec<Finding> {
    let mut out = Vec::new();
    let from_org = organisation(&domain_of(&h.from));
    let checks = [
        ("SPF", &h.spf, "mail_spf_fail"),
        ("DKIM", &h.dkim, "mail_dkim_fail"),
        ("DMARC", &h.dmarc, "mail_dmarc_fail"),
    ];
    let mut passed = Vec::new();
    for (name, result, id) in checks {
        match result.as_deref() {
            Some("pass") => passed.push(name),
            Some(r @ ("fail" | "softfail" | "permerror")) => {
                out.push(Finding::new(id, Level::Bad, format!("{name}={r}")));
            }
            Some(r) => out.push(Finding::new(id, Level::Warn, format!("{name}={r}"))),
            None => {}
        }
    }
    if h.spf.is_none() && h.dkim.is_none() && h.dmarc.is_none() {
        out.push(Finding::new(
            "mail_auth_missing",
            Level::Warn,
            String::new(),
        ));
    } else if passed.len() == 3 {
        out.push(Finding::new("mail_auth_ok", Level::Good, passed.join(", ")));
    }
    if h.dkim.as_deref() == Some("pass")
        && !h.signed_by.is_empty()
        && !h.signed_by.iter().any(|d| organisation(d) == from_org)
    {
        out.push(Finding::new(
            "mail_dkim_other",
            Level::Warn,
            h.signed_by.join(", "),
        ));
    }
    if let Some(reply) = &h.reply_to
        && organisation(&domain_of(reply)) != from_org
    {
        out.push(Finding::new("mail_reply_to", Level::Warn, reply.clone()));
    }
    if let Some(bounce) = &h.return_path
        && organisation(&domain_of(bounce)) != from_org
    {
        out.push(Finding::new(
            "mail_return_path",
            Level::Info,
            bounce.clone(),
        ));
    }
    // "support@bank.example" <someone@elsewhere.example>
    let (_, in_name) = address(&h.from_name);
    if in_name.contains('@') && organisation(&domain_of(&in_name)) != from_org {
        out.push(Finding::new(
            "mail_display_name",
            Level::Bad,
            format!("{} <{}>", h.from_name, h.from),
        ));
    }
    let strange = |a: &str| {
        let d = domain_of(a);
        d.split('.').any(|l| l.starts_with("xn--")) || !d.is_ascii()
    };
    for a in std::iter::once(&h.from).chain(h.reply_to.iter()) {
        if strange(a) {
            out.push(Finding::new("mail_lookalike", Level::Bad, domain_of(a)));
            break;
        }
    }
    if let Some(slow) = h.hops.iter().filter_map(|x| x.delay).max()
        && slow > 3600
    {
        out.push(Finding::new(
            "mail_delay",
            Level::Info,
            format!("{} min", slow / 60),
        ));
    }
    out.sort_by_key(|f| f.level);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "Received: from mx2.example.net (mx2.example.net [192.0.2.7])\r
        by mx.example.org with ESMTPS id abc; Tue, 3 Nov 2026 10:02:10 +0100\r
Received: from out.shop.example.com (out.shop.example.com [198.51.100.4])\r
\tby mx2.example.net; Tue, 3 Nov 2026 10:00:40 +0100\r
Authentication-Results: mx.example.org; spf=pass smtp.mailfrom=shop.example.com;\r
 dkim=pass header.d=shop.example.com; dmarc=pass header.from=shop.example.com\r
DKIM-Signature: v=1; a=rsa-sha256; d=shop.example.com; s=sel1; b=xyz\r
From: \"Shop\" <news@shop.example.com>\r
To: nora@example.com\r
Subject: Your order\r
Date: Tue, 3 Nov 2026 10:00:30 +0100\r
Message-ID: <1@shop.example.com>\r
\r
Body here: Subject: not a header\r
";

    #[test]
    fn headers_are_read_and_unfolded() {
        let h = parse(GOOD).unwrap();
        assert_eq!(h.from, "news@shop.example.com");
        assert_eq!(h.from_name, "Shop");
        assert_eq!(h.subject, "Your order");
        assert_eq!(h.hops.len(), 2);
        assert_eq!(h.hops[0].from, "out.shop.example.com");
        assert_eq!(h.hops[0].by, "mx2.example.net");
        assert_eq!(h.hops[0].ip.as_deref(), Some("198.51.100.4"));
        assert_eq!(h.hops[0].delay, Some(10));
        assert_eq!(h.hops[1].delay, Some(90));
        assert_eq!(h.spf.as_deref(), Some("pass"));
        assert_eq!(h.dkim.as_deref(), Some("pass"));
        assert_eq!(h.dmarc.as_deref(), Some("pass"));
        assert_eq!(h.signed_by, ["shop.example.com"]);
        let f = findings(&h);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].id, "mail_auth_ok");
    }

    #[test]
    fn phishing_signs_are_found() {
        let text = "From: \"support@bank.example\" <alert@bank-secure.example>\n\
Reply-To: someone@other.example\n\
Return-Path: <bounce@mailer.example>\n\
Authentication-Results: mx.example.org; spf=softfail smtp.mailfrom=bank-secure.example; dkim=none; dmarc=fail\n\
Subject: Urgent\n";
        let h = parse(text).unwrap();
        let ids: Vec<&str> = findings(&h).iter().map(|f| f.id).collect();
        for id in [
            "mail_spf_fail",
            "mail_dkim_fail",
            "mail_dmarc_fail",
            "mail_reply_to",
            "mail_return_path",
            "mail_display_name",
        ] {
            assert!(ids.contains(&id), "{id} in {ids:?}");
        }
        assert_eq!(findings(&h)[0].level, Level::Bad);
        let h = parse("From: a@xn--pple-43d.com\n").unwrap();
        let ids: Vec<&str> = findings(&h).iter().map(|f| f.id).collect();
        assert!(ids.contains(&"mail_lookalike"));
        assert!(ids.contains(&"mail_auth_missing"));
    }

    #[test]
    fn small_pieces() {
        assert_eq!(organisation("mail.shop.example.co.uk"), "example.co.uk");
        assert_eq!(organisation("a.b.example.com"), "example.com");
        assert_eq!(
            address("Nora Petit <Nora@Example.com>").1,
            "nora@example.com"
        );
        assert_eq!(address("nora@example.com (Nora)").1, "nora@example.com");
        assert_eq!(
            result_of("x; spf=pass a=b; dkim=fail", "dkim").as_deref(),
            Some("fail")
        );
        assert_eq!(
            result_of("x; arc=pass; spf=none", "spf").as_deref(),
            Some("none")
        );
        assert!(when("Tue, 3 Nov 2026 10:00:30 +0100 (CET)").is_some());
        assert!(parse("Subject: no sender\n").is_none());
        assert!(parse("just some text").is_none());
    }
}
