//! Text statistics: words, lines, characters and reading time.

use vyron_extension::{Context, Reply};

/// What a text is made of.
#[derive(Debug, PartialEq, Eq)]
pub struct Stats {
    /// Its words.
    pub words: usize,
    /// Its lines.
    pub lines: usize,
    /// Its characters.
    pub chars: usize,
    /// Its characters that are not blank.
    pub visible: usize,
    /// The minutes it takes to read, at 230 words a minute, at least 1.
    pub minutes: usize,
}

/// Counts a text.
pub fn count(text: &str) -> Stats {
    let words = text.split_whitespace().count();
    Stats {
        words,
        lines: if text.is_empty() {
            0
        } else {
            text.lines().count()
        },
        chars: text.chars().count(),
        visible: text.chars().filter(|c| !c.is_whitespace()).count(),
        minutes: words.div_ceil(230).max(1),
    }
}

/// The counts, in a language of the interface.
pub fn message(stats: &Stats, locale: &str) -> String {
    let Stats {
        words,
        lines,
        chars,
        visible,
        minutes,
    } = stats;
    match locale {
        "fr" => format!(
            "{words} mots · {lines} lignes · {chars} caractères ({visible} hors espaces) · {minutes} min de lecture"
        ),
        "es" => format!(
            "{words} palabras · {lines} líneas · {chars} caracteres ({visible} sin espacios) · {minutes} min de lectura"
        ),
        _ => format!(
            "{words} words · {lines} lines · {chars} characters ({visible} not blank) · {minutes} min to read"
        ),
    }
}

fn run(cx: Context) -> Reply {
    Reply::notify(message(&count(cx.selection_or_text()), &cx.locale))
}

vyron_extension::extension!(run);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_a_text() {
        let stats = count("Bonjour le monde\nÉté  2026\n");
        assert_eq!(
            stats,
            Stats {
                words: 5,
                lines: 2,
                chars: 27,
                visible: 21,
                minutes: 1
            }
        );
        assert!(message(&stats, "fr").starts_with("5 mots · 2 lignes · 27 caractères"));
        assert_eq!(count("").lines, 0);
        assert_eq!(count(&"mot ".repeat(500)).minutes, 3);
    }
}
