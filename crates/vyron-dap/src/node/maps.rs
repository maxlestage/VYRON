//! Source maps: which line of a source each line of what was made from it
//! comes from. The compiler of TypeScript, and the tools that turn a file
//! into another as it is loaded, write one.

use serde_json::Value;
use std::path::{Path, PathBuf};

/// A place of what runs, and where it comes from. Lines and columns from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Link {
    line: u32,
    column: u32,
    source: usize,
    from: u32,
}

/// The source map of a script.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Map {
    /// The files it comes from.
    pub(super) sources: Vec<PathBuf>,
    /// In the order of the script.
    links: Vec<Link>,
}

/// The bytes of a text in base64; none when it is not one.
fn from_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut held, mut bits) = (0u32, 0);
    for byte in text.trim_end_matches('=').bytes() {
        held = held << 6 | u32::from(digit(byte)?);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    Some(out)
}

/// The value of a digit of base64.
fn digit(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

/// A text of an address, without its `%20`.
pub(super) fn plain(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let code = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|code| u8::from_str_radix(code, 16).ok());
        match code {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A path without the `..` it goes through.
fn straight(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            part => out.push(part),
        }
    }
    out
}

/// The numbers of a piece of the mappings.
fn numbers(piece: &str) -> Option<Vec<i64>> {
    let mut out = Vec::with_capacity(5);
    let (mut value, mut shift) = (0i64, 0);
    for byte in piece.bytes() {
        let digit = i64::from(digit(byte)?);
        value |= (digit & 31).checked_shl(shift)?;
        shift += 5;
        if digit & 32 == 0 {
            out.push(if value & 1 == 1 {
                -(value >> 1)
            } else {
                value >> 1
            });
            (value, shift) = (0, 0);
        } else if shift > 40 {
            return None;
        }
    }
    Some(out)
}

impl Map {
    /// The map that a script names: written in the name itself, or in a file
    /// beside the script. `path_of` gives the file of an address.
    pub(super) fn of(
        script: &Path,
        named: &str,
        path_of: &dyn Fn(&str) -> Option<PathBuf>,
    ) -> Option<Map> {
        let folder = script.parent()?;
        if let Some(data) = named.strip_prefix("data:") {
            let (kind, data) = data.split_once(',')?;
            let text = if kind.ends_with(";base64") {
                String::from_utf8(from_base64(data)?).ok()?
            } else {
                plain(data)
            };
            return Self::read(&text, folder, path_of);
        }
        let file = match path_of(named) {
            Some(file) => file,
            None => straight(&folder.join(plain(named))),
        };
        // A map of a thousand files is still smaller.
        let size = std::fs::metadata(&file).ok()?.len();
        if size > 128 * 1024 * 1024 {
            return None;
        }
        let text = std::fs::read_to_string(&file).ok()?;
        Self::read(&text, file.parent()?, path_of)
    }

    /// Reads a map, whose sources are told from `folder`.
    fn read(text: &str, folder: &Path, path_of: &dyn Fn(&str) -> Option<PathBuf>) -> Option<Map> {
        let map: Value = serde_json::from_str(text).ok()?;
        let root = map["sourceRoot"].as_str().unwrap_or_default();
        let sources = map["sources"].as_array()?.iter().map(|source| {
            let source = source.as_str().unwrap_or_default();
            let whole = match root {
                "" => source.to_owned(),
                root => format!("{}/{source}", root.trim_end_matches('/')),
            };
            path_of(&whole).unwrap_or_else(|| straight(&folder.join(plain(&whole))))
        });
        let mut out = Map {
            sources: sources.collect(),
            links: Vec::new(),
        };
        let (mut source, mut from) = (0i64, 0i64);
        for (line, pieces) in map["mappings"].as_str()?.split(';').enumerate() {
            let mut column = 0i64;
            for piece in pieces.split(',').filter(|p| !p.is_empty()) {
                let numbers = numbers(piece)?;
                column += numbers.first()?;
                // One alone comes from no source.
                let (Some(of), Some(down)) = (numbers.get(1), numbers.get(2)) else {
                    continue;
                };
                source += of;
                from += down;
                let source = usize::try_from(source).ok()?;
                if source >= out.sources.len() {
                    return None;
                }
                out.links.push(Link {
                    line: u32::try_from(line).ok()?,
                    column: u32::try_from(column).ok()?,
                    source,
                    from: u32::try_from(from).ok()?,
                });
            }
        }
        out.links.sort_by_key(|link| (link.line, link.column));
        Some(out)
    }

