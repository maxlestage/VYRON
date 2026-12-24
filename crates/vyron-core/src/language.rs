//! The programming language of a file, from its name.
//!
//! Phase 1 only names the language (status bar, icons); the analysis of each
//! language comes with the language engine (phase 3).

use std::path::Path;

/// The languages VYRON knows by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Language {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    C,
    Cpp,
    CSharp,
    Java,
    Go,
    Swift,
    Kotlin,
    Dart,
    Php,
    Ruby,
    Html,
    Css,
    Sql,
    Rythme,
    Toml,
    Json,
    Yaml,
    Markdown,
    Shell,
    /// Requests to send, as written by REST Client and the IDEs of JetBrains.
    Http,
    Lua,
    Zig,
    Haskell,
    Elixir,
    Erlang,
    Scala,
    R,
    Julia,
    Perl,
    ObjectiveC,
    OCaml,
    FSharp,
    Clojure,
    Lisp,
    Nim,
    Crystal,
    Fortran,
    Pascal,
    Ada,
    Cobol,
    Assembly,
    GdScript,
    Glsl,
    Hlsl,
    Wgsl,
    Solidity,
    Groovy,
    PowerShell,
    Batch,
    Dockerfile,
    Makefile,
    CMake,
    Nix,
    Hcl,
    Protobuf,
    GraphQL,
    Ini,
    Latex,
    VisualBasic,
    Elm,
    Gleam,
    Odin,
    Vhdl,
    Verilog,
    Prisma,
    Haxe,
    VimScript,
    Mojo,
    Xml,
    Vue,
    Svelte,
    Astro,
    /// `go.mod` and `go.work`: the server of Go reads them, but not as
    /// Go. Counted with Go where the languages are.
    GoMod,
    PlainText,
}

impl Language {
    /// Every language, in the order of their declaration.
    pub const ALL: [Language; 78] = [
        Language::Rust,
        Language::Python,
        Language::JavaScript,
        Language::TypeScript,
        Language::C,
        Language::Cpp,
        Language::CSharp,
        Language::Java,
        Language::Go,
        Language::Swift,
        Language::Kotlin,
        Language::Dart,
        Language::Php,
        Language::Ruby,
        Language::Html,
        Language::Css,
        Language::Sql,
        Language::Rythme,
        Language::Toml,
        Language::Json,
        Language::Yaml,
        Language::Markdown,
        Language::Shell,
        Language::Http,
        Language::Lua,
        Language::Zig,
        Language::Haskell,
        Language::Elixir,
        Language::Erlang,
        Language::Scala,
        Language::R,
        Language::Julia,
        Language::Perl,
        Language::ObjectiveC,
        Language::OCaml,
        Language::FSharp,
        Language::Clojure,
        Language::Lisp,
        Language::Nim,
        Language::Crystal,
        Language::Fortran,
        Language::Pascal,
        Language::Ada,
        Language::Cobol,
        Language::Assembly,
        Language::GdScript,
        Language::Glsl,
        Language::Hlsl,
        Language::Wgsl,
        Language::Solidity,
        Language::Groovy,
        Language::PowerShell,
        Language::Batch,
        Language::Dockerfile,
        Language::Makefile,
        Language::CMake,
        Language::Nix,
        Language::Hcl,
        Language::Protobuf,
        Language::GraphQL,
        Language::Ini,
        Language::Latex,
        Language::VisualBasic,
        Language::Elm,
        Language::Gleam,
        Language::Odin,
        Language::Vhdl,
        Language::Verilog,
        Language::Prisma,
        Language::Haxe,
        Language::VimScript,
        Language::Mojo,
        Language::Xml,
        Language::Vue,
        Language::Svelte,
        Language::Astro,
        Language::GoMod,
        Language::PlainText,
    ];

