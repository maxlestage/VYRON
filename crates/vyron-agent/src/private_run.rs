//! The private files a command of the agent shows. The person let it run,
//! and what it prints goes to the model: a file it reads is then as one
//! read by `read_file`, and the window has to know which.
//!
//! What a command does cannot be told from its words. A private file it
//! names counts as read: once too many asks the person a question they could
//! have done without, once too few sends their keys without one.

use crate::is_private;
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use vyron_core::process::{unmarked, unmarked_text};

/// The private files that `command`, run at `root`, names: those that are
/// there, and those that Git shows from the past or that it takes away
/// itself, there or not. Each by its path in the project, or in full
/// outside of it. Asked before the command and after it: it may make the
/// file it reads.
pub(crate) fn named(root: &Path, command: &str) -> BTreeSet<String> {
    let command = if cfg!(windows) {
        command.replace('\\', "/")
    } else {
        // A blank that does not end a word, until the words are told apart.
        command.replace("\\ ", "\0")
    };
    // Where a name can start from: the root, then each folder it goes to.
    let mut from = vec![root.to_path_buf()];
    let mut found = BTreeSet::new();
    // `2>&1` does not end a command.
    let command = command.replace(">&", ">");
    for part in command.split([';', '|', '&', '\n']) {
        let mut goes = false;
        let mut git = false;
        // Whether the files named count without being there.
        let mut gone = false;
        let mut after_git = false;
        for word in words(part) {
            let word = at_home(&unmarked_text(&word.replace('\0', " ")));
            let first_of_git = std::mem::replace(&mut after_git, is_git(&word));
            if goes {
                // `cd -` goes back to a folder already known.
                goes = word.starts_with('-') && word != "-";
                if !word.starts_with('-') {
                    let last = from.len() - 1;
                    let to = from[last].join(&word);
                    // For `cmd`, `/d` is an option before the folder.
                    goes = word.eq_ignore_ascii_case("/d");
                    from.insert(if goes { last } else { last + 1 }, to);
                }
                continue;
            }
            git |= after_git;
            let is = |names: &[&str]| names.iter().any(|n| word.eq_ignore_ascii_case(n));
            goes = is(&["cd", "chdir", "pushd"]) || (first_of_git && word == "-C");
            gone |=
                is(&["rm", "del", "erase", "unlink"]) || (git && is(&["--", "blame", "annotate"]));
            for (name, of_commit) in names(&word) {
                let gone = gone || (git && of_commit);
                for (at, folder) in from.iter().enumerate() {
                    let gone = gone && at + 1 == from.len();
                    for file in files(root, folder, name) {
                        found.extend(shown(root, &file, gone));
                    }
                }
            }
        }
        if goes {
            // Alone, `cd` goes to the folder of the person.
            from.extend(home().map(PathBuf::from));
        }
    }
    found
}

/// The private files whose lines are in what `command` printed, as `grep`
/// and Git say them: neither has to be told their name.
pub(crate) fn printed(root: &Path, command: &str, output: &str) -> BTreeSet<String> {
    let git = words(command).iter().any(|word| is_git(word));
    // Each name once: the disk is not asked about each line. With it,
    // whether it counts without being there.
    let mut names = BTreeSet::new();
    for line in output.lines() {
        if let Some(name) = (line.strip_prefix("+++ ")).or(line.strip_prefix("--- ")) {
            let name = name.split('\t').next().unwrap_or(name).trim_end();
            let name = name.trim_matches('"');
            // `a/` and `b/`, or what the settings of Git put there: it can
            // tell of a file that is only in its past.
            names.insert(match name.split_once('/') {
                Some((side, name)) if side.len() == 1 => (name, true),
                _ => (name, false),
            });
            continue;
        }
        let mut colons = line.match_indices(':').map(|(at, _)| at);
        let Some(first) = colons.next() else {
            continue;
        };
        if line[first + 1..].trim().is_empty() {
            continue; // The name of a folder that is listed.
        }
        names.insert((&line[..first], false));
        if let Some(second) = colons.next() {
            // After the letter of a disk.
            names.insert((&line[..second], false));
            // `git grep` in a commit: `HEAD~3:.env:A=1`.
            if git && !line[..first].contains(char::is_whitespace) {
                names.insert((&line[first + 1..second], true));
            }
        }
    }
    names.retain(|(name, _)| is_private(name));
    let files = names.into_iter();
    files
        .filter_map(|(name, gone)| shown(root, &root.join(name), gone))
        .collect()
}

