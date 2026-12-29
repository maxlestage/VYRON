//! Where the catalog of somebody else is: the address its author gives, as a
//! person pastes it.

use std::fmt;

/// Why an address is not that of a catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadAddress {
    /// It does not begin with `https://`: who is on the way could change what
    /// is read.
    NotHttps,
    /// It is not a plain address: it is cut, or has a name, a password, a
    /// question or spaces in it.
    NotPlain,
}

impl fmt::Display for BadAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            BadAddress::NotHttps => "the address of a catalog begins with https://",
            BadAddress::NotPlain => "this is not the address of a catalog",
        })
    }
}

/// The address of the index of a catalog, from what a person pasted: that of
/// the index, or that of its folder. One of this computer may do without
/// `https`, to try a catalog before it is published.
pub fn of_catalog(text: &str) -> Result<String, BadAddress> {
    let text = text.trim();
    let begins = |with: &str| {
        let head = text.get(..with.len());
        head.is_some_and(|head| head.eq_ignore_ascii_case(with))
    };
    let (scheme, rest) = if begins("https://") {
        ("https", &text["https://".len()..])
    } else if begins("http://") {
        ("http", &text["http://".len()..])
    } else {
        return Err(BadAddress::NotHttps);
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.to_ascii_lowercase();
    if scheme == "http" && !is_here(&host) {
        return Err(BadAddress::NotHttps);
    }
    let in_host = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']');
    let in_path = |c: char| {
        c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '-' | '_' | '~' | '%' | '+' | '@')
    };
    let climbs = path.split('/').any(|part| part == "..");
    if host.is_empty() || !host.chars().all(in_host) || !path.chars().all(in_path) || climbs {
        return Err(BadAddress::NotPlain);
    }
    let path = path.trim_matches('/');
    Ok(match path {
        "" => format!("{scheme}://{host}/index.json"),
        file if file.ends_with(".json") => format!("{scheme}://{host}/{file}"),
        folder => format!("{scheme}://{host}/{folder}/index.json"),
    })
}

/// Whether a host, and its port, is this computer.
fn is_here(host: &str) -> bool {
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.chars().all(|c| c.is_ascii_digit()) => name,
        _ => host,
    };
    matches!(name, "localhost" | "127.0.0.1" | "[::1]")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_of_a_catalog_is_that_of_its_index() {
        for (pasted, read) in [
            (
                " https://nora.example/ext ",
                "https://nora.example/ext/index.json",
            ),
            ("https://nora.example", "https://nora.example/index.json"),
            (
                "https://nora.example/ext/",
                "https://nora.example/ext/index.json",
            ),
            (
                "HTTPS://Nora.Example/Ext/index.json",
                "https://nora.example/Ext/index.json",
            ),
            (
                "http://127.0.0.1:8000/c",
                "http://127.0.0.1:8000/c/index.json",
            ),
            ("http://localhost:80", "http://localhost:80/index.json"),
            ("http://[::1]:80/", "http://[::1]:80/index.json"),
        ] {
            assert_eq!(of_catalog(pasted).as_deref(), Ok(read), "{pasted}");
        }
    }

    #[test]
    fn what_is_not_one_is_refused() {
        for pasted in [
            "",
            "nora.example/ext",
            "http://nora.example/ext",
            "http://127.0.0.1.nora.example",
            "file:///etc/passwd",
            "é",
        ] {
            assert_eq!(of_catalog(pasted), Err(BadAddress::NotHttps), "{pasted}");
        }
        for pasted in [
            "https://",
            "https:///ext",
            "https://nora:secret@nora.example/ext",
            "https://nora.example/ext?token=abc",
            "https://nora.example/ext#top",
            "https://nora.example/my ext",
            "https://nora.example/../ext",
            "https://nora.example\\ext",
        ] {
            assert_eq!(of_catalog(pasted), Err(BadAddress::NotPlain), "{pasted}");
        }
    }
}
