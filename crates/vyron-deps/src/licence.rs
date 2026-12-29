//! The licence of a dependency: read as its author wrote it, put in the
//! words of SPDX when they are ones, and told by what it asks of whoever
//! gives the software away. A help to look at the right ones, not the
//! advice of a lawyer.

/// The identifiers of SPDX, those it no longer advises included: from
/// `spdx-license-ids` (CC0), sorted without regard to case.
const IDS: &str = include_str!("../data/licences.txt");

/// What a licence asks of whoever gives the software away, from the least
/// to the most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Asks {
    /// To keep its notice, or nothing: MIT, Apache, BSD.
    Notice,
    /// To give the changes made to its own files: MPL, LGPL, EPL.
    ItsFiles,
    /// To give the source of the whole software: GPL.
    TheWhole,
    /// The same, even for software only reached through a network: AGPL.
    OverNetwork,
    /// A licence VYRON does not sort: to read.
    ToRead,
}

/// A licence, as it was found.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Licence {
    /// The words of SPDX (`MIT OR Apache-2.0`), or those of the author.
    pub text: String,
    /// Whether they are those of SPDX.
    pub known: bool,
}

impl Licence {
    /// A licence from what its author wrote; none when it says nothing.
    pub fn written(text: &str) -> Option<Licence> {
        let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
        if let Some(text) = expression(line) {
            return Some(Licence { text, known: true });
        }
        if let Some(id) = by_name(line) {
            return Some(Licence::spdx(id));
        }
        // The whole licence pasted where its name was asked.
        if text.trim().lines().count() > 1
            && let Some(id) = of_text(text)
        {
            return Some(Licence::spdx(id));
        }
        let plain: String = line.chars().filter(|c| !c.is_control()).take(80).collect();
        let nothing = ["unknown", "none", "n/a", "other", "tbd"];
        (!plain.is_empty() && !nothing.contains(&plain.to_ascii_lowercase().as_str())).then_some(
            Licence {
                text: plain,
                known: false,
            },
        )
    }

    /// A licence of SPDX.
    pub fn spdx(id: &str) -> Licence {
        Licence {
            text: id.to_owned(),
            known: true,
        }
    }

    /// What it asks. Of a choice, the least; of several together, the most.
    pub fn asks(&self) -> Asks {
        if !self.known {
            return Asks::ToRead;
        }
        let tokens = tokens(&self.text);
        let mut at = 0;
        either(&tokens, &mut at).unwrap_or(Asks::ToRead)
    }
}

/// The names people write for a licence that has only one meaning.
fn by_name(line: &str) -> Option<&'static str> {
    let plain = line.to_ascii_lowercase().replace([',', '"'], "");
    let plain = plain.trim_start_matches("the ").trim_end_matches('.');
    let plain = plain.strip_suffix(" license").unwrap_or(plain);
    Some(match plain {
        "mit" | "expat" => "MIT",
        "apache 2"
        | "apache 2.0"
        | "apache license 2.0"
        | "apache license version 2.0"
        | "apache software license 2.0"
        | "apache2"
        | "apache2.0"
        | "apache version 2.0" => "Apache-2.0",
        "bsd 2-clause" | "2-clause bsd" | "bsd-2-clause" | "simplified bsd" => "BSD-2-Clause",
        "bsd 3-clause" | "3-clause bsd" | "bsd-3-clause" | "new bsd" | "modified bsd" => {
            "BSD-3-Clause"
        }
        "isc" => "ISC",
        "mpl 2.0" | "mozilla public license 2.0" => "MPL-2.0",
        "unlicense" => "Unlicense",
        _ => return None,
    })
}

/// The identifier of SPDX, in its own capitals.
fn id(word: &str) -> Option<&'static str> {
    IDS.lines().find(|id| id.eq_ignore_ascii_case(word))
}