/// The words of a command. What is between quotes and has a blank is one,
/// a path can be so; then come the words in it, it can be a command.
fn words(command: &str) -> Vec<&str> {
    let ends = |c: char| c.is_whitespace() || "`;|&<>()=,".contains(c);
    let mut words = Vec::new();
    let mut rest = command;
    while let Some(at) = rest.find(['"', '\'']) {
        let (before, quoted) = rest.split_at(at);
        words.extend(before.split(ends));
        let (quote, quoted) = quoted.split_at(1);
        let (within, after) = quoted.split_once(quote).unwrap_or((quoted, ""));
        if within.trim().contains(char::is_whitespace) {
            words.push(within.trim());
        }
        words.extend(self::words(within));
        rest = after;
    }
    words.extend(rest.split(ends));
    words.retain(|word| !word.is_empty());
    words
}

/// Whether a word of a command is Git, by its name or by its path.
fn is_git(word: &str) -> bool {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    ["git", "git.exe"]
        .iter()
        .any(|git| name.eq_ignore_ascii_case(git))
}

/// The names of files a word can hold, each with whether Git would take it
/// from a commit: `HEAD:.env`. Also `@.env` for curl. The address of a site
/// holds none: on Windows, `//github.com/nora` is a folder of the network.
fn names(word: &str) -> Vec<(&str, bool)> {
    if let Some((_, path)) = word.split_once("file://") {
        let path = path.strip_prefix("localhost").unwrap_or(path);
        // `file:///C:/shop`
        let disk = path.strip_prefix('/').filter(|p| p.get(1..3) == Some(":/"));
        return vec![(disk.unwrap_or(path), false)];
    }
    if word.contains("://") {
        return Vec::new();
    }
    let mut names = vec![(word, false), (word.trim_start_matches('@'), false)];
    for (at, _) in word.match_indices(':') {
        let (before, name) = (&word[..at], &word[at + 1..]);
        if before.len() == 1 && name.starts_with('/') {
            continue; // `C:/shop`
        }
        // `git@github.com:nora/secrets` is a project, `HEAD@{1}:.env` a file.
        let site = before.contains('@') && !before.contains("@{");
        names.push((name, !site));
    }
    names
}

/// The folder of the person.
fn home() -> Option<String> {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE"));
    home.ok()
}

/// A path whose start stands for the folder of the person.
fn at_home(word: &str) -> String {
    let rest = ["~", "$HOME", "${HOME}", "%USERPROFILE%"]
        .iter()
        .find_map(|start| word.strip_prefix(start))
        .filter(|rest| rest.is_empty() || rest.starts_with('/'));
    match (rest, home()) {
        (Some(rest), Some(home)) => format!("{home}{rest}"),
        _ => word.to_owned(),
    }
}

/// The files a word of a command stands for: `.env*` can be several.
fn files(root: &Path, folder: &Path, word: &str) -> Vec<PathBuf> {
    if word.is_empty() {
        return Vec::new();
    }
    let path = folder.join(word);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
    let pattern = name.filter(|n| n.contains(['*', '?', '[']));
    let Some(name) = pattern.filter(|_| !elsewhere(root, &path)) else {
        return vec![path];
    };
    let Some(Ok(listed)) = path.parent().map(std::fs::read_dir) else {
        return Vec::new();
    };
    let listed = listed.flatten().map(|e| e.file_name());
    // The shell leaves the hidden files out, unless they are asked for.
    listed
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| name.starts_with('.') || cfg!(windows) || !n.starts_with('.'))
        .filter(|n| stands_for(&name, n))
        .map(|n| path.with_file_name(n))
        .collect()
}

/// Whether a path is on another computer than the project. To ask Windows
/// about it is to go there: that can wait long, and says who the person is.
fn elsewhere(root: &Path, path: &Path) -> bool {
    let share = |path: &Path| share(&path.to_string_lossy());
    cfg!(windows) && share(path).is_some_and(|there| share(root) != Some(there))
}

/// The computer and the shared folder a path of Windows starts with.
fn share(path: &str) -> Option<String> {
    let path = path.replace('\\', "/").to_ascii_lowercase();
    let rest = path.strip_prefix("//")?;
    let marked = rest.strip_prefix("?/").or(rest.strip_prefix("./"));
    let rest = marked.map_or(Some(rest), |rest| rest.strip_prefix("unc/"))?;
    Some(rest.split('/').take(2).collect::<Vec<_>>().join("/"))
}

