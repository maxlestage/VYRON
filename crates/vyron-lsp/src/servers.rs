//! Which language server speaks for which language, how to find it on the
//! computer, and how to install it when it is not there.

use std::path::{Path, PathBuf};
use vyron_core::Language;
use vyron_core::process::which;

/// How to install a server, by system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Install {
    /// The same command everywhere, when there is one.
    pub any: Option<&'static str>,
    /// On Linux.
    pub linux: Option<&'static str>,
    /// On macOS.
    pub mac: Option<&'static str>,
    /// On Windows.
    pub windows: Option<&'static str>,
    /// Its page.
    pub url: &'static str,
}

impl Install {
    /// The command to type on this computer: the one of its system,
    /// adapted to the tools it has (`pipx` rather than `pip` when it is
    /// there, since recent systems refuse `pip install` for everyone).
    pub fn command_here(&self) -> Option<String> {
        self.command().map(|c| adapt(c, &|p| which(p).is_some()))
    }

    /// The command to type in a container, which has Linux.
    pub fn command_there(&self) -> Option<&'static str> {
        self.linux.or(self.any).filter(|c| !c.is_empty())
    }

    /// The command for the system VYRON runs on.
    pub fn command(&self) -> Option<&'static str> {
        let own = if cfg!(target_os = "macos") {
            self.mac
        } else if cfg!(windows) {
            self.windows
        } else {
            self.linux
        };
        own.or(self.any).filter(|c| !c.is_empty())
    }
}

/// A language server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Server {
    /// Its name, as people know it.
    pub name: &'static str,
    /// The program.
    pub program: &'static str,
    /// Its arguments.
    pub args: &'static [&'static str],
    /// Files that mark the root of a project for it.
    pub markers: &'static [&'static str],
    /// How to install it.
    pub install: Install,
}

/// A command adapted to the programs the computer has.
pub fn adapt(cmd: &str, has: &dyn Fn(&str) -> bool) -> String {
    if let Some(rest) = cmd.strip_prefix("pip install ") {
        if has("pipx") {
            return format!("pipx install {rest}");
        }
        if !has("pip") && has("pip3") {
            return format!("pip3 install {rest}");
        }
    }
    cmd.to_owned()
}

/// The program a command needs to run: its first word (after `sudo`).
pub fn tool_of(cmd: &str) -> &str {
    let mut words = cmd.split_whitespace();
    match words.next() {
        Some("sudo") => words.next().unwrap_or_default(),
        Some(w) => w,
        None => "",
    }
}

/// Where to get the program an install command needs.
pub fn tool_page(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "npm" => "https://nodejs.org/en/download",
        "pip" | "pip3" | "pipx" => "https://pipx.pypa.io/stable/installation/",
        "cargo" | "rustup" => "https://rustup.rs",
        "go" => "https://go.dev/dl/",
        "brew" => "https://brew.sh",
        "winget" => "https://learn.microsoft.com/windows/package-manager/winget/",
        "dotnet" => "https://dotnet.microsoft.com/download",
        "opam" => "https://opam.ocaml.org/doc/Install.html",
        "ghcup" => "https://www.haskell.org/ghcup/",
        "cs" => "https://get-coursier.io/docs/cli-installation",
        "nimble" => "https://nim-lang.org/install.html",
        "nix" => "https://nixos.org/download/",
        "gem" => "https://www.ruby-lang.org/en/downloads/",
        "R" => "https://cloud.r-project.org",
        "julia" => "https://julialang.org/downloads/",
        "snap" => "https://snapcraft.io/docs/installing-snapd",
        _ => return None,
    })
}

// `for_language`, the servers of each language, written from `servers.toml`.
include!(concat!(env!("OUT_DIR"), "/servers.rs"));