/// `(MIT OR Apache-2.0)` → `(`, `MIT`, `OR`, `Apache-2.0`, `)`.
fn tokens(text: &str) -> Vec<String> {
    // `MIT/Apache-2.0`, as crates wrote it before SPDX, is a choice.
    text.replace('(', " ( ")
        .replace(')', " ) ")
        .replace('/', " OR ")
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// The words of SPDX a text is made of, or nothing.
pub fn expression(text: &str) -> Option<String> {
    let mut words = tokens(text);
    if words.is_empty() || words.len() > 200 {
        return None;
    }
    let mut after_with = false;
    for word in &mut words {
        let upper = word.to_ascii_uppercase();
        if after_with {
            // Exceptions have a list of their own: `LLVM-exception`.
            if !upper.contains("EXCEPTION") {
                return None;
            }
            after_with = false;
        } else if ["AND", "OR", "WITH", "(", ")"].contains(&upper.as_str()) {
            after_with = upper == "WITH";
            *word = upper;
        } else {
            let (name, later) = match word.strip_suffix('+') {
                Some(name) => (name, "+"),
                None => (word.as_str(), ""),
            };
            *word = match id(name) {
                Some(id) => format!("{id}{later}"),
                // A licence written in the package itself.
                None if name.starts_with("LicenseRef-") => name.to_owned(),
                None => return None,
            };
        }
    }
    let mut at = 0;
    either(&words, &mut at)?;
    (at == words.len()).then(|| words.join(" ").replace("( ", "(").replace(" )", ")"))
}

/// A choice between licences: what the lightest asks.
fn either(words: &[String], at: &mut usize) -> Option<Asks> {
    let mut asks = both(words, at)?;
    while words.get(*at).is_some_and(|w| w == "OR") {
        *at += 1;
        asks = asks.min(both(words, at)?);
    }
    Some(asks)
}

/// Licences that hold together: what the heaviest asks.
fn both(words: &[String], at: &mut usize) -> Option<Asks> {
    let mut asks = one(words, at)?;
    while words.get(*at).is_some_and(|w| w == "AND") {
        *at += 1;
        asks = asks.max(one(words, at)?);
    }
    Some(asks)
}

fn one(words: &[String], at: &mut usize) -> Option<Asks> {
    let word = words.get(*at)?;
    *at += 1;
    if word == "(" {
        let asks = either(words, at)?;
        let closed = words.get(*at).is_some_and(|w| w == ")");
        *at += 1;
        return closed.then_some(asks);
    }
    if ["AND", "OR", "WITH", ")"].contains(&word.as_str()) {
        return None;
    }
    let mut asks = asked_by(word);
    if words.get(*at).is_some_and(|w| w == "WITH") {
        words.get(*at + 1)?;
        *at += 2;
        // An exception only takes away from what the licence asks: a
        // program linked with GCC's library is not under the GPL.
        if asks == Asks::TheWhole {
            asks = Asks::ItsFiles;
        }
    }
    Some(asks)
}

/// What a licence of SPDX asks, for those met most.
fn asked_by(id: &str) -> Asks {
    const NOTICE: &[&str] = &[
        "0BSD",
        "AFL",
        "Apache",
        "Artistic-2.0",
        "BlueOak",
        "BSD",
        "BSL-1.0",
        "bzip2",
        "CC-BY-3.0",
        "CC-BY-4.0",
        "CC0",
        "CDLA-Permissive",
        "curl",
        "FTL",
        "HPND",
        "ICU",
        "IJG",
        "ISC",
        "JasPer",
        "Libpng",
        "libpng",
        "libtiff",
        "MIT",
        "NCSA",
        "OFL",
        "OpenSSL",
        "PHP",
        "PostgreSQL",
        "PSF",
        "Python",
        "Ruby",
        "TCL",
        "Ubuntu-font",
        "Unicode",
        "Unlicense",
        "UPL",
        "W3C",
        "WTFPL",
        "X11",
        "Zlib",
        "zlib",
        "ZPL",
    ];
    const ITS_FILES: &[&str] = &["CDDL", "EPL", "EUPL", "LGPL", "MPL", "MS-PL", "APSL"];
    const THE_WHOLE: &[&str] = &["GPL", "CC-BY-SA", "MS-RL", "OSL", "QPL", "Sleepycat"];
    const OVER_NETWORK: &[&str] = &["AGPL", "SSPL", "CPAL", "RPL"];
    // `MIT` is `MIT` and `MIT-0`, not `MITNFA`; `BSD-4` still names its
    // authors in every advertisement: to read.
    let is = |list: &[&str]| {
        list.iter().any(|start| {
            id.strip_prefix(start)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '+']))
        })
    };
    if id.starts_with("BSD-4") {
        Asks::ToRead
    } else if is(NOTICE) {
        Asks::Notice
    } else if is(ITS_FILES) {
        Asks::ItsFiles
    } else if is(THE_WHOLE) {
        Asks::TheWhole
    } else if is(OVER_NETWORK) {
        Asks::OverNetwork
    } else {
        Asks::ToRead
    }
}

