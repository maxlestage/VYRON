//! The names under a domain that the public logs of certificates give
//! away (Certificate Transparency): every certificate ever issued for one
//! of them is written there, for anyone to read. Forgotten test servers,
//! old admin pages: what an attacker would list first, listed first.

use std::net::{IpAddr, ToSocketAddrs};
use std::time::Duration;

/// The names of a domain in the JSON of crt.sh, each once, sorted.
pub fn parse_crtsh(json: &str, domain: &str) -> Vec<String> {
    let domain = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    let suffix = format!(".{domain}");
    let Ok(serde_json::Value::Array(rows)) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let mut names: Vec<String> = rows
        .iter()
        .filter_map(|r| r.get("name_value")?.as_str())
        .flat_map(|v| v.split('\n'))
        .map(|n| {
            n.trim()
                .trim_start_matches("*.")
                .trim_end_matches('.')
                .to_ascii_lowercase()
        })
        .filter(|n| (n == &domain || n.ends_with(&suffix)) && super::valid_host(n))
        .collect();
    names.sort_by(|a, b| {
        let depth = |s: &str| s.matches('.').count();
        depth(a).cmp(&depth(b)).then(a.cmp(b))
    });
    names.dedup();
    names
}

/// The names of a domain in the JSON of Cert Spotter, each once, sorted.
pub fn parse_certspotter(json: &str, domain: &str) -> Vec<String> {
    let Ok(serde_json::Value::Array(rows)) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    // The same shape as crt.sh: one row per name.
    let rows: Vec<serde_json::Value> = rows
        .iter()
        .filter_map(|r| r.get("dns_names")?.as_array())
        .flatten()
        .filter_map(|n| n.as_str())
        .map(|n| serde_json::json!({ "name_value": n }))
        .collect();
    parse_crtsh(&serde_json::Value::Array(rows).to_string(), domain)
}

/// The names under a domain, from crt.sh, or Cert Spotter when crt.sh
/// does not answer.
pub fn find(domain: &str) -> Result<Vec<String>, String> {
    let d = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    match from_crtsh(&d) {
        Ok(names) => Ok(names),
        Err(first) => from_certspotter(&d).map_err(|second| format!("{first}; {second}")),
    }
}

fn from_certspotter(d: &str) -> Result<Vec<String>, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(40)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut r = agent
        .get("https://api.certspotter.com/v1/issuances")
        .query("domain", d)
        .query("include_subdomains", "true")
        .query("expand", "dns_names")
        .header("User-Agent", "VYRON")
        .call()
        .map_err(|e| e.to_string())?;
    if r.status() != 200 {
        return Err(format!("Cert Spotter: HTTP {}", r.status()));
    }
    let body = r
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    Ok(parse_certspotter(&body, d))
}

fn from_crtsh(d: &str) -> Result<Vec<String>, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut r = agent
        .get("https://crt.sh/")
        .query("q", format!("%.{d}"))
        .query("output", "json")
        .header("User-Agent", "VYRON")
        .call()
        .map_err(|e| e.to_string())?;
    if r.status() != 200 {
        return Err(format!("crt.sh: HTTP {}", r.status()));
    }
    let body = r
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    Ok(parse_crtsh(&body, d))
}

/// The addresses of a name, if it still has some.
pub fn resolve(name: &str) -> Vec<IpAddr> {
    let mut ips: Vec<IpAddr> = (name, 0)
        .to_socket_addrs()
        .map(|a| a.map(|s| s.ip()).collect())
        .unwrap_or_default();
    ips.sort();
    ips.dedup();
    ips
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_names_of_the_logs() {
        let json = r#"[
            {"name_value":"example.com\nwww.example.com"},
            {"name_value":"*.dev.example.com"},
            {"name_value":"WWW.example.com"},
            {"name_value":"mail.example.com."},
            {"name_value":"evil-example.com"},
            {"name_value":"nora@example.com"},
            {"other":1}
        ]"#;
        assert_eq!(
            parse_crtsh(json, "Example.com"),
            vec![
                "example.com",
                "dev.example.com",
                "mail.example.com",
                "www.example.com"
            ]
        );
        assert!(parse_crtsh("<html>", "example.com").is_empty());
        let spotter = r#"[{"id":"1","dns_names":["example.com","*.api.example.com"]},{"dns_names":["other.org"]}]"#;
        assert_eq!(
            parse_certspotter(spotter, "example.com"),
            vec!["example.com", "api.example.com"]
        );
        assert!(resolve("localhost").iter().any(|ip| ip.is_loopback()));
    }
}
