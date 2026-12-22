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
    /// The command to type on this computer: the one of its system,
    /// adapted to the tools it has (`pipx` rather than `pip` when it is
    /// there, since recent systems refuse `pip install` for everyone).
    pub fn command_here(&self) -> Option<String> {
        self.command().map(|c| adapt(c, &|p| which(p).is_some()))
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

/// Only its page: nothing to type that works on every computer.
const fn page(url: &'static str) -> Install {
    Install {
        any: None,
        linux: None,
        mac: None,
        windows: None,
        url,
    }
}

/// With Homebrew, on macOS and Linux.
const fn unix(cmd: &'static str, url: &'static str) -> Install {
    Install {
        any: None,
        linux: Some(cmd),
        mac: Some(cmd),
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
        Language::C | Language::Cpp | Language::ObjectiveC => {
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
        Language::Lua => {
            const S: &[Server] = &[Server {
                name: "Lua Language Server",
                program: "lua-language-server",
                args: &[],
                markers: &[".luarc.json", ".luarc.jsonc", ".stylua.toml"],
                install: Install {
                    any: None,
                    linux: Some("brew install lua-language-server"),
                    mac: Some("brew install lua-language-server"),
                    windows: Some("winget install --id LuaLS.lua-language-server --exact"),
                    url: "https://luals.github.io",
                },
            }];
            S
        }
        Language::Zig => {
            const S: &[Server] = &[Server {
                name: "ZLS",
                program: "zls",
                args: &[],
                markers: &["build.zig", "build.zig.zon"],
                install: unix("brew install zls", "https://github.com/zigtools/zls"),
            }];
            S
        }
        Language::Haskell => {
            const S: &[Server] = &[Server {
                name: "Haskell Language Server",
                program: "haskell-language-server-wrapper",
                args: &["--lsp"],
                markers: &["stack.yaml", "cabal.project", "package.yaml", "*.cabal"],
                install: npm(
                    "ghcup install hls",
                    "https://haskell-language-server.readthedocs.io",
                ),
            }];
            S
        }
        Language::Elixir => {
            const S: &[Server] = &[
                Server {
                    name: "Expert",
                    program: "expert",
                    args: &["--stdio"],
                    markers: &["mix.exs"],
                    install: unix(
                        "brew install expert",
                        "https://github.com/elixir-lang/expert",
                    ),
                },
                Server {
                    name: "ElixirLS",
                    program: "elixir-ls",
                    args: &[],
                    markers: &["mix.exs"],
                    install: unix(
                        "brew install elixir-ls",
                        "https://github.com/elixir-lsp/elixir-ls",
                    ),
                },
            ];
            S
        }
        Language::Erlang => {
            const S: &[Server] = &[Server {
                name: "Erlang LS",
                program: "erlang_ls",
                args: &[],
                markers: &["rebar.config", "erlang.mk"],
                install: unix("brew install erlang_ls", "https://erlang-ls.github.io"),
            }];
            S
        }
        Language::Scala => {
            const S: &[Server] = &[Server {
                name: "Metals",
                program: "metals",
                args: &[],
                markers: &["build.sbt", "build.sc", "build.mill"],
                install: npm("cs install metals", "https://scalameta.org/metals"),
            }];
            S
        }
        Language::R => {
            const S: &[Server] = &[Server {
                name: "languageserver",
                program: "R",
                args: &["--no-echo", "-e", "languageserver::run()"],
                markers: &["DESCRIPTION", "*.Rproj"],
                install: npm(
                    "R -e \"install.packages('languageserver', repos='https://cloud.r-project.org')\"",
                    "https://github.com/REditorSupport/languageserver",
                ),
            }];
            S
        }
        Language::Julia => {
            const S: &[Server] = &[Server {
                name: "LanguageServer.jl",
                program: "julia",
                args: &[
                    "--startup-file=no",
                    "--history-file=no",
                    "-e",
                    "using LanguageServer; runserver()",
                ],
                markers: &["Project.toml"],
                install: npm(
                    "julia -e 'using Pkg; Pkg.add(\"LanguageServer\")'",
                    "https://github.com/julia-vscode/LanguageServer.jl",
                ),
            }];
            S
        }
        Language::Perl => {
            const S: &[Server] = &[Server {
                name: "Perl Navigator",
                program: "perlnavigator",
                args: &["--stdio"],
                markers: &["cpanfile", "Makefile.PL"],
                install: npm(
                    "npm install -g perlnavigator-server",
                    "https://github.com/bscan/PerlNavigator",
                ),
            }];
            S
        }
        Language::OCaml => {
            const S: &[Server] = &[Server {
                name: "ocamllsp",
                program: "ocamllsp",
                args: &[],
                markers: &["dune-project", "*.opam"],
                install: npm(
                    "opam install ocaml-lsp-server",
                    "https://github.com/ocaml/ocaml-lsp",
                ),
            }];
            S
        }
        Language::FSharp => {
            const S: &[Server] = &[Server {
                name: "FsAutoComplete",
                program: "fsautocomplete",
                args: &[],
                markers: &["*.fsproj", "*.sln"],
                install: npm(
                    "dotnet tool install -g fsautocomplete",
                    "https://github.com/ionide/FsAutoComplete",
                ),
            }];
            S
        }
        Language::Clojure => {
            const S: &[Server] = &[Server {
                name: "clojure-lsp",
                program: "clojure-lsp",
                args: &[],
                markers: &["deps.edn", "project.clj", "shadow-cljs.edn", "bb.edn"],
                install: unix(
                    "brew install clojure-lsp/brew/clojure-lsp-native",
                    "https://clojure-lsp.io",
                ),
            }];
            S
        }
        Language::Nim => {
            const S: &[Server] = &[Server {
                name: "nimlangserver",
                program: "nimlangserver",
                args: &[],
                markers: &["*.nimble"],
                install: npm(
                    "nimble install nimlangserver",
                    "https://github.com/nim-lang/langserver",
                ),
            }];
            S
        }
        Language::Crystal => {
            const S: &[Server] = &[Server {
                name: "Crystalline",
                program: "crystalline",
                args: &[],
                markers: &["shard.yml"],
                install: page("https://github.com/elbywan/crystalline"),
            }];
            S
        }
        Language::Fortran => {
            const S: &[Server] = &[Server {
                name: "fortls",
                program: "fortls",
                args: &[],
                markers: &[".fortls", "fpm.toml"],
                install: npm("pip install fortls", "https://fortls.fortran-lang.org"),
            }];
            S
        }
        Language::Ada => {
            const S: &[Server] = &[Server {
                name: "Ada Language Server",
                program: "ada_language_server",
                args: &[],
                markers: &["alire.toml", "*.gpr"],
                install: page("https://github.com/AdaCore/ada_language_server"),
            }];
            S
        }
        Language::Assembly => {
            const S: &[Server] = &[Server {
                name: "asm-lsp",
                program: "asm-lsp",
                args: &[],
                markers: &[".asm-lsp.toml"],
                install: npm(
                    "cargo install asm-lsp",
                    "https://github.com/bergercookie/asm-lsp",
                ),
            }];
            S
        }
        Language::Glsl => {
            const S: &[Server] = &[Server {
                name: "glsl_analyzer",
                program: "glsl_analyzer",
                args: &[],
                markers: &[],
                install: page("https://github.com/nolanderc/glsl_analyzer"),
            }];
            S
        }
        Language::Wgsl => {
            const S: &[Server] = &[Server {
                name: "wgsl-analyzer",
                program: "wgsl-analyzer",
                args: &[],
                markers: &[],
                install: page("https://github.com/wgsl-analyzer/wgsl-analyzer"),
            }];
            S
        }
        Language::Solidity => {
            const S: &[Server] = &[Server {
                name: "Solidity Language Server",
                program: "nomicfoundation-solidity-language-server",
                args: &["--stdio"],
                markers: &["hardhat.config.js", "hardhat.config.ts", "foundry.toml"],
                install: npm(
                    "npm install -g @nomicfoundation/solidity-language-server",
                    "https://github.com/NomicFoundation/hardhat-vscode",
                ),
            }];
            S
        }
        Language::Dockerfile => {
            const S: &[Server] = &[Server {
                name: "Dockerfile Language Server",
                program: "docker-langserver",
                args: &["--stdio"],
                markers: &[],
                install: npm(
                    "npm install -g dockerfile-language-server-nodejs",
                    "https://github.com/rcjsuen/dockerfile-language-server",
                ),
            }];
            S
        }
        Language::CMake => {
            const S: &[Server] = &[Server {
                name: "cmake-language-server",
                program: "cmake-language-server",
                args: &[],
                markers: &["CMakePresets.json"],
                install: npm(
                    "pip install cmake-language-server",
                    "https://github.com/regen100/cmake-language-server",
                ),
            }];
            S
        }
        Language::Nix => {
            const S: &[Server] = &[Server {
                name: "nil",
                program: "nil",
                args: &[],
                markers: &["flake.nix"],
                install: npm(
                    "nix profile install nixpkgs#nil",
                    "https://github.com/oxalica/nil",
                ),
            }];
            S
        }
        Language::Hcl => {
            const S: &[Server] = &[Server {
                name: "terraform-ls",
                program: "terraform-ls",
                args: &["serve"],
                markers: &[".terraform", ".terraform.lock.hcl"],
                install: unix(
                    "brew install hashicorp/tap/terraform-ls",
                    "https://github.com/hashicorp/terraform-ls",
                ),
            }];
            S
        }
        Language::Protobuf => {
            const S: &[Server] = &[Server {
                name: "Buf CLI",
                program: "buf",
                args: &["lsp", "serve"],
                markers: &["buf.yaml", "buf.work.yaml"],
                install: npm(
                    "npm install -g @bufbuild/buf",
                    "https://buf.build/docs/cli/editors-lsp/",
                ),
            }];
            S
        }
        Language::GraphQL => {
            const S: &[Server] = &[Server {
                name: "GraphQL Language Service",
                program: "graphql-lsp",
                args: &["server", "-m", "stream"],
                markers: &[
                    ".graphqlrc",
                    ".graphqlrc.yml",
                    ".graphqlrc.json",
                    "graphql.config.js",
                    "graphql.config.ts",
                ],
                install: npm(
                    "npm install -g graphql-language-service-cli",
                    "https://github.com/graphql/graphiql/tree/main/packages/graphql-language-service-cli",
                ),
            }];
            S
        }
        Language::Latex => {
            const S: &[Server] = &[Server {
                name: "TexLab",
                program: "texlab",
                args: &[],
                markers: &[".latexmkrc", "Tectonic.toml"],
                install: npm(
                    "cargo install --locked texlab",
                    "https://github.com/latex-lsp/texlab",
                ),
            }];
            S
        }
        Language::Elm => {
            const S: &[Server] = &[Server {
                name: "elm-language-server",
                program: "elm-language-server",
                args: &[],
                markers: &["elm.json"],
                install: npm(
                    "npm install -g @elm-tooling/elm-language-server",
                    "https://github.com/elm-tooling/elm-language-server",
                ),
            }];
            S
        }
        Language::Gleam => {
            const S: &[Server] = &[Server {
                name: "Gleam",
                program: "gleam",
                args: &["lsp"],
                markers: &["gleam.toml"],
                install: page("https://gleam.run/getting-started/installing/"),
            }];
            S
        }
        Language::Odin => {
            const S: &[Server] = &[Server {
                name: "ols",
                program: "ols",
                args: &[],
                markers: &["ols.json"],
                install: page("https://github.com/DanielGavin/ols"),
            }];
            S
        }
        Language::Vhdl => {
            const S: &[Server] = &[Server {
                name: "vhdl_ls",
                program: "vhdl_ls",
                args: &[],
                markers: &["vhdl_ls.toml"],
                install: npm(
                    "cargo install vhdl_ls",
                    "https://github.com/VHDL-LS/rust_hdl",
                ),
            }];
            S
        }
        Language::Verilog => {
            const S: &[Server] = &[Server {
                name: "svls",
                program: "svls",
                args: &[],
                markers: &[".svls.toml"],
                install: npm("cargo install svls", "https://github.com/dalance/svls"),
            }];
            S
        }
        Language::Prisma => {
            const S: &[Server] = &[Server {
                name: "Prisma Language Server",
                program: "prisma-language-server",
                args: &["--stdio"],
                markers: &["package.json"],
                install: npm(
                    "npm install -g @prisma/language-server",
                    "https://github.com/prisma/language-tools",
                ),
            }];
            S
        }
        Language::VimScript => {
            const S: &[Server] = &[Server {
                name: "vim-language-server",
                program: "vim-language-server",
                args: &["--stdio"],
                markers: &[],
                install: npm(
                    "npm install -g vim-language-server",
                    "https://github.com/iamcco/vim-language-server",
                ),
            }];
            S
        }
        Language::Mojo => {
            const S: &[Server] = &[Server {
                name: "Mojo LSP",
                program: "mojo-lsp-server",
                args: &[],
                markers: &["pixi.toml", "mojoproject.toml"],
                install: page("https://docs.modular.com/mojo/"),
            }];
            S
        }
        Language::Xml => {
            const S: &[Server] = &[Server {
                name: "LemMinX",
                program: "lemminx",
                args: &[],
                markers: &[],
                install: page("https://github.com/eclipse/lemminx"),
            }];
            S
        }
        Language::Vue => {
            const S: &[Server] = &[Server {
                name: "Vue Language Tools",
                program: "vue-language-server",
                args: &["--stdio"],
                markers: &["package.json"],
                install: npm(
                    "npm install -g @vue/language-server",
                    "https://github.com/vuejs/language-tools",
                ),
            }];
            S
        }
        Language::Svelte => {
            const S: &[Server] = &[Server {
                name: "Svelte Language Server",
                program: "svelteserver",
                args: &["--stdio"],
                markers: &["package.json", "svelte.config.js"],
                install: npm(
                    "npm install -g svelte-language-server",
                    "https://github.com/sveltejs/language-tools",
                ),
            }];
            S
        }
        Language::Astro => {
            const S: &[Server] = &[Server {
                name: "Astro Language Server",
                program: "astro-ls",
                args: &["--stdio"],
                markers: &["package.json", "astro.config.mjs"],
                install: npm(
                    "npm install -g @astrojs/language-server",
                    "https://github.com/withastro/language-tools",
                ),
            }];
            S
        }
        Language::Sql => {
            const S: &[Server] = &[Server {
                name: "sqls",
                program: "sqls",
                args: &[],
                markers: &[".sqls.yml"],
                install: npm(
                    "go install github.com/sqls-server/sqls@latest",
                    "https://github.com/sqls-server/sqls",
                ),
            }];
            S
        }
        Language::Http
        | Language::PlainText
        | Language::Lisp
        | Language::Pascal
        | Language::Cobol
        | Language::GdScript
        | Language::Hlsl
        | Language::Groovy
        | Language::PowerShell
        | Language::Batch
        | Language::Makefile
        | Language::Ini
        | Language::VisualBasic
        | Language::Haxe => {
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

/// A server the version of Rust of a project does not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingComponent {
    /// The version of Rust, as rustup names it.
    pub toolchain: String,
    /// The command that adds the server to it.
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
/// the version of the project (`rust-toolchain.toml`) came without it.
pub fn missing_component(program: &str, why: &str) -> Option<MissingComponent> {
    // error: Unknown binary 'rust-analyzer' in official toolchain '1.99.0-…'.
    // error: 'rust-analyzer' is not installed for the toolchain '1.99.0-…'.
    if !why.contains(&format!("'{program}'"))
        || !(why.contains("Unknown binary") || why.contains("is not installed for the toolchain"))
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
        command: format!("rustup component add {program} --toolchain {toolchain}"),
    })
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
        for why in [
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
