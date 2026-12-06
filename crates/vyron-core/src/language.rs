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
    PlainText,
}

impl Language {
    /// The language of a file, from its extension or its whole name.
    pub fn from_path(path: &Path) -> Language {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match name.as_str() {
            "cargo.lock" => return Language::Toml,
            "dockerfile" | "makefile" => return Language::Shell,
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
            "json" | "jsonc" | "webmanifest" => Language::Json,
            "yml" | "yaml" => Language::Yaml,
            "md" | "markdown" => Language::Markdown,
            "sh" | "bash" | "zsh" | "fish" | "ps1" => Language::Shell,
            "http" | "rest" => Language::Http,
            _ => Language::PlainText,
        }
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
        assert_eq!(Language::from_path(Path::new("Makefile")), Language::Shell);
        assert_eq!(Language::from_path(Path::new("x.hpp")), Language::Cpp);
        assert_eq!(
            Language::from_path(Path::new("README")),
            Language::PlainText
        );
        assert_eq!(Language::Cpp.name(), "C++");
    }
}
