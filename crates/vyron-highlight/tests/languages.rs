//! `languages.toml` is checked when VYRON is built: a mistake is an error that
//! names the language and the setting.

#[path = "../build/languages.rs"]
mod languages;

use languages::code;
use vyron_core::Language;

const REAL: &str = include_str!("../languages.toml");

/// The real file with one passage changed.
fn with(from: &str, to: &str) -> String {
    assert!(REAL.contains(from), "{from}");
    REAL.replacen(from, to, 1)
}

#[test]
fn every_language_is_there_once() {
    let code = code(REAL).unwrap();
    for language in Language::ALL {
        let name = format!("Language::{language:?}");
        let times = code
            .split(|c: char| !c.is_alphanumeric() && c != ':')
            .filter(|word| *word == name)
            .count();
        assert_eq!(times, 1, "{name}");
    }
}

#[test]
fn what_a_language_does_not_give_is_the_default() {
    let code = code(REAL).unwrap();
    let go = code.split("Language::Go =>").nth(1).unwrap();
    let go = go.split("        },\n").next().unwrap();
    assert!(go.contains(r#"line_comments: &["//"],"#), "{go}");
    assert!(go.contains(r#"block_comment: Some(("/*", "*/")),"#), "{go}");
    assert!(go.contains("key: None,"), "{go}");
}

#[test]
fn a_mistake_names_the_language_and_the_setting() {
    for (from, to, error) in [
        (
            "rust_macros = true",
            "rust_macro = true",
            "languages.toml, Rust: `rust_macro` is not a setting",
        ),
        (
            "rust_macros = true",
            "rust_macros = \"yes\"",
            "languages.toml, Rust: `rust_macros` must be true or false",
        ),
        (
            "long_strings = [[\"`\", \"`\"]]",
            "long_strings = [[\"`\"]]",
            "languages.toml, JavaScript: `long_strings` must be a list of pairs of texts",
        ),
        (
            "names = [\"Python\"]",
            "names = [\"Python\", \"Rust\"]",
            "languages.toml, Python: Rust is there twice",
        ),
        (
            "names = [\"Python\"]",
            "names = []",
            "languages.toml, language 2: `names` must be a list of languages",
        ),
        (
            "sections = false\n",
            "",
            "languages.toml, [default]: `sections` is missing",
        ),
        (
            "sections = false\n",
            "sections = 0\n",
            "languages.toml, [default]: `sections` must be true or false",
        ),
        (
            "\n[default]\n",
            "\n[[default]]\n",
            "languages.toml: `default` must be one table, `[default]`",
        ),
    ] {
        assert_eq!(code(&with(from, to)).unwrap_err(), [error]);
    }
}

#[test]
fn the_languages_are_tables() {
    let text = REAL.split("\n[[language]]\n").next().unwrap();
    assert_eq!(
        code(text).unwrap_err(),
        ["languages.toml: `language` must be tables, `[[language]]`"]
    );
}

/// A language that repeats the default hides what is its own.
#[test]
fn no_language_repeats_the_default() {
    let file: toml::Table = REAL.parse().unwrap();
    for language in file["language"].as_array().unwrap() {
        for (key, value) in language.as_table().unwrap() {
            assert_ne!(Some(value), file["default"].get(key), "{language}");
        }
    }
}

#[test]
fn a_key_is_one_character() {
    let errors = code(&with("key = \"=\"", "key = \"==\"")).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].ends_with("`key` must be one character, or an empty text"));
}
