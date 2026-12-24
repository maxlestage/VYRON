//! What a file of Go says of itself: its package, and whether it is a part
//! of the package of its folder. The debugger and what runs in a terminal
//! look at it here, to agree on what a file is.

use std::io::Read;
use std::path::Path;

/// The start of a file, where its package is told; empty when it cannot be
/// read.
pub fn head(file: &Path) -> String {
    let mut start = Vec::new();
    if let Ok(file) = std::fs::File::open(file) {
        // The licences and the texts about a package may be long.
        let _ = file.take(256 * 1024).read_to_end(&mut start);
    }
    String::from_utf8_lossy(&start).into_owned()
}

/// The package a file says it is of, and whether it asks to be left out of
/// its folder (`//go:build ignore`): the way of the small programs that go
/// with a package.
pub fn package(text: &str) -> Option<(&str, bool)> {
    let mut rest = text.trim_start_matches('\u{feff}').trim_start();
    let mut ignored = false;
    loop {
        if let Some(line) = rest.strip_prefix("//") {
            let (line, after) = line.split_once('\n').unwrap_or((line, ""));
            let asked = line
                .strip_prefix("go:build ")
                .or_else(|| line.trim_start().strip_prefix("+build "));
            ignored |= asked.is_some_and(|asked| asked.trim() == "ignore");
            rest = after.trim_start();
        } else if let Some(comment) = rest.strip_prefix("/*") {
            rest = comment.split_once("*/")?.1.trim_start();
        } else {
            break;
        }
    }
    let name = rest.strip_prefix("package")?;
    let name = name.strip_prefix(char::is_whitespace)?.trim_start();
    let end = name.find(|c: char| !c.is_alphanumeric() && c != '_');
    let name = &name[..end.unwrap_or(name.len())];
    (!name.is_empty()).then_some((name, ignored))
}

/// Whether a file whose text starts with `text` is a part of the package of
/// its folder, which Go then takes whole (`go run .`). Else it is on its own,
/// and is named: it asks to be left out, or there is no module.
pub fn has_package(file: &Path, text: &str) -> bool {
    // Go looks for a module up to the root of the disk, whatever the folder
    // open in VYRON.
    let mut above = file.ancestors().skip(1);
    above.any(|dir| dir.join("go.mod").is_file())
        && !package(text).is_some_and(|(_, ignored)| ignored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_package_of_a_file() {
        let licence = "// Nora Petit\n\n/* The\npackage of */\n// Package price\npackage price\n";
        for (text, wanted) in [
            ("package main\n", Some(("main", false))),
            ("\u{feff}package main // shop", Some(("main", false))),
            (licence, Some(("price", false))),
            ("package\tété_1;import \"os\"", Some(("été_1", false))),
            ("//go:build ignore\n\npackage main", Some(("main", true))),
            ("// +build ignore\n\npackage main", Some(("main", true))),
            ("//go:build linux\r\n\r\npackage a\r\n", Some(("a", false))),
            ("packages main", None),
            ("/* package main", None),
            ("package", None),
            ("func main() {}", None),
            ("", None),
        ] {
            assert_eq!(package(text), wanted, "{text:?}");
        }
    }
}