    /// Where a place of the script comes from: a file, a line.
    pub(super) fn source_of(&self, line: u32, column: u32) -> Option<(&Path, u32)> {
        let after = (self.links).partition_point(|link| (link.line, link.column) <= (line, column));
        let before = after.checked_sub(1).and_then(|at| self.links.get(at));
        let link = before
            .filter(|link| link.line == line)
            .or_else(|| self.links.get(after).filter(|link| link.line == line))?;
        Some((self.sources.get(link.source)?, link.from))
    }

    /// Where to stop in the script for a line of a source: at that line, or
    /// at the next one that something was made from.
    pub(super) fn place_of(&self, source: usize, line: u32) -> Option<(u32, u32)> {
        let links = self.links.iter();
        links
            .filter(|link| link.source == source && link.from >= line)
            .min_by_key(|link| (link.from, link.line, link.column))
            .map(|link| (link.line, link.column))
    }
}

#[cfg(test)]
mod tests {
    use super::super::path_of;
    use super::*;

    /// What the compiler of TypeScript writes for
    /// `enum Size {⏎ Small,⏎}⏎⏎function area(s: Size) {⏎ return s;⏎}`.
    const MAPPINGS: &str = "AAAA,IAAK,IAEJ;AAFD,WAAK,IAAI;IACP,iCAAK,CAAA;AACP,CAAC,EAFI,IAAI,KAAJ,IAAI,QAER;AAED,SAAS,IAAI,CAAC,CAAO;IACnB,OAAO,CAAC,CAAC;AACX,CAAC";

    fn folder() -> PathBuf {
        std::env::temp_dir().join("shop").join("dist")
    }

    fn map() -> Map {
        let text = serde_json::json!({
            "version": 3, "file": "area.js", "sourceRoot": "",
            "sources": ["../src/my%20area.ts"], "names": [], "mappings": MAPPINGS,
        });
        Map::read(&text.to_string(), &folder(), &path_of).unwrap()
    }

    #[test]
    fn each_line_leads_to_the_other() {
        let map = map();
        let source = std::env::temp_dir().join("shop/src/my area.ts");
        assert_eq!(map.sources, std::slice::from_ref(&source));
        // `return s;`, line 6 of the source, line 6 of the script.
        assert_eq!(map.place_of(0, 5), Some((5, 4)));
        assert_eq!(map.source_of(5, 4), Some((source.as_path(), 5)));
        assert_eq!(map.source_of(5, 0), Some((source.as_path(), 5)));
        // The empty line 4 stops at the function that follows it.
        assert_eq!(map.place_of(0, 3), Some((4, 0)));
        // After the end, nothing.
        assert_eq!(map.place_of(0, 50), None);
        assert_eq!(map.source_of(50, 0), None);
    }

    #[test]
    fn a_map_is_written_in_its_name_or_beside_the_script() {
        let script = folder().join("area.js");
        let text = r#"{"version":3,"sources":["a.ts"],"mappings":"AACA"}"#;
        let inside = format!("data:application/json,{}", text.replace('"', "%22"));
        let map = Map::of(&script, &inside, &path_of).unwrap();
        assert_eq!(map.sources, [folder().join("a.ts")]);
        assert_eq!(map.place_of(0, 1), Some((0, 0)));
        let coded = "data:application/json;charset=utf-8;base64,eyJ2ZXJzaW9uIjozLCJzb3VyY2VzIjpbImEudHMiXSwibWFwcGluZ3MiOiJBQUNBIn0=";
        assert_eq!(Map::of(&script, coded, &path_of).unwrap(), map);
        assert!(Map::of(&script, "missing.js.map", &path_of).is_none());
        assert!(Map::of(&script, "data:application/json;base64,é", &path_of).is_none());
    }

    #[test]
    fn a_broken_map_is_no_map() {
        for text in [
            "",
            "{}",
            r#"{"sources":["a"],"mappings":"é"}"#,
            r#"{"sources":["a"],"mappings":"ACAA"}"#,
            r#"{"sources":["a"],"mappings":"AADA"}"#,
            r#"{"sources":["a"],"mappings":"ggggggggggggggggggggggggA"}"#,
        ] {
            assert_eq!(Map::read(text, &folder(), &path_of), None, "{text}");
        }
    }
}