/// The files at the root of a project, for one server or another: a name, or
/// `*.sln` for any file with that extension. Some come more than once.
pub fn markers() -> impl Iterator<Item = &'static str> {
    let servers = Language::ALL.iter().flat_map(|l| for_language(*l));
    servers.flat_map(|s| s.markers.iter().copied())
}

/// The name of the language in the protocol.
pub fn language_id(language: Language) -> &'static str {
    match language {
        Language::Rust => "rust",
        Language::Python => "python",
        Language::JavaScript => "javascript",
        Language::TypeScript => "typescript",
        Language::C => "c",
        Language::Cpp => "cpp",
        Language::CSharp => "csharp",
        Language::Java => "java",
        Language::Go => "go",
        Language::Swift => "swift",
        Language::Kotlin => "kotlin",
        Language::Dart => "dart",
        Language::Php => "php",
        Language::Ruby => "ruby",
        Language::Html => "html",
        Language::Css => "css",
        Language::Sql => "sql",
        Language::Rythme => "rythme",
        Language::Toml => "toml",
        Language::Json => "json",
        Language::Yaml => "yaml",
        Language::Markdown => "markdown",
        Language::Shell => "shellscript",
        Language::Http => "http",
        Language::Lua => "lua",
        Language::Zig => "zig",
        Language::Haskell => "haskell",
        Language::Elixir => "elixir",
        Language::Erlang => "erlang",
        Language::Scala => "scala",
        Language::R => "r",
        Language::Julia => "julia",
        Language::Perl => "perl",
        Language::ObjectiveC => "objective-c",
        Language::OCaml => "ocaml",
        Language::FSharp => "fsharp",
        Language::Clojure => "clojure",
        Language::Lisp => "lisp",
        Language::Nim => "nim",
        Language::Crystal => "crystal",
        Language::Fortran => "fortran",
        Language::Pascal => "pascal",
        Language::Ada => "ada",
        Language::Cobol => "cobol",
        Language::Assembly => "asm",
        Language::GdScript => "gdscript",
        Language::Glsl => "glsl",
        Language::Hlsl => "hlsl",
        Language::Wgsl => "wgsl",
        Language::Solidity => "solidity",
        Language::Groovy => "groovy",
        Language::PowerShell => "powershell",
        Language::Batch => "bat",
        Language::Dockerfile => "dockerfile",
        Language::Makefile => "makefile",
        Language::CMake => "cmake",
        Language::Nix => "nix",
        Language::Hcl => "terraform",
        Language::Protobuf => "proto",
        Language::GraphQL => "graphql",
        Language::Ini => "ini",
        Language::Latex => "latex",
        Language::VisualBasic => "vb",
        Language::Elm => "elm",
        Language::Gleam => "gleam",
        Language::Odin => "odin",
        Language::Vhdl => "vhdl",
        Language::Verilog => "verilog",
        Language::Prisma => "prisma",
        Language::Haxe => "haxe",
        Language::VimScript => "vim",
        Language::Mojo => "mojo",
        Language::Xml => "xml",
        Language::Vue => "vue",
        Language::Svelte => "svelte",
        Language::Astro => "astro",
        Language::GoMod => "go.mod",
        Language::PlainText => "plaintext",
    }
}

/// A server the version of Rust of a project does not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingComponent {
    /// The version of Rust, as rustup names it.
    pub toolchain: String,
    /// The command that adds the server to it, and the version itself when
    /// it is not there.
    pub command: String,
}

impl MissingComponent {
    /// The version alone, without the computer it is for: `1.99.0` for
    /// `1.99.0-aarch64-apple-darwin`.
    pub fn version(&self) -> &str {
        let end = ["-aarch64-", "-x86_64-", "-i686-"]
            .iter()
            .find_map(|computer| self.toolchain.find(computer));
        &self.toolchain[..end.unwrap_or(self.toolchain.len())]
    }
}

