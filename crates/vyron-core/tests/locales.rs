//! The files of the texts are checked against `Strings` at build time: a key
//! missing, unknown or of another shape is an error that names its file and
//! key.

#[path = "../build/locales.rs"]
mod locales;

use locales::{Shape, fields, locale};

const SOURCE: &str = include_str!("../src/i18n.rs");

fn check(text: &str) -> Result<String, Vec<String>> {
    locale("fr", "FR", "Doc.", text, &fields(SOURCE))
}

fn real(tag: &str) -> String {
    std::fs::read_to_string(format!("{}/locales/{tag}.toml", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

#[test]
fn reads_the_fields_of_strings() {
    let fields = fields(SOURCE);
    assert!(fields.len() > 2900);
    assert!(fields.contains(&("menu_file".to_owned(), Shape::Text)));
    assert!(
        fields
            .iter()
            .any(|(k, s)| k == "phase_names" && *s == Shape::List(10))
    );
}

#[test]
fn every_language_has_every_key() {
    for tag in ["fr", "en", "es"] {
        let code = locale(tag, "X", "Doc.", &real(tag), &fields(SOURCE));
        assert!(code.is_ok(), "{tag}: {:?}", code.err());
    }
}

#[test]
fn a_missing_key_is_an_error_that_names_it() {
    let text = real("fr").replace("menu_edit = \"Édition\"\n", "");
    let errors = check(&text).unwrap_err();
    assert_eq!(errors, ["locales/fr.toml: the key `menu_edit` is missing"]);
}

#[test]
fn an_unknown_key_or_another_shape_is_an_error() {
    let text = real("fr").replace("menu_view = \"Affichage\"", "menu_view = [\"Affichage\"]")
        + "menu_oops = \"x\"\n";
    let errors = check(&text).unwrap_err();
    assert_eq!(
        errors,
        [
            "locales/fr.toml: `menu_view` must be a text",
            "locales/fr.toml: `menu_oops` is not a field of `Strings`",
        ]
    );
    let short = real("fr").replacen("phase_names = [\n", "phase_names = [\n    \"x\",\n", 1);
    let errors = check(&short).unwrap_err();
    assert_eq!(
        errors,
        ["locales/fr.toml: `phase_names` must be a list of 10 texts"]
    );
}

#[test]
fn a_broken_file_is_an_error() {
    let errors = check("menu_file = \"Fichier").unwrap_err();
    assert!(errors[0].starts_with("locales/fr.toml: "), "{errors:?}");
}

#[test]
fn texts_keep_their_escapes() {
    let code = check(&real("en")).unwrap();
    assert!(
        code.contains(r#"(only \\\" \\\\ \\/ \\b"#),
        "quotes and backslashes are escaped"
    );
    assert!(code.starts_with("#[doc = \"Doc.\"]\npub static FR: Strings = Strings {\n"));
}
