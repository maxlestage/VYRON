//! The computers the person named in their settings of `ssh`, to offer them:
//! `ssh` alone reads the rest of that file.

use std::path::Path;

/// The largest file of settings that is read.
const LARGEST: u64 = 1024 * 1024;

/// The names of `~/.ssh/config`, in their order.
pub fn hosts(home: &Path) -> Vec<String> {
    let file = home.join(".ssh").join("config");
    let small = std::fs::metadata(&file).is_ok_and(|about| about.len() <= LARGEST);
    let text = small.then(|| std::fs::read_to_string(&file).ok()).flatten();
    names(&text.unwrap_or_default())
}

/// The names of its `Host` lines, but for the patterns.
fn names(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim_start();
        let end = line.find([' ', '\t', '=']).unwrap_or(line.len());
        let (key, rest) = line.split_at(end);
        if !key.eq_ignore_ascii_case("host") {
            continue;
        }
        let rest = rest.trim_start_matches([' ', '\t', '=']);
        for word in rest.split_whitespace().take_while(|w| !w.starts_with('#')) {
            let name = word.trim_matches('"');
            let plain = crate::Address::read(name).is_ok_and(|a| a.host() == name);
            if plain && !found.iter().any(|f| f == name) {
                found.push(name.to_owned());
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_of_the_person_are_offered() {
        let text = "# mine\nHost workshop studio # two\n  HostName 192.0.2.7\n\
                    host = \"garden\"\nHost *.example.com !studio ?\nMatch host other\n\
                    Host workshop -oProxyCommand=x\n\tHost\tshed\n";
        assert_eq!(names(text), ["workshop", "studio", "garden", "shed"]);
        assert!(hosts(Path::new("/nowhere")).is_empty());
    }
}
