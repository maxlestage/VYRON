//! The files of the texts are checked against `Strings` at build time: a key
//! missing, unknown or of another shape is an error that names its file and
//! key.

#[path = "../build/locales.rs"]
mod locales;
#[allow(dead_code)]
mod reading;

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

#[test]
fn a_word_has_its_forms_after_a_count() {
    let with = |tag: &str, text: &str| {
        let name = "menu_edit = \"";
        let real = real(tag);
        let at = real.find(name).unwrap() + name.len();
        let end = at + real[at..].find('"').unwrap();
        let text = format!("{}{text}{}", &real[..at], &real[end..]);
        locale(tag, "X", "Doc.", &text, &fields(SOURCE))
    };
    // French says nothing as it says one.
    let french = with("fr", "{} fichier{|s} {est|sont} là").unwrap();
    assert!(french.contains("menu_edit: \"{} fichier{||s} {est|est|sont} là\""));
    let english = with("en", "{} file{|s} {is|are} here").unwrap();
    assert!(english.contains("menu_edit: \"{} file{|s} {is|are} here\""));
    // What is no form of a word stays as it is.
    let braces = with("en", "{ \\\"a\\\" : 1 | 2 } a{2,3}").unwrap();
    assert!(braces.contains(r#"{ \"a\" : 1 | 2 } a{2,3}"#));
    assert_eq!(
        with("en", "file{|s} {}").unwrap_err(),
        ["locales/en.toml: `menu_edit`: `{|s}` comes before any count"]
    );
    assert_eq!(
        with("en", "{} {a|b|c|d}").unwrap_err(),
        ["locales/en.toml: `menu_edit`: `{a|b|c|d}` has too many forms"]
    );
}

/// The texts whose word after a hole is no word that is counted, or that
/// have another text for one.
const NOT_COUNTED: [&str; 22] = [
    "aj_missing_lines",
    "bm_found",
    "br_delete_lone_many",
    "br_merged_many",
    "cp_press_run",
    "db_ai_explain_system",
    "db_ai_plan_system",
    "ext_back_many",
    "ext_badge_many",
    "ext_newer_many",
    "oa_card",
    "oa_not_searched",
    "ol_unpublished",
    "ph_worse_said",
    "rw_a_lfs",
    "ss_back_files",
    "ss_forget_waits",
    "ss_kept",
    "ss_lost_files",
    "ss_sending",
    "wf_t_files",
    "xa_version",
];

/// The first word of a text and, when it has forms, its whole for several.
fn first_word(text: &str) -> (String, bool) {
    let mut word = String::new();
    let mut has_forms = false;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '{' {
            let Some((inside, after)) = rest[1..].split_once('}') else {
                break;
            };
            let Some((_, several)) = inside.rsplit_once('|') else {
                break;
            };
            word.push_str(several);
            has_forms = true;
            rest = after;
        } else if c.is_alphabetic() {
            word.push(c);
            rest = &rest[c.len_utf8()..];
        } else {
            break;
        }
    }
    (word, has_forms)
}

#[test]
fn a_word_counted_somewhere_has_its_forms_everywhere() {
    for tag in ["fr", "en", "es"] {
        let table: toml::Table = real(tag).parse().unwrap();
        let mut texts: Vec<(&str, &str)> = Vec::new();
        for (key, value) in &table {
            match value {
                toml::Value::Array(all) => {
                    texts.extend(all.iter().filter_map(|v| Some((key.as_str(), v.as_str()?))));
                }
                one => texts.extend(one.as_str().map(|text| (key.as_str(), text))),
            }
        }
        let after_a_hole = || {
            texts.iter().flat_map(|(key, text)| {
                (text.split("{} ").skip(1)).map(move |after| (*key, first_word(after)))
            })
        };
        let counted: std::collections::HashSet<String> = after_a_hole()
            .filter(|(_, (_, has_forms))| *has_forms)
            .map(|(_, (word, _))| word)
            .collect();
        assert!(counted.len() > 50, "{tag}: {}", counted.len());
        let plain: Vec<_> = after_a_hole()
            .filter(|(key, (word, has_forms))| {
                !has_forms && counted.contains(word) && !NOT_COUNTED.contains(key)
            })
            .map(|(key, (word, _))| format!("{key}: {word}"))
            .collect();
        assert!(plain.is_empty(), "{tag}: write their forms: {plain:#?}");
    }
}

/// The words written in English in what the Output panel shows on a normal
/// day: the text of `tracing::info!`, without its values and its target.
fn told_in_english(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    let source = source.split("\n#[cfg(test)]\nmod ").next().unwrap();
    for told in source.split("tracing::info!(").skip(1) {
        let told = told.trim_start();
        let told = match told.strip_prefix("target:") {
            Some(rest) => rest
                .split_once(',')
                .map_or("", |(_, rest)| rest)
                .trim_start(),
            None => told,
        };
        let text = told.strip_prefix('"').and_then(|t| t.split('"').next());
        let mut depth = 0;
        let said: String = (text.unwrap_or_default().chars())
            .filter(|c| {
                depth += i32::from(*c == '{');
                let kept = depth == 0;
                depth -= i32::from(*c == '}');
                kept
            })
            .collect();
        // The name of a program before what it says is no sentence.
        if said.split_whitespace().filter(|w| w.len() > 1).count() > 1 {
            found.push(text.unwrap_or_default().to_owned());
        }
    }
    found
}

/// What happens every day is told in the language of the interface; the
/// details for developers go to the file of the log, with `debug!`.
#[test]
fn the_output_panel_speaks_the_language_of_the_interface() {
    let english: Vec<String> = (reading::sources().iter())
        // A server and a worker have no interface: what they say is for the
        // one who runs them.
        .filter(|(file, _)| {
            !file.starts_with("vyron-server/") && !file.starts_with("vyron-worker/")
        })
        .flat_map(|(file, source)| {
            let told = told_in_english(source);
            told.into_iter().map(move |text| format!("{file}: {text}"))
        })
        .collect();
    assert!(english.is_empty(), "{english:#?}");
    for (source, count) in [
        ("tracing::info!(\"opening the folder {}\", folder);", 1),
        (
            "tracing::info!(target: \"updates\", \"VYRON is up to date\");",
            1,
        ),
        (
            "tracing::info!(\"{}\", fill(t.log_opening, &[&folder]));",
            0,
        ),
        ("tracing::info!(\"neovim: {}\", program);", 0),
        ("tracing::debug!(\"opening the folder\");", 0),
    ] {
        assert_eq!(told_in_english(source).len(), count, "{source}");
    }
}