/// The licence whose text this is, for those met most: Go modules, and
/// some others, only carry the text.
pub fn of_text(text: &str) -> Option<&'static str> {
    // Without the lines, the quotes and the capitals, which vary.
    let text: String = text
        .chars()
        .take(40_000)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let has = |part: &str| text.contains(part);
    let start = |part: &str| text.chars().take(400).collect::<String>().contains(part);
    if start("gnu affero general public license") && has("version 3") {
        return Some("AGPL-3.0");
    }
    if start("gnu lesser general public license") {
        return if start("version 3") {
            Some("LGPL-3.0")
        } else {
            start("version 2.1").then_some("LGPL-2.1")
        };
    }
    if start("gnu general public license") {
        return if start("version 3") {
            Some("GPL-3.0")
        } else {
            start("version 2").then_some("GPL-2.0")
        };
    }
    if has("apache license") && has("version 2.0") {
        return Some("Apache-2.0");
    }
    if start("mozilla public license") && has("2.0") {
        return Some("MPL-2.0");
    }
    if has("this is free and unencumbered software released into the public domain") {
        return Some("Unlicense");
    }
    if has("redistribution and use in source and binary forms") {
        if has("all advertising materials") {
            return Some("BSD-4-Clause");
        }
        return Some(
            if has("neither the name") || has("may not be used to endorse") {
                "BSD-3-Clause"
            } else {
                "BSD-2-Clause"
            },
        );
    }
    if has("permission is hereby granted, free of charge, to any person obtaining a copy") {
        return Some("MIT");
    }
    if has("permission to use, copy, modify, and/or distribute this software for any purpose")
        || has("permission to use, copy, modify, and distribute this software for any purpose")
    {
        return Some("ISC");
    }
    None
}