/// Reads in what a server said as it stopped that it is not there: rustup
/// puts a `rust-analyzer` for every version of Rust, that only says so when
/// the version of the project (`rust-toolchain.toml`) came without it, or is
/// not there at all.
pub fn missing_component(program: &str, why: &str) -> Option<MissingComponent> {
    // error: Unknown binary 'rust-analyzer' in official toolchain '1.99.0-…'.
    // error: 'rust-analyzer' is not installed for the toolchain '1.99.0-…'.
    // error: toolchain '1.99.0-…' is not installed
    let whole = why
        .split_once("toolchain '")
        .and_then(|(_, rest)| rest.split_once('\''))
        .is_some_and(|(_, rest)| rest.starts_with(" is not installed"));
    if whole && program != "rust-analyzer" {
        return None;
    }
    if !whole && !why.contains(&format!("'{program}'"))
        || !(whole
            || why.contains("Unknown binary")
            || why.contains("is not installed for the toolchain"))
    {
        return None;
    }
    let (_, rest) = why.split_once("toolchain '")?;
    let (toolchain, _) = rest.split_once('\'')?;
    // The name comes from a file of the project, and goes in a command: only
    // what a version is written with.
    let safe = !toolchain.is_empty()
        && !toolchain.starts_with(['-', '.'])
        && toolchain
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'));
    safe.then(|| MissingComponent {
        toolchain: toolchain.to_owned(),
        command: if whole {
            format!("rustup toolchain install {toolchain} --component {program}")
        } else {
            format!("rustup component add {program} --toolchain {toolchain}")
        },
    })
}

/// The root of the project of a file, for a server: the nearest folder
/// above it, inside `top`, that holds one of its markers; else `top`; else
/// the folder of the file.
pub fn root_for(file: &Path, server: &Server, top: Option<&Path>) -> PathBuf {
    let dir = file.parent().unwrap_or(file);
    let mut at = Some(dir);
    while let Some(d) = at {
        if let Some(top) = top
            && !d.starts_with(top)
        {
            break;
        }
        let marked = server.markers.iter().any(|m| {
            if let Some(ext) = m.strip_prefix("*.") {
                // `*.sln`: any file with that extension.
                std::fs::read_dir(d).is_ok_and(|entries| {
                    entries
                        .flatten()
                        .any(|e| e.path().extension().is_some_and(|x| x == ext))
                })
            } else {
                d.join(m).exists()
            }
        });
        if marked {
            return d.to_path_buf();
        }
        at = d.parent();
    }
    top.map(Path::to_path_buf)
        .unwrap_or_else(|| dir.to_path_buf())
}

