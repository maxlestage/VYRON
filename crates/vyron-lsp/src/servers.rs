//! Which language server speaks for which language, how to find it on the
//! computer, and how to install it when it is not there.

use std::path::{Path, PathBuf};
use vyron_core::Language;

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

/// The same command on every system.
const fn npm(cmd: &'static str, url: &'static str) -> Install {
    Install {
        any: Some(cmd),
        linux: None,
        mac: None,
        windows: None,
        url,
    }
}

/// The servers of a language, the preferred one first.
pub fn for_language(language: Language) -> &'static [Server] {
    match language {
        Language::Rust => {
            const S: &[Server] = &[Server {
                name: "rust-analyzer",
                program: "rust-analyzer",
                args: &[],
                markers: &["Cargo.toml"],
                install: Install {
                    any: Some("rustup component add rust-analyzer"),
                    linux: None,
                    mac: None,
                    windows: None,
                    url: "https://rust-analyzer.github.io",
                },
            }];
            S
        }
        Language::Python => {
            const S: &[Server] = &[
                Server {
                    name: "Pyright",
                    program: "pyright-langserver",
                    args: &["--stdio"],
                    markers: &["pyproject.toml", "setup.py", "requirements.txt"],
                    install: npm(
                        "npm install -g pyright",
                        "https://github.com/microsoft/pyright",
                    ),
                },
                Server {
                    name: "basedpyright",
                    program: "basedpyright-langserver",
                    args: &["--stdio"],
                    markers: &["pyproject.toml", "setup.py", "requirements.txt"],
                    install: npm("pip install basedpyright", "https://docs.basedpyright.com"),
                },
                Server {
                    name: "pylsp",
                    program: "pylsp",
                    args: &[],
                    markers: &["pyproject.toml", "setup.py", "requirements.txt"],
                    install: npm(
                        "pip install python-lsp-server",
                        "https://github.com/python-lsp/python-lsp-server",
                    ),
                },
            ];
            S
        }
        Language::JavaScript | Language::TypeScript => {
            const S: &[Server] = &[Server {
                name: "TypeScript",
                program: "typescript-language-server",
                args: &["--stdio"],
                markers: &["package.json", "tsconfig.json", "jsconfig.json"],
                install: npm(
                    "npm install -g typescript typescript-language-server",
                    "https://github.com/typescript-language-server/typescript-language-server",
                ),
            }];
            S
        }
        Language::C | Language::Cpp => {
            const S: &[Server] = &[Server {
                name: "clangd",
                program: "clangd",
                args: &[],
                markers: &[
                    "compile_commands.json",
                    "CMakeLists.txt",
                    "Makefile",
                    ".clangd",
                ],
                install: Install {
                    any: None,
                    linux: Some("sudo apt install clangd"),
                    mac: Some("brew install llvm"),
                    windows: Some("winget install LLVM.LLVM"),
                    url: "https://clangd.llvm.org/installation",
                },
            }];
            S
        }
        Language::Go => {
            const S: &[Server] = &[Server {
                name: "gopls",
                program: "gopls",
                args: &[],
                markers: &["go.mod", "go.work"],
                install: npm(
                    "go install golang.org/x/tools/gopls@latest",
                    "https://go.dev/gopls",
                ),
            }];
            S
        }
        Language::CSharp => {
            const S: &[Server] = &[Server {
                name: "csharp-ls",
                program: "csharp-ls",
                args: &[],
                markers: &["*.sln", "*.csproj"],
                install: npm(
                    "dotnet tool install --global csharp-ls",
                    "https://github.com/razzmatazz/csharp-language-server",
                ),
            }];
            S
        }
        Language::Java => {
            const S: &[Server] = &[Server {
                name: "Eclipse JDT",
                program: "jdtls",
                args: &[],
                markers: &["pom.xml", "build.gradle", "build.gradle.kts"],
                install: Install {
                    any: None,
                    linux: None,
                    mac: Some("brew install jdtls"),
                    windows: None,
                    url: "https://github.com/eclipse-jdtls/eclipse.jdt.ls",
                },
            }];
            S
        }
        Language::Swift => {
            const S: &[Server] = &[Server {
                name: "SourceKit-LSP",
                program: "sourcekit-lsp",
                args: &[],
                markers: &["Package.swift"],
                install: Install {
                    any: None,
                    linux: None,
                    mac: Some("xcode-select --install"),
                    windows: None,
                    url: "https://www.swift.org/install",
                },
            }];
            S
        }
        Language::Kotlin => {
            const S: &[Server] = &[Server {
                name: "Kotlin",
                program: "kotlin-language-server",
                args: &[],
                markers: &["build.gradle.kts", "build.gradle", "settings.gradle.kts"],
                install: Install {
                    any: None,
                    linux: None,
                    mac: Some("brew install kotlin-language-server"),
                    windows: None,
                    url: "https://github.com/fwcd/kotlin-language-server",
                },
            }];
            S
        }
        Language::Dart => {
            const S: &[Server] = &[Server {
                name: "Dart",
                program: "dart",
                args: &["language-server"],
                markers: &["pubspec.yaml"],
                install: npm("", "https://dart.dev/get-dart"),
            }];
            S
        }
        Language::Php => {
            const S: &[Server] = &[Server {
                name: "Intelephense",
                program: "intelephense",
                args: &["--stdio"],
                markers: &["composer.json"],
                install: npm("npm install -g intelephense", "https://intelephense.com"),
            }];
            S
        }
        Language::Ruby => {
            const S: &[Server] = &[Server {
                name: "Ruby LSP",
                program: "ruby-lsp",
                args: &[],
                markers: &["Gemfile"],
                install: npm("gem install ruby-lsp", "https://shopify.github.io/ruby-lsp"),
            }];
            S
        }
        Language::Html => {
            const S: &[Server] = &[Server {
                name: "HTML",
                program: "vscode-html-language-server",
                args: &["--stdio"],
                markers: &["package.json"],
                install: npm(
                    "npm install -g vscode-langservers-extracted",
                    "https://github.com/hrsh7th/vscode-langservers-extracted",
                ),
            }];
            S
        }
        Language::Css => {
            const S: &[Server] = &[Server {
                name: "CSS",
                program: "vscode-css-language-server",
                args: &["--stdio"],
                markers: &["package.json"],
                install: npm(
                    "npm install -g vscode-langservers-extracted",
                    "https://github.com/hrsh7th/vscode-langservers-extracted",
                ),
            }];
            S
        }
        Language::Json => {
            const S: &[Server] = &[Server {
                name: "JSON",
                program: "vscode-json-language-server",
                args: &["--stdio"],
                markers: &["package.json"],
                install: npm(
                    "npm install -g vscode-langservers-extracted",
                    "https://github.com/hrsh7th/vscode-langservers-extracted",
                ),
            }];
            S
        }
        Language::Yaml => {
            const S: &[Server] = &[Server {
                name: "YAML",
                program: "yaml-language-server",
                args: &["--stdio"],
                markers: &[],
                install: npm(
                    "npm install -g yaml-language-server",
                    "https://github.com/redhat-developer/yaml-language-server",
                ),
            }];
            S
        }
        Language::Toml => {
            const S: &[Server] = &[Server {
                name: "Taplo",
                program: "taplo",
                args: &["lsp", "stdio"],
                markers: &["Cargo.toml", "pyproject.toml"],
                install: npm(
                    "cargo install taplo-cli --locked --features lsp",
                    "https://taplo.tamasfe.dev",
                ),
            }];
            S
        }
        Language::Shell => {
            const S: &[Server] = &[Server {
                name: "Bash",
                program: "bash-language-server",
                args: &["start"],
                markers: &[],
                install: npm(
                    "npm install -g bash-language-server",
                    "https://github.com/bash-lsp/bash-language-server",
                ),
            }];
            S
        }
        Language::Rythme => {
            const S: &[Server] = &[Server {
                name: "Rythme",
                program: "rythme",
                args: &["lsp"],
                markers: &["rythme.toml", "app.ry"],
                install: npm("", "https://rythme.dev"),
            }];
            S
        }
        Language::Markdown => {
            const S: &[Server] = &[Server {
                name: "Marksman",
                program: "marksman",
                args: &["server"],
                markers: &[".marksman.toml"],
                install: Install {
                    any: None,
                    linux: Some("snap install marksman"),
                    mac: Some("brew install marksman"),
                    windows: Some("winget install Artempyanykh.Marksman"),
                    url: "https://github.com/artempyanykh/marksman",
                },
            }];
            S
        }
        Language::Sql
        | Language::Http
        | Language::PlainText
        | Language::Lua
        | Language::Zig
        | Language::Haskell
        | Language::Elixir
        | Language::Erlang
        | Language::Scala
        | Language::R
        | Language::Julia
        | Language::Perl
        | Language::ObjectiveC
        | Language::OCaml
        | Language::FSharp
        | Language::Clojure
        | Language::Lisp
        | Language::Nim
        | Language::Crystal
        | Language::Fortran
        | Language::Pascal
        | Language::Ada
        | Language::Cobol
        | Language::Assembly
        | Language::GdScript
        | Language::Glsl
        | Language::Hlsl
        | Language::Wgsl
        | Language::Solidity
        | Language::Groovy
        | Language::PowerShell
        | Language::Batch
        | Language::Dockerfile
        | Language::Makefile
        | Language::CMake
        | Language::Nix
        | Language::Hcl
        | Language::Protobuf
        | Language::GraphQL
        | Language::Ini
        | Language::Latex
        | Language::VisualBasic
        | Language::Elm
        | Language::Gleam
        | Language::Odin
        | Language::Vhdl
        | Language::Verilog
        | Language::Prisma
        | Language::Haxe
        | Language::VimScript
        | Language::Mojo
        | Language::Xml
        | Language::Vue
        | Language::Svelte
        | Language::Astro => {
            const S: &[Server] = &[];
            S
        }
    }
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
        Language::PlainText => "plaintext",
    }
}