/// The licence a Python package names in its classifiers, when one name is
/// one licence: « BSD License » is several.
pub fn of_classifier(line: &str) -> Option<Licence> {
    let name = line
        .strip_prefix("License :: ")?
        .rsplit(" :: ")
        .next()?
        .trim();
    let id = match name {
        "MIT License" => "MIT",
        "MIT No Attribution License (MIT-0)" => "MIT-0",
        "Apache Software License" => "Apache-2.0",
        "ISC License (ISCL)" => "ISC",
        "Mozilla Public License 2.0 (MPL 2.0)" => "MPL-2.0",
        "Python Software Foundation License" => "PSF-2.0",
        "The Unlicense (Unlicense)" => "Unlicense",
        "zlib/libpng License" => "Zlib",
        "GNU General Public License v2 (GPLv2)" => "GPL-2.0-only",
        "GNU General Public License v2 or later (GPLv2+)" => "GPL-2.0-or-later",
        "GNU General Public License v3 (GPLv3)" => "GPL-3.0-only",
        "GNU General Public License v3 or later (GPLv3+)" => "GPL-3.0-or-later",
        "GNU Lesser General Public License v3 (LGPLv3)" => "LGPL-3.0-only",
        "GNU Lesser General Public License v3 or later (LGPLv3+)" => "LGPL-3.0-or-later",
        "GNU Affero General Public License v3" => "AGPL-3.0-only",
        "GNU Affero General Public License v3 or later (AGPLv3+)" => "AGPL-3.0-or-later",
        "OSI Approved" | "" => return None,
        name => return Licence::written(name),
    };
    Some(Licence::spdx(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(text: &str) -> Asks {
        Licence::written(text).unwrap().asks()
    }

    #[test]
    fn licences_are_put_in_the_words_of_spdx() {
        for (written, read) in [
            ("MIT", "MIT"),
            ("apache-2.0", "Apache-2.0"),
            ("MIT/Apache-2.0", "MIT OR Apache-2.0"),
            ("Apache-2.0 / MIT", "Apache-2.0 OR MIT"),
            (
                "(MIT or Apache-2.0) and Unicode-3.0",
                "(MIT OR Apache-2.0) AND Unicode-3.0",
            ),
            (
                "Apache-2.0 WITH LLVM-exception",
                "Apache-2.0 WITH LLVM-exception",
            ),
            ("GPL-2.0+", "GPL-2.0+"),
            ("LicenseRef-Ours", "LicenseRef-Ours"),
        ] {
            assert_eq!(expression(written).as_deref(), Some(read), "{written}");
        }
        for no in [
            "",
            "BSD",
            "MIT OR",
            "(MIT",
            "MIT Apache-2.0",
            "OR MIT",
            "MIT WITH x",
            "MIT)",
        ] {
            assert_eq!(expression(no), None, "{no}");
        }
        for (name, id) in [
            ("The MIT License", "MIT"),
            ("Apache License, Version 2.0", "Apache-2.0"),
            ("BSD 3-Clause License", "BSD-3-Clause"),
        ] {
            assert_eq!(Licence::written(name), Some(Licence::spdx(id)), "{name}");
        }
        // What is no word of SPDX stays the author's, on one line.
        let own = Licence::written("\n BSD-like, see\u{7} the file \nmore").unwrap();
        assert_eq!(
            (own.text.as_str(), own.known),
            ("BSD-like, see the file", false)
        );
        assert_eq!(Licence::written("UNKNOWN"), None);
        assert_eq!(Licence::written(" \n"), None);
    }

    #[test]
    fn of_a_choice_the_lightest_counts_and_of_a_sum_the_heaviest() {
        assert_eq!(asks("MIT"), Asks::Notice);
        assert_eq!(asks("MPL-2.0"), Asks::ItsFiles);
        assert_eq!(asks("LGPL-2.1-or-later"), Asks::ItsFiles);
        assert_eq!(asks("GPL-3.0-only"), Asks::TheWhole);
        assert_eq!(asks("AGPL-3.0"), Asks::OverNetwork);
        assert_eq!(asks("MIT OR GPL-3.0-only"), Asks::Notice);
        assert_eq!(asks("MIT AND GPL-3.0-only"), Asks::TheWhole);
        assert_eq!(asks("(MIT OR GPL-2.0-only) AND MPL-2.0"), Asks::ItsFiles);
        assert_eq!(asks("GPL-3.0-only WITH GCC-exception-3.1"), Asks::ItsFiles);
        assert_eq!(asks("BSD-4-Clause"), Asks::ToRead);
        assert_eq!(asks("Our own terms"), Asks::ToRead);
        assert_eq!(asks("LicenseRef-Ours"), Asks::ToRead);
        assert_eq!(asks("BUSL-1.1"), Asks::ToRead, "not a free licence");
    }

    #[test]
    fn a_text_or_a_classifier_tells_its_licence() {
        let mit = "The MIT License\n\nCopyright (c) Nora Petit\n\nPermission is hereby granted, \
                   free of charge, to any person obtaining\na copy of this software";
        assert_eq!(of_text(mit), Some("MIT"));
        assert_eq!(Licence::written(mit), Some(Licence::spdx("MIT")));
        let bsd = "Redistribution and use in source and binary\nforms are permitted. Neither \
                   the name of Nora Petit nor those of others";
        assert_eq!(of_text(bsd), Some("BSD-3-Clause"));
        assert_eq!(
            of_text("Apache License\n  Version 2.0, January 2004"),
            Some("Apache-2.0")
        );
        assert_eq!(
            of_text("GNU GENERAL PUBLIC LICENSE\n  Version 3, 29 June 2007"),
            Some("GPL-3.0")
        );
        assert_eq!(of_text("All rights reserved."), None);
        let read = |line| of_classifier(line).map(|l| (l.text, l.known));
        assert_eq!(
            read("License :: OSI Approved :: MIT License"),
            Some(("MIT".into(), true))
        );
        assert_eq!(
            read("License :: OSI Approved :: BSD License"),
            Some(("BSD License".into(), false))
        );
        assert_eq!(read("License :: OSI Approved"), None);
        assert_eq!(read("Programming Language :: Python"), None);
    }

    #[test]
    fn the_identifiers_are_those_of_spdx_sorted() {
        let ids: Vec<&str> = IDS.lines().collect();
        assert!(ids.len() > 700, "{}", ids.len());
        assert!(ids.iter().all(|id| !id.contains(' ') && !id.is_empty()));
        for id in [
            "MIT",
            "Apache-2.0",
            "GPL-3.0-or-later",
            "GPL-3.0",
            "AGPL-3.0",
            "LGPL-2.1",
        ] {
            assert!(ids.contains(&id), "{id}");
        }
    }
}