    /// The language of a file, from its extension or its whole name.
    pub fn from_path(path: &Path) -> Language {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match name.as_str() {
            "cargo.lock" | "rythme.lock" | "poetry.lock" | "uv.lock" | "pdm.lock" | "pipfile" => {
                return Language::Toml;
            }
            "pipfile.lock" => return Language::Json,
            "go.mod" | "go.work" => return Language::GoMod,
            "jenkinsfile" => return Language::Groovy,
            "dockerfile" => return Language::Dockerfile,
            "containerfile" => return Language::Dockerfile,
            "makefile" => return Language::Makefile,
            "gnumakefile" => return Language::Makefile,
            "cmakelists.txt" => return Language::CMake,
            "env" => return Language::Ini,
            ".env" => return Language::Ini,
            ".gitconfig" => return Language::Ini,
            ".editorconfig" => return Language::Ini,
            ".npmrc" => return Language::Ini,
            ".bashrc" | ".bash_profile" | ".bash_login" | ".bash_logout" | ".bash_aliases"
            | ".profile" | ".zshrc" | ".zshenv" | ".zprofile" | ".zlogin" | ".zlogout"
            | ".kshrc" => return Language::Shell,
            "vimrc" => return Language::VimScript,
            ".vimrc" => return Language::VimScript,
            n if n.starts_with("dockerfile.") || n.ends_with(".dockerfile") => {
                return Language::Dockerfile;
            }
            n if n.starts_with(".env.") => return Language::Ini,
            // What pip reads: a package and its versions on each line.
            n if n.ends_with(".txt")
                && (n.starts_with("requirements") || n.starts_with("constraints")) =>
            {
                return Language::Ini;
            }
            _ => {}
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match ext.as_str() {
            "rs" => Language::Rust,
            "py" | "pyi" | "pyw" => Language::Python,
            "js" | "mjs" | "cjs" | "jsx" => Language::JavaScript,
            "ts" | "mts" | "cts" | "tsx" => Language::TypeScript,
            "c" | "h" => Language::C,
            "cc" | "cpp" | "cxx" | "hh" | "hpp" | "hxx" => Language::Cpp,
            "cs" => Language::CSharp,
            "java" => Language::Java,
            "go" => Language::Go,
            "swift" => Language::Swift,
            "kt" | "kts" => Language::Kotlin,
            "dart" => Language::Dart,
            "php" => Language::Php,
            "rb" => Language::Ruby,
            "html" | "htm" => Language::Html,
            "css" | "scss" | "sass" | "less" => Language::Css,
            "sql" => Language::Sql,
            "ry" => Language::Rythme,
            "toml" => Language::Toml,
            "json" | "jsonc" | "webmanifest" | "ipynb" => Language::Json,
            "yml" | "yaml" => Language::Yaml,
            "md" | "markdown" => Language::Markdown,
            "sh" | "bash" | "zsh" | "ksh" | "fish" | "bats" => Language::Shell,
            "http" | "rest" => Language::Http,
            "lua" | "luau" | "rockspec" => Language::Lua,
            "zig" | "zon" => Language::Zig,
            "hs" | "lhs" => Language::Haskell,
            "ex" | "exs" => Language::Elixir,
            "erl" | "hrl" => Language::Erlang,
            "scala" | "sc" | "sbt" => Language::Scala,
            "r" => Language::R,
            "jl" => Language::Julia,
            "pl" | "pm" | "t" | "pod" => Language::Perl,
            "m" | "mm" => Language::ObjectiveC,
            "ml" | "mli" => Language::OCaml,
            "fs" | "fsi" | "fsx" => Language::FSharp,
            "clj" | "cljs" | "cljc" | "edn" => Language::Clojure,
            "lisp" | "lsp" | "cl" | "el" | "scm" | "ss" | "rkt" => Language::Lisp,
            "nim" | "nims" | "nimble" => Language::Nim,
            "cr" => Language::Crystal,
            "f90" | "f95" | "f03" | "f08" | "f" | "for" | "ftn" => Language::Fortran,
            "pas" | "pp" | "dpr" | "lpr" | "dfm" => Language::Pascal,
            "adb" | "ads" | "ada" => Language::Ada,
            "cob" | "cbl" | "cpy" => Language::Cobol,
            "asm" | "s" | "nasm" => Language::Assembly,
            "gd" => Language::GdScript,
            "glsl" | "vert" | "frag" | "geom" | "comp" | "tesc" | "tese" | "vs" | "gdshader"
            | "shader" => Language::Glsl,
            "hlsl" | "fx" | "fxh" | "hlsli" | "usf" | "ush" => Language::Hlsl,
            "wgsl" => Language::Wgsl,
            "sol" => Language::Solidity,
            "groovy" | "gradle" | "gvy" | "jenkinsfile" => Language::Groovy,
            "ps1" | "psm1" | "psd1" => Language::PowerShell,
            "bat" | "cmd" => Language::Batch,
            "dockerfile" | "containerfile" => Language::Dockerfile,
            "mk" | "mak" => Language::Makefile,
            "cmake" => Language::CMake,
            "nix" => Language::Nix,
            "tf" | "tfvars" | "hcl" | "nomad" => Language::Hcl,
            "proto" => Language::Protobuf,
            "graphql" | "gql" | "graphqls" => Language::GraphQL,
            "ini" | "cfg" | "conf" | "properties" | "editorconfig" | "gitconfig" | "npmrc"
            | "service" | "desktop" => Language::Ini,
            "tex" | "sty" | "cls" | "bib" | "ltx" => Language::Latex,
            "vb" | "vbs" | "bas" => Language::VisualBasic,
            "elm" => Language::Elm,
            "gleam" => Language::Gleam,
            "odin" => Language::Odin,
            "vhd" | "vhdl" => Language::Vhdl,
            "v" | "sv" | "svh" | "vh" => Language::Verilog,
            "prisma" => Language::Prisma,
            "hx" | "hxml" => Language::Haxe,
            "vim" => Language::VimScript,
            "mojo" => Language::Mojo,
            "xml" | "svg" | "xsd" | "xsl" | "xslt" | "plist" | "csproj" | "fsproj" | "vbproj"
            | "props" | "targets" | "resx" | "xaml" | "storyboard" | "tmx" => Language::Xml,
            "vue" => Language::Vue,
            "svelte" => Language::Svelte,
            "astro" => Language::Astro,
            _ => Language::PlainText,
        }
    }

    /// The language of a file whose text is known: its name first, then, for
    /// a name that says nothing, what its first line says runs it.
    pub fn of_file(path: &Path, text: &str) -> Language {
        let named = Language::from_path(path);
        let ending = path.extension().and_then(|e| e.to_str());
        // A text is one, even one that shows a script.
        if named != Language::PlainText || matches!(ending, Some("txt" | "text" | "log")) {
            return named;
        }
        crate::script::runner(text)
            .and_then(|runner| runner.language())
            .unwrap_or(named)
    }

    /// What opens and closes a comment that can hold several lines, if the
    /// language has one.
    pub fn block_comment(self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Language::Rust
            | Language::JavaScript
            | Language::TypeScript
            | Language::C
            | Language::Cpp
            | Language::CSharp
            | Language::Java
            | Language::Go
            | Language::Swift
            | Language::Kotlin
            | Language::Dart
            | Language::Php
            | Language::Css
            | Language::Sql
            | Language::Scala
            | Language::ObjectiveC
            | Language::Glsl
            | Language::Hlsl
            | Language::Wgsl
            | Language::Solidity
            | Language::Groovy
            | Language::Protobuf
            | Language::Odin
            | Language::Verilog
            | Language::Haxe
            | Language::GraphQL => ("/*", "*/"),
            Language::Html
            | Language::Xml
            | Language::Markdown
            | Language::Vue
            | Language::Svelte
            | Language::Astro => ("<!--", "-->"),
            Language::Lua => ("--[[", "]]"),
            Language::Haskell | Language::Elm => ("{-", "-}"),
            Language::OCaml | Language::FSharp | Language::Pascal => ("(*", "*)"),
            Language::PowerShell => ("<#", "#>"),
            Language::Julia => ("#=", "=#"),
            Language::Nim => ("#[", "]#"),
            _ => return None,
        })
    }

    /// What starts a comment to the end of the line, if the language has it.
    pub fn line_comment(self) -> Option<&'static str> {
        Some(match self {
            Language::Rust
            | Language::JavaScript
            | Language::TypeScript
            | Language::C
            | Language::Cpp
            | Language::CSharp
            | Language::Java
            | Language::Go
            | Language::Swift
            | Language::Kotlin
            | Language::Dart
            | Language::Php => "//",
            Language::Python
            | Language::Ruby
            | Language::Rythme
            | Language::Toml
            | Language::Yaml
            | Language::Shell
            | Language::Http => "#",
            Language::Sql => "--",
            Language::Html | Language::Css | Language::Json | Language::Markdown => return None,
            Language::Lua | Language::Haskell | Language::Ada | Language::Elm | Language::Vhdl => {
                "--"
            }
            Language::Zig
            | Language::Scala
            | Language::ObjectiveC
            | Language::FSharp
            | Language::Pascal
            | Language::Glsl
            | Language::Hlsl
            | Language::Wgsl
            | Language::Solidity
            | Language::Groovy
            | Language::Protobuf
            | Language::Gleam
            | Language::Odin
            | Language::Verilog
            | Language::Prisma
            | Language::Haxe
            | Language::GoMod => "//",
            Language::Elixir
            | Language::R
            | Language::Julia
            | Language::Perl
            | Language::Nim
            | Language::Crystal
            | Language::GdScript
            | Language::PowerShell
            | Language::Dockerfile
            | Language::Makefile
            | Language::CMake
            | Language::Nix
            | Language::Hcl
            | Language::GraphQL
            | Language::Ini
            | Language::Mojo => "#",
            Language::Erlang | Language::Latex => "%",
            Language::OCaml
            | Language::Xml
            | Language::Vue
            | Language::Svelte
            | Language::Astro => return None,
            Language::Clojure | Language::Lisp | Language::Assembly => ";",
            Language::Fortran => "!",
            Language::Cobol => "*>",
            Language::Batch => "::",
            Language::VisualBasic => "'",
            Language::VimScript => "\"",
            Language::PlainText => return None,
        })
    }

    /// The name of the language, as shown in the status bar.
    pub fn name(self) -> &'static str {
        match self {
            Language::Rust => "Rust",
            Language::Python => "Python",
            Language::JavaScript => "JavaScript",
            Language::TypeScript => "TypeScript",
            Language::C => "C",
            Language::Cpp => "C++",
            Language::CSharp => "C#",
            Language::Java => "Java",
            Language::Go => "Go",
            Language::Swift => "Swift",
            Language::Kotlin => "Kotlin",
            Language::Dart => "Dart",
            Language::Php => "PHP",
            Language::Ruby => "Ruby",
            Language::Html => "HTML",
            Language::Css => "CSS",
            Language::Sql => "SQL",
            Language::Rythme => "RYTHME",
            Language::Toml => "TOML",
            Language::Json => "JSON",
            Language::Yaml => "YAML",
            Language::Markdown => "Markdown",
            Language::Shell => "Shell",
            Language::Http => "HTTP",
            Language::Lua => "Lua",
            Language::Zig => "Zig",
            Language::Haskell => "Haskell",
            Language::Elixir => "Elixir",
            Language::Erlang => "Erlang",
            Language::Scala => "Scala",
            Language::R => "R",
            Language::Julia => "Julia",
            Language::Perl => "Perl",
            Language::ObjectiveC => "Objective-C",
            Language::OCaml => "OCaml",
            Language::FSharp => "F#",
            Language::Clojure => "Clojure",
            Language::Lisp => "Lisp",
            Language::Nim => "Nim",
            Language::Crystal => "Crystal",
            Language::Fortran => "Fortran",
            Language::Pascal => "Pascal",
            Language::Ada => "Ada",
            Language::Cobol => "COBOL",
            Language::Assembly => "Assembly",
            Language::GdScript => "GDScript",
            Language::Glsl => "GLSL",
            Language::Hlsl => "HLSL",
            Language::Wgsl => "WGSL",
            Language::Solidity => "Solidity",
            Language::Groovy => "Groovy",
            Language::PowerShell => "PowerShell",
            Language::Batch => "Batch",
            Language::Dockerfile => "Dockerfile",
            Language::Makefile => "Makefile",
            Language::CMake => "CMake",
            Language::Nix => "Nix",
            Language::Hcl => "HCL",
            Language::Protobuf => "Protocol Buffers",
            Language::GraphQL => "GraphQL",
            Language::Ini => "INI",
            Language::Latex => "LaTeX",
            Language::VisualBasic => "Visual Basic",
            Language::Elm => "Elm",
            Language::Gleam => "Gleam",
            Language::Odin => "Odin",
            Language::Vhdl => "VHDL",
            Language::Verilog => "Verilog",
            Language::Prisma => "Prisma",
            Language::Haxe => "Haxe",
            Language::VimScript => "Vim script",
            Language::Mojo => "Mojo",
            Language::Xml => "XML",
            Language::Vue => "Vue",
            Language::Svelte => "Svelte",
            Language::Astro => "Astro",
            Language::GoMod => "Go modules",
            Language::PlainText => "Text",
        }
    }

    /// A short badge for the language, for the explorer and the tabs.
    pub fn badge(self) -> &'static str {
        match self {
            Language::Rust => "rs",
            Language::Python => "py",
            Language::JavaScript => "js",
            Language::TypeScript => "ts",
            Language::C => "c",
            Language::Cpp => "c++",
            Language::CSharp => "c#",
            Language::Java => "jv",
            Language::Go => "go",
            Language::Swift => "sw",
            Language::Kotlin => "kt",
            Language::Dart => "dt",
            Language::Php => "php",
            Language::Ruby => "rb",
            Language::Html => "<>",
            Language::Css => "#",
            Language::Sql => "sql",
            Language::Rythme => "ry",
            Language::Toml => "tml",
            Language::Json => "{}",
            Language::Yaml => "yml",
            Language::Markdown => "md",
            Language::Shell => "$",
            Language::Http => "http",
            Language::Lua => "lua",
            Language::Zig => "zig",
            Language::Haskell => "hs",
            Language::Elixir => "ex",
            Language::Erlang => "erl",
            Language::Scala => "sc",
            Language::R => "R",
            Language::Julia => "jl",
            Language::Perl => "pl",
            Language::ObjectiveC => "objc",
            Language::OCaml => "ml",
            Language::FSharp => "f#",
            Language::Clojure => "clj",
            Language::Lisp => "lsp",
            Language::Nim => "nim",
            Language::Crystal => "cr",
            Language::Fortran => "f90",
            Language::Pascal => "pas",
            Language::Ada => "ada",
            Language::Cobol => "cob",
            Language::Assembly => "asm",
            Language::GdScript => "gd",
            Language::Glsl => "glsl",
            Language::Hlsl => "hlsl",
            Language::Wgsl => "wgsl",
            Language::Solidity => "sol",
            Language::Groovy => "gy",
            Language::PowerShell => "ps1",
            Language::Batch => "bat",
            Language::Dockerfile => "dkr",
            Language::Makefile => "mk",
            Language::CMake => "cmk",
            Language::Nix => "nix",
            Language::Hcl => "tf",
            Language::Protobuf => "pb",
            Language::GraphQL => "gql",
            Language::Ini => "ini",
            Language::Latex => "tex",
            Language::VisualBasic => "vb",
            Language::Elm => "elm",
            Language::Gleam => "glm",
            Language::Odin => "odn",
            Language::Vhdl => "vhd",
            Language::Verilog => "sv",
            Language::Prisma => "psm",
            Language::Haxe => "hx",
            Language::VimScript => "vim",
            Language::Mojo => "mojo",
            Language::Xml => "xml",
            Language::Vue => "vue",
            Language::Svelte => "svl",
            Language::Astro => "ast",
            Language::GoMod => "mod",
            Language::PlainText => "txt",
        }
    }

    /// The hue of the language (0 to 360), to color its badge.
    pub fn hue(self) -> f32 {
        match self {
            Language::Rust => 22.0,
            Language::Python => 210.0,
            Language::JavaScript => 52.0,
            Language::TypeScript => 205.0,
            Language::C | Language::Cpp => 220.0,
            Language::CSharp => 275.0,
            Language::Java => 15.0,
            Language::Go => 190.0,
            Language::Swift => 12.0,
            Language::Kotlin => 265.0,
            Language::Dart => 195.0,
            Language::Php => 240.0,
            Language::Ruby => 355.0,
            Language::Html => 18.0,
            Language::Css => 290.0,
            Language::Sql => 45.0,
            Language::Rythme => 262.0,
            Language::Toml => 30.0,
            Language::Json => 48.0,
            Language::Yaml => 0.0,
            Language::Markdown => 200.0,
            Language::Shell => 120.0,
            Language::Http => 160.0,
            Language::Lua => 235.0,
            Language::Zig => 35.0,
            Language::Haskell => 280.0,
            Language::Elixir => 270.0,
            Language::Erlang => 340.0,
            Language::Scala => 0.0,
            Language::R => 210.0,
            Language::Julia => 290.0,
            Language::Perl => 230.0,
            Language::ObjectiveC => 215.0,
            Language::OCaml => 30.0,
            Language::FSharp => 200.0,
            Language::Clojure => 140.0,
            Language::Lisp => 95.0,
            Language::Nim => 50.0,
            Language::Crystal => 0.0,
            Language::Fortran => 260.0,
            Language::Pascal => 210.0,
            Language::Ada => 145.0,
            Language::Cobol => 205.0,
            Language::Assembly => 0.0,
            Language::GdScript => 210.0,
            Language::Glsl => 320.0,
            Language::Hlsl => 310.0,
            Language::Wgsl => 300.0,
            Language::Solidity => 250.0,
            Language::Groovy => 195.0,
            Language::PowerShell => 215.0,
            Language::Batch => 120.0,
            Language::Dockerfile => 200.0,
            Language::Makefile => 30.0,
            Language::CMake => 120.0,
            Language::Nix => 215.0,
            Language::Hcl => 255.0,
            Language::Protobuf => 170.0,
            Language::GraphQL => 320.0,
            Language::Ini => 40.0,
            Language::Latex => 100.0,
            Language::VisualBasic => 230.0,
            Language::Elm => 195.0,
            Language::Gleam => 320.0,
            Language::Odin => 215.0,
            Language::Vhdl => 130.0,
            Language::Verilog => 150.0,
            Language::Prisma => 230.0,
            Language::Haxe => 30.0,
            Language::VimScript => 130.0,
            Language::Mojo => 15.0,
            Language::Xml => 25.0,
            Language::Vue => 150.0,
            Language::Svelte => 15.0,
            Language::Astro => 280.0,
            Language::GoMod => 190.0,
            Language::PlainText => 230.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_languages_by_extension_and_name() {
        assert_eq!(
            Language::from_path(Path::new("src/main.rs")),
            Language::Rust
        );
        assert_eq!(Language::from_path(Path::new("app.RY")), Language::Rythme);
        assert_eq!(
            Language::from_path(Path::new("a/b/Cargo.lock")),
            Language::Toml
        );
        assert_eq!(
            Language::from_path(Path::new("Makefile")),
            Language::Makefile
        );
        assert_eq!(Language::from_path(Path::new("x.hpp")), Language::Cpp);
        assert_eq!(
            Language::from_path(Path::new("README")),
            Language::PlainText
        );
        assert_eq!(Language::Cpp.name(), "C++");
        let of = |p: &str| Language::from_path(Path::new(p));
        assert_eq!(of("Dockerfile"), Language::Dockerfile);
        assert_eq!(of("Dockerfile.dev"), Language::Dockerfile);
        assert_eq!(of("CMakeLists.txt"), Language::CMake);
        assert_eq!(of("Makefile"), Language::Makefile);
        assert_eq!(of(".env.local"), Language::Ini);
        assert_eq!(of("Jenkinsfile"), Language::Groovy);
        assert_eq!(of("player.gd"), Language::GdScript);
        assert_eq!(of("water.frag"), Language::Glsl);
        assert_eq!(of("main.tf"), Language::Hcl);
        for lock in ["poetry.lock", "uv.lock", "rythme.lock", "Pipfile"] {
            assert_eq!(of(lock), Language::Toml, "{lock}");
        }
        assert_eq!(of("Pipfile.lock"), Language::Json);
        for list in [
            "requirements.txt",
            "requirements-dev.txt",
            "constraints.txt",
        ] {
            assert_eq!(of(list), Language::Ini, "{list}");
        }
        assert_eq!(of("notes.txt"), Language::PlainText);
        assert_eq!(of("build.ps1"), Language::PowerShell);
        assert_eq!(of("App.vue"), Language::Vue);
        assert_eq!(of("icon.svg"), Language::Xml);
        assert_eq!(Language::FSharp.name(), "F#");
        assert_eq!(Language::Lua.line_comment(), Some("--"));
        assert_eq!(Language::OCaml.line_comment(), None);
    }

    #[test]
    fn the_files_of_a_shell_are_known_by_their_name() {
        let of = |p: &str| Language::from_path(Path::new(p));
        for file in [
            "deploy.sh",
            "a.ksh",
            "cart.bats",
            ".bashrc",
            ".bash_profile",
            ".bash_login",
            ".bash_logout",
            ".bash_aliases",
            ".profile",
            ".zshrc",
            ".zshenv",
            ".zprofile",
            ".zlogin",
            ".zlogout",
            ".kshrc",
            "home/nora/.bashrc",
        ] {
            assert_eq!(of(file), Language::Shell, "{file}");
        }
        assert_eq!(of("bashrc.md"), Language::Markdown);
        assert_eq!(of("profile"), Language::PlainText);
    }
}