/// Whether a pattern of the shell stands for this name. What is between
/// brackets counts as any letter.
fn stands_for(pattern: &str, name: &str) -> bool {
    let mut any = String::new();
    let mut within = false;
    for c in pattern.chars() {
        match c {
            ']' if within => within = false,
            _ if within => {}
            '[' => {
                within = true;
                any.push('?');
            }
            c => any.push(c),
        }
    }
    let (pattern, name): (Vec<char>, Vec<char>) = (any.chars().collect(), name.chars().collect());
    // Where to start again from: the last star, and what it stood for.
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, n));
                p += 1;
            }
            Some(c) if *c == '?' || *c == name[n] => {
                p += 1;
                n += 1;
            }
            _ => match star {
                Some((at, taken)) => {
                    star = Some((at, taken + 1));
                    p = at + 1;
                    n = taken + 1;
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

/// How a private file is told; nothing when it is not one, or not there,
/// unless it counts when `gone`.
fn shown(root: &Path, file: &Path, gone: bool) -> Option<String> {
    let named = |p: &Path| is_private(&p.to_string_lossy());
    let counts = if named(file) {
        elsewhere(root, file) || file.is_file() || (gone && !file.exists())
    } else {
        let leads = || file.canonicalize().ok();
        !elsewhere(root, file) && leads().is_some_and(|p| named(&p) && p.is_file())
    };
    if !counts {
        return None;
    }
    let mut whole = PathBuf::new();
    for part in file.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                whole.pop();
            }
            part => whole.push(part),
        }
    }
    // Windows writes the root with a mark, and a command without.
    let (whole, root) = (unmarked(&whole), unmarked(root));
    let path = whole.strip_prefix(&root).unwrap_or(&whole);
    Some(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!("vyron-private-run-{}-{next}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(dir.join("shop")).unwrap();
        std::fs::create_dir_all(dir.join("shop two")).unwrap();
        let dir = dir.canonicalize().unwrap();
        for file in [
            ".env",
            ".env.local",
            ".env.example",
            "README.md",
            "server.key",
            "shop/.env",
            "shop two/.env",
        ] {
            std::fs::write(dir.join(file), "A=1\n").unwrap();
        }
        dir
    }

    fn list(found: BTreeSet<String>) -> Vec<String> {
        found.into_iter().map(|f| f.replace('\\', "/")).collect()
    }

    #[test]
    fn a_private_file_is_found_in_a_command() {
        let root = project();
        for (command, expected) in [
            ("cat .env", vec![".env"]),
            ("cat ./shop/../.env", vec![".env"]),
            ("cat '.env' README.md | head", vec![".env"]),
            ("grep KEY <.env", vec![".env"]),
            ("node --env-file=.env app.js", vec![".env"]),
            ("curl -d @.env localhost", vec![".env"]),
            ("git show HEAD:.env", vec![".env"]),
            ("cd shop && cat .env", vec![".env", "shop/.env"]),
            ("cat shop/.env", vec!["shop/.env"]),
            ("cat .env*", vec![".env", ".env.local"]),
            ("cat *.key", vec!["server.key"]),
            ("cat *", vec!["server.key"]),
            ("cat server.[jk]ey", vec!["server.key"]),
            ("cd /d shop && type .env", vec![".env", "shop/.env"]),
            ("cd -P -- shop; cat .env", vec![".env", "shop/.env"]),
            ("cd - && cat shop/.env", vec!["shop/.env"]),
            ("cat 'shop two/.env'", vec!["shop two/.env"]),
            ("sh -c \"cat 'shop two/.env'\"", vec!["shop two/.env"]),
            ("cd \"shop two\" && cat .env", vec![".env", "shop two/.env"]),
            ("curl https://localhost/.env -d @.env", vec![".env"]),
            // Git shows them from the past.
            ("git show HEAD~3:old.key", vec!["old.key"]),
            ("git show :old.key 2>&1", vec!["old.key"]),
            ("git show HEAD@{1}:shop/old.key", vec!["shop/old.key"]),
            ("git log -p 2>&1 -- old.key | cat", vec!["old.key"]),
            ("/usr/bin/git blame HEAD~3 old.key", vec!["old.key"]),
            ("git -C shop show HEAD:.env.prod", vec!["shop/.env.prod"]),
            // Made, read and taken away by the command.
            (
                "tool > .env.tmp; cat .env.tmp; rm .env.tmp",
                vec![".env.tmp"],
            ),
            // Neither a private one, nor one that is there.
            ("cat .env.example README.md", vec![]),
            ("cp .env.example .env.test", vec![]),
            ("cargo test", vec![]),
            ("jq .key package.json | grep credentials", vec![]),
            ("git log -p -- README.md | grep credentials", vec![]),
            ("git commit -m 'Hide the credentials'", vec![]),
            ("git clone git@example.com:nora/secrets", vec![]),
            ("git clone https://example.com/nora/secrets", vec![]),
        ] {
            if cfg!(windows) && command == "cat *" {
                continue; // The hidden files are in it there.
            }
            assert_eq!(list(named(&root, command)), expected, "{command}");
        }
        // Outside of the project, by its whole path.
        let other = project();
        let key = other.join("server.key");
        let shown = unmarked(&key).display().to_string();
        let slashed = shown.replace('\\', "/");
        for command in [
            format!("cat \"{}\"", key.display()),
            format!("cat {shown}"),
            format!("curl file:///{}", slashed.trim_start_matches('/')),
        ] {
            assert_eq!(named(&root, &command), [shown.clone()].into(), "{command}");
        }
        // Inside of it, both ways are its path in it.
        let env = root.join(".env");
        for path in [env.display(), unmarked(&env).display()] {
            let found = named(&root, &format!("cat {path}"));
            assert_eq!(list(found), [".env"], "{path}");
        }
        std::fs::remove_dir_all(root).ok();
        std::fs::remove_dir_all(other).ok();
    }

    /// The folder of the person, by each of its names.
    #[test]
    fn a_command_can_go_to_the_folder_of_the_person() {
        let home = home().unwrap();
        for word in ["~", "$HOME", "${HOME}", "%USERPROFILE%"] {
            assert_eq!(at_home(word), home);
            assert_eq!(at_home(&format!("{word}/.npmrc")), format!("{home}/.npmrc"));
        }
        assert_eq!(at_home("~nora/.npmrc"), "~nora/.npmrc");
        // Each file is looked for there: one that Git counts shows it.
        let root = project();
        let there = Path::new(&home).join("old.key");
        for command in ["cd ~", "cd", "cd $HOME", "cd \"${HOME}\""] {
            let command = format!("{command} && git show HEAD:old.key");
            let found = named(&root, &command);
            assert_eq!(found, [there.display().to_string()].into(), "{command}");
        }
        std::fs::remove_dir_all(root).ok();
    }

    /// On Windows, the end of an address is a folder of the network: to
    /// look at it would reach that site before the command, and wait.
    #[test]
    fn the_address_of_a_site_is_no_file() {
        for word in [
            "https://github.com/nora/shop",
            "https://localhost:3000/api/*",
            "git+ssh://git@example.com/nora/shop.git",
        ] {
            assert_eq!(names(word), [], "{word}");
        }
        assert_eq!(names("file:///C:/shop/.env"), [("C:/shop/.env", false)]);
        assert_eq!(names("file:///shop/.env"), [("/shop/.env", false)]);
        for path in [
            r"\\Server\shop\.env",
            "//server/shop",
            r"\\?\UNC\server\shop\src",
            "//./unc/server/shop/src",
        ] {
            assert_eq!(share(path).as_deref(), Some("server/shop"), "{path}");
        }
        for path in [r"\\?\C:\shop", r"C:\shop", "/server/shop", "src"] {
            assert_eq!(share(path), None, "{path}");
        }
    }

    /// A private file of another computer counts by its name, and nothing
    /// is asked of that computer: this address answers to nobody.
    #[cfg(windows)]
    #[test]
    fn another_computer_is_not_asked() {
        let root = project();
        let start = std::time::Instant::now();
        let command = r"type \\192.0.2.1\shop\.env \\192.0.2.1\shop\notes \\192.0.2.1\shop\*";
        let found = list(named(&root, command));
        assert_eq!(found, ["//192.0.2.1/shop/.env"]);
        let site = "git clone https://192.0.2.1/nora/shop";
        assert!(named(&root, site).is_empty());
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
        std::fs::remove_dir_all(root).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_private_file_is_one() {
        let root = project();
        std::os::unix::fs::symlink(".env", root.join("settings")).unwrap();
        assert_eq!(list(named(&root, "cat settings")), ["settings"]);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_private_file_is_found_in_what_is_printed() {
        let root = project();
        let said = "./shop/.env:1:A=1\nREADME.md:1:A=1\n.env.old:A=1\n";
        assert_eq!(list(printed(&root, "", said)), ["shop/.env"]);
        let said = "--- a/.env\n+++ b/.env\n@@ -1 +1 @@\n-A=1\n";
        assert_eq!(list(printed(&root, "", said)), [".env"]);
        // Those of the past, which are not there any more.
        let said = "--- a/shop/old.key\n+++ /dev/null\n@@ -1 +0,0 @@\n-A=1\n";
        assert_eq!(list(printed(&root, "", said)), ["shop/old.key"]);
        let said = "--- \"a/shop two/old.key\"\t\n--- old.key\n--- credentials\n";
        assert_eq!(list(printed(&root, "", said)), ["shop two/old.key"]);
        let said = "HEAD~3:old.key:1:A=1\nHEAD~3:src/a.rs:1: credentials: 1\n";
        let grep = "git grep A HEAD~3";
        assert_eq!(list(printed(&root, grep, said)), ["old.key"]);
        assert!(printed(&root, "grep A notes", said).is_empty());
        // By its whole path, which has a colon on Windows.
        let whole = root.join(".env");
        let said = format!("{}:A=1\n", unmarked(&whole).display());
        let found = printed(&root, "", &said);
        assert_eq!(list(found), [".env"]);
        // Its name alone shows nothing of it.
        assert!(printed(&root, "git status", ".env\nREADME.md\n?? .env\n").is_empty());
        std::fs::remove_dir_all(root).ok();
    }
}