/// Folders where programs are often installed but that a window opened
/// from the desktop does not always have in its `PATH`.
fn usual_folders() -> Vec<PathBuf> {
    let mut folders = Vec::new();
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    if let Some(home) = &home {
        for sub in [
            ".cargo/bin",
            ".local/bin",
            "go/bin",
            ".npm-global/bin",
            ".dotnet/tools",
            ".bun/bin",
            ".deno/bin",
        ] {
            folders.push(home.join(sub));
        }
    }
    if !cfg!(windows) {
        for f in [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/usr/bin",
            "/snap/bin",
        ] {
            folders.push(PathBuf::from(f));
        }
    }
    folders
}

/// The full path of a program, looked for in `PATH` and the usual folders.
pub fn which(program: &str) -> Option<PathBuf> {
    let given = Path::new(program);
    if given.is_absolute() {
        return given.is_file().then(|| given.to_path_buf());
    }
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".into())
            .split(';')
            .map(|e| e.to_ascii_lowercase())
            .chain([String::new()])
            .collect()
    } else {
        vec![String::new()]
    };
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(usual_folders())
        .flat_map(|dir| {
            extensions
                .iter()
                .map(move |e| dir.join(format!("{program}{e}")))
        })
        .find(|p| p.is_file())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_and_ids() {
        assert_eq!(for_language(Language::Rust)[0].program, "rust-analyzer");
        assert_eq!(for_language(Language::Python).len(), 3);
        assert!(for_language(Language::PlainText).is_empty());
        assert_eq!(language_id(Language::Shell), "shellscript");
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
