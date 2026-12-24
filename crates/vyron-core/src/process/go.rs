//! Where Go puts the programs it installs, gopls and Delve among them, and
//! where Go itself is: VYRON opened from the desktop does not have the
//! `PATH` that the person gave to their terminal.

use std::path::{Path, PathBuf};

/// What a person set for Go: a variable, or a line of the file where
/// `go env -w` keeps them, which Go reads after the variables.
struct Settings {
    /// The text of that file; empty when there is none.
    kept: String,
}

impl Settings {
    fn read(home: Option<&Path>) -> Settings {
        let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
        let file = match set("GOENV") {
            Some(off) if off == "off" => None,
            Some(file) => Some(PathBuf::from(file)),
            None => {
                let folder = if cfg!(windows) {
                    set("APPDATA").map(PathBuf::from)
                } else if cfg!(target_os = "macos") {
                    home.map(|home| home.join("Library/Application Support"))
                } else {
                    set("XDG_CONFIG_HOME")
                        .map(PathBuf::from)
                        .or_else(|| home.map(|home| home.join(".config")))
                };
                folder.map(|folder| folder.join("go").join("env"))
            }
        };
        let kept = file.and_then(|file| std::fs::read_to_string(file).ok());
        Settings {
            kept: kept.unwrap_or_default(),
        }
    }

    fn get(&self, name: &str) -> Option<PathBuf> {
        let set = std::env::var_os(name).filter(|value| !value.is_empty());
        set.map(PathBuf::from).or_else(|| kept(&self.kept, name))
    }
}

/// The value of a setting in the text of the file of `go env -w`.
fn kept(text: &str, name: &str) -> Option<PathBuf> {
    let value = text
        .lines()
        .filter_map(|line| line.trim().split_once('='))
        .find(|(key, _)| *key == name)?
        .1;
    (!value.is_empty()).then(|| value.into())
}

/// The folders of `go install`: `GOBIN`, else `bin` in each folder of
/// `GOPATH`. The usual one, `~/go/bin`, is not told here.
fn installed(gobin: Option<PathBuf>, gopath: Option<PathBuf>) -> Vec<PathBuf> {
    let paths = gopath.iter().flat_map(std::env::split_paths);
    let mut all: Vec<PathBuf> = gobin.into_iter().collect();
    all.extend(paths.map(|folder| folder.join("bin")));
    // Go wants full paths; one that a `PATH` cannot hold is of no use.
    all.retain(|folder| folder.is_absolute() && std::env::join_paths([folder]).is_ok());
    all
}

/// The folders where the person has Go install programs.
pub(super) fn tools(home: Option<&Path>) -> Vec<PathBuf> {
    let settings = Settings::read(home);
    installed(settings.get("GOBIN"), settings.get("GOPATH"))
}

/// Where the installers of go.dev and the systems put Go itself.
pub(super) fn itself() -> Vec<PathBuf> {
    let root = std::env::var_os("GOROOT").filter(|value| !value.is_empty());
    let mut roots: Vec<PathBuf> = root.into_iter().map(PathBuf::from).collect();
    if cfg!(windows) {
        let programs = std::env::var_os("ProgramFiles").map(PathBuf::from);
        roots.extend(programs.map(|programs| programs.join("Go")));
    } else {
        roots.extend(["/usr/local/go", "/usr/lib/go"].map(PathBuf::from));
    }
    roots.into_iter().map(|root| root.join("bin")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_programs_of_go_are_where_the_person_chose() {
        let top = std::env::temp_dir();
        let (one, two, own) = (top.join("one"), top.join("two"), top.join("own"));
        let both = std::env::join_paths([&one, &two]).unwrap();
        assert_eq!(
            installed(Some(own.clone()), Some(both.into())),
            [own, one.join("bin"), two.join("bin")]
        );
        // Go refuses a folder that starts from anywhere.
        assert!(installed(Some("own".into()), Some("one".into())).is_empty());
        assert!(installed(None, None).is_empty());
    }

    #[test]
    fn what_go_keeps_is_read() {
        let text = "GOFLAGS=-mod=mod\nGOBIN=/home/nora/bin\nGOPATH=\n# a word\n";
        assert_eq!(kept(text, "GOBIN"), Some("/home/nora/bin".into()));
        assert_eq!(kept(text, "GOFLAGS"), Some("-mod=mod".into()));
        for none in ["GOPATH", "GO", "GOROOT"] {
            assert_eq!(kept(text, none), None, "{none}");
        }
    }
}