/// The same for a file: gopls does not read `go.work` as a `go.mod`.
pub fn document_id(language: Language, file: &Path) -> &'static str {
    match language {
        Language::GoMod
            if file
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("work")) =>
        {
            "go.work"
        }
        _ => language_id(language),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rustup_says_that_a_version_of_rust_lacks_the_server() {
        let command = "rustup component add rust-analyzer --toolchain 1.99.0-aarch64-apple-darwin";
        for why in [
            "error: Unknown binary 'rust-analyzer' in official toolchain '1.99.0-aarch64-apple-darwin'.",
            "error: 'rust-analyzer' is not installed for the toolchain '1.99.0-aarch64-apple-darwin'.",
        ] {
            let m = missing_component("rust-analyzer", why).unwrap();
            assert_eq!(m.toolchain, "1.99.0-aarch64-apple-darwin");
            assert_eq!(m.command, command);
            assert_eq!(m.version(), "1.99.0");
        }
        // The version itself is not there: it comes with its server.
        let why = "error: toolchain '1.84.0-x86_64-unknown-linux-gnu' is not installed\n\
                   help: run `rustup toolchain install` to install it";
        let m = missing_component("rust-analyzer", why).unwrap();
        assert_eq!(m.version(), "1.84.0");
        assert_eq!(
            m.command,
            "rustup toolchain install 1.84.0-x86_64-unknown-linux-gnu --component rust-analyzer"
        );
        assert_eq!(missing_component("gopls", why), None);
        for why in [
            "error: toolchain '$(touch x)' is not installed",
            "error: crashed on a change",
            "error: Unknown binary 'cargo-miri' in official toolchain '1.99.0'.",
            // A version Nora built: it has no components to add.
            "error: Unknown binary 'rust-analyzer' in custom build 'nora'.",
            // The name of the version is written by the project: it never
            // puts another command in the one to run.
            "error: Unknown binary 'rust-analyzer' in official toolchain '1.99; touch x'.",
            "error: Unknown binary 'rust-analyzer' in official toolchain '$(touch x)'.",
            "error: Unknown binary 'rust-analyzer' in official toolchain '--help'.",
            "error: Unknown binary 'rust-analyzer' in official toolchain ''.",
        ] {
            assert_eq!(missing_component("rust-analyzer", why), None, "{why}");
        }
    }

    #[test]
    fn install_commands_fit_the_computer() {
        let only = |names: &'static [&'static str]| move |p: &str| names.contains(&p);
        assert_eq!(
            adapt("pip install fortls", &only(&["pipx", "pip"])),
            "pipx install fortls"
        );
        assert_eq!(
            adapt("pip install fortls", &only(&["pip3"])),
            "pip3 install fortls"
        );
        assert_eq!(
            adapt("pip install fortls", &only(&["pip"])),
            "pip install fortls"
        );
        assert_eq!(adapt("npm install -g x", &only(&[])), "npm install -g x");
        assert_eq!(tool_of("sudo apt install clangd"), "apt");
        assert_eq!(tool_of("npm install -g pyright"), "npm");
        assert_eq!(tool_page("cargo"), Some("https://rustup.rs"));
        assert_eq!(tool_page("apt"), None);
    }

    #[test]
    fn nearly_every_language_has_a_server() {
        let without: Vec<Language> = Language::ALL
            .iter()
            .copied()
            .filter(|l| for_language(*l).is_empty())
            .collect();
        assert!(without.len() <= 14, "{without:?}");
        for l in [
            Language::Lua,
            Language::Vue,
            Language::Dockerfile,
            Language::ObjectiveC,
        ] {
            assert!(!for_language(l).is_empty(), "{l:?}");
        }
        // Each server can be found on its page.
        for l in Language::ALL {
            for s in for_language(l) {
                assert!(s.install.url.starts_with("https://"), "{}", s.name);
            }
        }
    }

    #[test]
    fn servers_and_ids() {
        assert_eq!(for_language(Language::Rust)[0].program, "rust-analyzer");
        assert_eq!(for_language(Language::Python).len(), 3);
        assert!(for_language(Language::PlainText).is_empty());
        assert_eq!(language_id(Language::Shell), "shellscript");
        // gopls does not read one as the other.
        let id = |file: &str| document_id(Language::from_path(Path::new(file)), Path::new(file));
        assert_eq!(id("shop/go.mod"), "go.mod");
        assert_eq!(id("shop/go.work"), "go.work");
        assert_eq!(id("shop/main.go"), "go");
        assert!(
            for_language(Language::Rust)[0]
                .install
                .command()
                .unwrap()
                .contains("rustup")
        );
    }

    #[test]
    fn finds_roots() {
        let base = std::env::temp_dir().join(format!("vyron-lsp-root-{}", std::process::id()));
        let crate_dir = base.join("app");
        std::fs::create_dir_all(crate_dir.join("src")).unwrap();
        std::fs::write(crate_dir.join("Cargo.toml"), "[package]").unwrap();
        let file = crate_dir.join("src/main.rs");
        let rust = &for_language(Language::Rust)[0];
        assert_eq!(root_for(&file, rust, Some(&base)), crate_dir);
        let go = &for_language(Language::Go)[0];
        assert_eq!(root_for(&file, go, Some(&base)), base);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
