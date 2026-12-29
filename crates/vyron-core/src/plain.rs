//! The errors of the system and of the network, said in the language of the
//! interface.
//!
//! They come from the libraries as English words for programmers ("invalid
//! uri character", "Connection refused (os error 61)"). [`Strings::plain`]
//! puts in their place what they mean, and leaves the rest as it is.

use crate::Strings;

/// What the libraries write, in the order of `Strings::causes`. One that
/// ends with `*` takes what follows it on the line too.
const KNOWN: [&[&str]; 36] = [
    &["invalid uri character"],
    &[
        "invalid authority",
        "authority missing",
        "scheme missing",
        "invalid scheme",
        "scheme too long",
        "bad uri: *",
    ],
    &["invalid port"],
    &["uri too long"],
    &[
        "failed to parse header value",
        "invalid HTTP header value",
        "invalid HTTP header name",
    ],
    &["invalid HTTP method"],
    &[
        "host not found",
        "failed to lookup address information*",
        "nodename nor servname provided, or not known",
        "Name or service not known",
    ],
    &["Connection refused"],
    &["Connection reset by peer", "Broken pipe"],
    &["connection failed"],
    &[
        "Network is unreachable",
        "Network is down",
        "No route to host",
    ],
    &[
        "timeout: *",
        "no answer within *",
        "Operation timed out",
        "operation timed out",
        "Connection timed out",
        "connection timed out",
    ],
    &["too many redirects", "redirect failed"],
    &["invalid peer certificate*", "certificate verify failed*"],
    &["No such file or directory"],
    &["Permission denied", "Operation not permitted"],
    &["No space left on device"],
    &["File exists"],
    &["Not a directory", "not a folder"],
    &["Is a directory"],
    &["Directory not empty"],
    &["Read-only file system"],
    &["the server stopped"],
    &["the answer of the server is not valid JSON"],
    &["stream did not contain valid UTF-8", "the file is not text"],
    // Those of the door that writes the files of a project.
    &["it is outside the project"],
    &["it leads outside the project"],
    &["the .git folder is not for the agent"],
    &["the copies of VYRON are not for the agent"],
    &["a file that is only online has this name"],
    &["the file is read-only"],
    &["its encoding cannot write this text"],
    &["it is read-only in VYRON"],
    &["it changed in the meantime"],
    &["Docker is no longer there."],
    &["It did not start."],
];

/// What the libraries write before a cause: it says nothing more.
const BEFORE: [&str; 6] = [
    "http: ",
    "io: ",
    "protocol: ",
    "rustls: ",
    "other: ",
    "bad uri: ",
];

impl Strings {
    /// An error with its cause in plain words, in this language; what is
    /// not known stays as it is written.
    pub fn plain(&self, error: &str) -> String {
        for (known, said) in KNOWN.iter().zip(self.causes) {
            for words in *known {
                let (words, rest_too) = match words.strip_suffix('*') {
                    Some(words) => (words, true),
                    None => (*words, false),
                };
                let Some(at) = error.find(words) else {
                    continue;
                };
                let mut before = &error[..at];
                while let Some(b) = BEFORE.iter().find_map(|b| before.strip_suffix(b)) {
                    before = b;
                }
                let mut after = &error[at + words.len()..];
                if rest_too {
                    after = after.find('\n').map_or("", |end| &after[end..]);
                }
                return format!("{before}{said}{}", without_number(after));
            }
        }
        error.to_owned()
    }
}

/// What follows ` (os error 61)`, when a text starts with that.
fn without_number(text: &str) -> &str {
    text.strip_prefix(" (os error ")
        .and_then(|t| t.split_once(')'))
        .filter(|(n, _)| n.bytes().all(|b| b.is_ascii_digit()))
        .map_or(text, |(_, rest)| rest)
}

#[cfg(test)]
mod tests {
    use super::KNOWN;
    use crate::Locale;

    #[test]
    fn an_error_of_a_library_is_said_in_the_language_of_the_interface() {
        let fr = Locale::Fr.strings();
        let refused = fr.causes[7];
        for (error, said) in [
            ("invalid uri character", fr.causes[0].to_owned()),
            ("http: invalid uri character", fr.causes[0].to_owned()),
            ("bad uri: /nora", fr.causes[1].to_owned()),
            (
                "io: failed to lookup address information: Name or service not known",
                fr.causes[6].to_owned(),
            ),
            (
                "http://localhost:11434: io: Connection refused (os error 61)",
                format!("http://localhost:11434: {refused}"),
            ),
            ("timeout: global", fr.causes[11].to_owned()),
            (
                "Impossible d'ouvrir a.rs : Permission denied (os error 13). Vraiment.",
                format!("Impossible d'ouvrir a.rs : {}. Vraiment.", fr.causes[15]),
            ),
            // What is not known is not touched.
            ("401: bad key", "401: bad key".to_owned()),
            ("", String::new()),
        ] {
            assert_eq!(fr.plain(error), said, "{error}");
        }
    }

    #[test]
    fn every_cause_is_said_in_every_language() {
        for locale in Locale::ALL {
            let t = locale.strings();
            for (known, said) in KNOWN.iter().zip(t.causes) {
                assert!(!said.is_empty());
                for words in *known {
                    let words = words.trim_end_matches('*');
                    assert_eq!(t.plain(words), said, "{locale:?}: {words}");
                    if locale != Locale::En {
                        assert!(!said.contains(words), "{locale:?}: {said}");
                    }
                }
            }
        }
    }
}
