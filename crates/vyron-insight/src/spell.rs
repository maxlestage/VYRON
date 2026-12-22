//! Spelling in French, English and Spanish: the words of prose found in a
//! line (the text of a Markdown file, the comments and strings of code),
//! checked against Hunspell dictionaries carried in VYRON, with
//! suggestions, a dictionary of one's own, and the obvious typing mistakes
//! fixed as one types.
//!
//! The dictionaries are read once, in the background; until one is ready,
//! its language accepts every word.

use spellbook::Dictionary;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::ops::Range;
use std::sync::{Mutex, OnceLock};

/// A language of the spell checker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lang {
    /// French.
    Fr,
    /// English.
    En,
    /// Spanish.
    Es,
}

impl Lang {
    /// Every language.
    pub const ALL: [Lang; 3] = [Lang::Fr, Lang::En, Lang::Es];

    /// Its code: `fr`, `en`, `es`.
    pub fn code(self) -> &'static str {
        match self {
            Lang::Fr => "fr",
            Lang::En => "en",
            Lang::Es => "es",
        }
    }

    /// The language of a code.
    pub fn from_code(code: &str) -> Option<Lang> {
        let code = code.trim().to_ascii_lowercase();
        Lang::ALL
            .into_iter()
            .find(|l| code == l.code() || code.starts_with(&format!("{}-", l.code())))
    }

    /// Its name, in itself.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::Fr => "Français",
            Lang::En => "English",
            Lang::Es => "Español",
        }
    }

    fn files(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Lang::Fr => (
                include_bytes!("../dictionaries/fr/index.aff.gz"),
                include_bytes!("../dictionaries/fr/index.dic.gz"),
            ),
            Lang::En => (
                include_bytes!("../dictionaries/en/index.aff.gz"),
                include_bytes!("../dictionaries/en/index.dic.gz"),
            ),
            Lang::Es => (
                include_bytes!("../dictionaries/es/index.aff.gz"),
                include_bytes!("../dictionaries/es/index.dic.gz"),
            ),
        }
    }

    fn index(self) -> usize {
        match self {
            Lang::Fr => 0,
            Lang::En => 1,
            Lang::Es => 2,
        }
    }
}

fn gunzip(bytes: &[u8]) -> String {
    let mut out = String::new();
    let _ = flate2::read::GzDecoder::new(bytes).read_to_string(&mut out);
    out
}

static DICTIONARIES: [OnceLock<Option<Dictionary>>; 3] =
    [OnceLock::new(), OnceLock::new(), OnceLock::new()];
static LOADING: Mutex<[bool; 3]> = Mutex::new([false; 3]);

/// The dictionary of a language, read now if it is not yet (it takes a
/// moment: prefer [`warm`] and [`ready`] on the thread of the interface).
pub fn dictionary(lang: Lang) -> Option<&'static Dictionary> {
    DICTIONARIES[lang.index()]
        .get_or_init(|| {
            let (aff, dic) = lang.files();
            Dictionary::new(&gunzip(aff), &gunzip(dic)).ok()
        })
        .as_ref()
}

/// The dictionary of a language if it is read already.
pub fn ready(lang: Lang) -> Option<&'static Dictionary> {
    DICTIONARIES[lang.index()].get().and_then(|d| d.as_ref())
}

/// Whether a language's dictionary is read (or failed to be).
pub fn is_ready(lang: Lang) -> bool {
    DICTIONARIES[lang.index()].get().is_some()
}

/// Reads the dictionaries of these languages in the background; `done` is
/// called after each.
pub fn warm(langs: &[Lang], done: impl Fn() + Send + Clone + 'static) {
    for &lang in langs {
        {
            let mut loading = LOADING.lock().unwrap_or_else(|e| e.into_inner());
            if loading[lang.index()] || is_ready(lang) {
                continue;
            }
            loading[lang.index()] = true;
        }
        let done = done.clone();
        let _ = std::thread::Builder::new()
            .name(format!("vyron-spell-{}", lang.code()))
            .spawn(move || {
                dictionary(lang);
                done();
            });
    }
}

/// A word of prose found in a line: where it is, in characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    /// Its characters in the line.
    pub range: Range<usize>,
    /// The word.
    pub text: String,
}

fn is_apostrophe(c: char) -> bool {
    c == '\'' || c == '’'
}

/// The words of a piece of text worth checking: made of letters, with
/// apostrophes and hyphens inside; not what looks like code, a name in
/// camelCase or snake_case, an acronym, an address or a path.
pub fn words(text: &str) -> Vec<Word> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_alphabetic() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len()
            && (chars[i].is_alphabetic()
                || ((is_apostrophe(chars[i]) || chars[i] == '-')
                    && i + 1 < chars.len()
                    && chars[i + 1].is_alphabetic()))
        {
            i += 1;
        }
        let end = i;
        let before = start.checked_sub(1).map(|p| chars[p]);
        let after = chars.get(end).copied();
        let word: String = chars[start..end].iter().collect();
        let glued = |c: Option<char>| {
            c.is_some_and(|c| c.is_ascii_digit() || "_/\\@#$%&*=<>~`|^{}".contains(c))
        };
        // `a.b`, `x.com`, `f(…)` right after the name, `-flag`.
        let dotted = |at: usize, step: isize| {
            let next = at as isize + step;
            next >= 0 && (next as usize) < chars.len() && chars[next as usize].is_alphanumeric()
        };
        let in_address = (after == Some('.') && dotted(end, 1))
            || (before == Some('.') && start >= 2 && dotted(start - 1, -1))
            || (after == Some(':') && chars.get(end + 1) == Some(&'/'));
        let code_like = after == Some('(')
            || (before == Some('-') && (start < 2 || !chars[start - 2].is_alphabetic()))
            || word.chars().skip(1).any(|c| c.is_uppercase())
            || word.chars().filter(|c| c.is_alphabetic()).count() < 3;
        if !glued(before) && !glued(after) && !in_address && !code_like {
            out.push(Word {
                range: start..end,
                text: word,
            });
        }
    }
    out
}

/// The French elisions, accepted before an apostrophe.
const ELISIONS: [&str; 15] = [
    "l", "d", "j", "m", "n", "s", "t", "c", "qu", "jusqu", "lorsqu", "puisqu", "quoiqu", "presqu",
    "quelqu",
];

/// The spell checker: the languages chosen, the words one added, and what
/// was found for each word asked already.
#[derive(Debug, Default)]
pub struct Checker {
    langs: Vec<Lang>,
    personal: HashSet<String>,
    known: HashMap<String, bool>,
}

impl Checker {
    /// A checker of these languages, the first one preferred for
    /// suggestions.
    pub fn new(langs: &[Lang]) -> Checker {
        Checker {
            langs: langs.to_vec(),
            ..Checker::default()
        }
    }

    /// The languages.
    pub fn langs(&self) -> &[Lang] {
        &self.langs
    }

    /// Changes the languages.
    pub fn set_langs(&mut self, langs: &[Lang]) {
        if self.langs != langs {
            self.langs = langs.to_vec();
            self.known.clear();
        }
    }

    /// The words of one's own dictionary.
    pub fn personal(&self) -> impl Iterator<Item = &String> {
        self.personal.iter()
    }

    /// Adds a word to one's own dictionary.
    pub fn add(&mut self, word: &str) {
        self.personal.insert(word.to_lowercase());
        self.known.clear();
    }

    /// Replaces the words of one's own dictionary.
    pub fn set_personal(&mut self, words: impl IntoIterator<Item = String>) {
        self.personal = words
            .into_iter()
            .map(|w| w.trim().to_lowercase())
            .filter(|w| !w.is_empty())
            .collect();
        self.known.clear();
    }

    /// Whether every dictionary chosen is read.
    pub fn is_ready(&self) -> bool {
        self.langs.iter().all(|l| is_ready(*l))
    }

    fn accepts(dict: &Dictionary, word: &str) -> bool {
        if dict.check(word) {
            return true;
        }
        let normal = word.replace('’', "'");
        if normal != word && dict.check(&normal) {
            return true;
        }
        // `l'arbre`, `qu'elle`: the elision, then the word.
        if let Some(at) = normal.find('\'') {
            let (head, rest) = (&normal[..at], &normal[at + 1..]);
            if ELISIONS.contains(&head.to_lowercase().as_str()) && !rest.is_empty() {
                return dict.check(rest) || dict.check(&format!("{head}'{rest}"));
            }
        }
        // `bien-être` may not be listed: each part must be.
        if normal.contains('-') {
            return normal
                .split('-')
                .all(|p| p.chars().count() < 3 || dict.check(p));
        }
        false
    }

    /// Whether a word is spelled right in one of the languages (a language
    /// whose dictionary is not read yet accepts every word).
    pub fn check(&mut self, word: &str) -> bool {
        if let Some(&ok) = self.known.get(word) {
            return ok;
        }
        let lower = word.to_lowercase();
        let ok = self.personal.contains(&lower)
            || self.personal.contains(&lower.replace('’', "'"))
            || self.langs.iter().any(|l| match ready(*l) {
                None => true,
                Some(d) => Self::accepts(d, word),
            });
        if self.is_ready() {
            self.known.insert(word.to_owned(), ok);
        }
        ok
    }

    /// The words of a piece of text spelled wrong.
    pub fn mistakes(&mut self, text: &str) -> Vec<Word> {
        words(text)
            .into_iter()
            .filter(|w| !self.check(&w.text))
            .collect()
    }

    /// How many words of a text each language chosen knows.
    fn known_words(&self, text: &str) -> Vec<(Lang, usize)> {
        let found = words(text);
        self.langs
            .iter()
            .filter_map(|lang| {
                let dict = ready(*lang)?;
                let known = found.iter().filter(|w| Self::accepts(dict, &w.text));
                Some((*lang, known.count()))
            })
            .collect()
    }

    /// The language a piece of text is most likely written in, among those
    /// chosen: the one that knows the most of its words.
    pub fn guess(&self, text: &str) -> Option<Lang> {
        let mut best: Option<(Lang, usize)> = None;
        for (lang, n) in self.known_words(text) {
            if n > 0 && best.is_none_or(|(_, b)| n > b) {
                best = Some((lang, n));
            }
        }
        best.map(|(l, _)| l)
    }

    /// [`Checker::guess`], when no other language knows as many words.
    fn clear_guess(&self, text: &str) -> Option<Lang> {
        let known = self.known_words(text);
        let most = known.iter().map(|(_, n)| *n).max().filter(|n| *n > 0)?;
        let mut first = known.iter().filter(|(_, n)| *n == most);
        let lang = first.next()?.0;
        first.next().is_none().then_some(lang)
    }

    /// Whether a word is right in a language that is not chosen: « merci »
    /// among English dictionaries (only those read already are asked).
    fn right_elsewhere(&self, word: &str) -> bool {
        Lang::ALL
            .into_iter()
            .filter(|l| !self.langs.contains(l))
            .filter_map(ready)
            .any(|dict| Self::accepts(dict, word))
    }

    /// The languages, the one of the text around first.
    fn ordered(&self, context: &str) -> Vec<Lang> {
        let mut langs = self.langs.clone();
        if let Some(first) = self.guess(context) {
            langs.retain(|l| *l != first);
            langs.insert(0, first);
        }
        langs
    }

    /// What the word may have meant, the preferred language first.
    pub fn suggest(&self, word: &str) -> Vec<String> {
        self.suggest_in(word, "")
    }

    /// What the word may have meant, the language of the text around it
    /// first.
    pub fn suggest_in(&self, word: &str, context: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for lang in &self.ordered(context) {
            let Some(dict) = ready(*lang) else { continue };
            let mut found = Vec::new();
            dict.suggest(word, &mut found);
            for s in found {
                if !out.contains(&s) && s != word {
                    out.push(s);
                }
            }
            if out.len() >= 8 {
                break;
            }
        }
        out.truncate(8);
        out
    }

    /// The fix of an obvious mistake, as one types: an unknown word of at
    /// least four letters whose first suggestion is one letter away
    /// (one added, missing, changed, or two swapped), in the same case.
    ///
    /// The language of the text around (`context`) alone is asked when it
    /// is clear, or else each one in turn. A word that is right in a
    /// language not chosen is not a mistake.
    pub fn autocorrection(&mut self, word: &str, context: &str) -> Option<String> {
        if word.chars().count() < 4 || self.check(word) || self.right_elsewhere(word) {
            return None;
        }
        let lower = word.to_lowercase();
        let langs = match self.clear_guess(context) {
            Some(lang) => vec![lang],
            None => self.ordered(context),
        };
        for lang in langs {
            let Some(dict) = ready(lang) else { continue };
            let mut found = Vec::new();
            dict.suggest(word, &mut found);
            let close = found.into_iter().take(3).find(|s| {
                !s.contains(' ')
                    && (word.contains('-') || !s.contains('-'))
                    && distance(&lower, &s.to_lowercase()) == 1
            });
            if let Some(s) = close {
                return Some(same_case(word, &s));
            }
        }
        None
    }
}

/// The Damerau–Levenshtein distance of two words (two letters swapped
/// count as one change).
pub fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (n, m) = (a.len(), b.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[n][m]
}

/// A suggestion written in the case of the word it replaces.
pub fn same_case(word: &str, suggestion: &str) -> String {
    let letters: Vec<char> = word.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() > 1 && letters.iter().all(|c| c.is_uppercase()) {
        return suggestion.to_uppercase();
    }
    if word.chars().next().is_some_and(char::is_uppercase) {
        let mut c = suggestion.chars();
        return c
            .next()
            .map(|f| f.to_uppercase().chain(c).collect())
            .unwrap_or_default();
    }
    suggestion.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Checker {
        for l in Lang::ALL {
            assert!(dictionary(l).is_some(), "{l:?} reads");
        }
        Checker::new(&Lang::ALL)
    }

    #[test]
    fn finds_the_words_of_prose_and_leaves_code_alone() {
        let found: Vec<String> = words("Read the file_name in `config.toml`, see https://example.com and getValue() — l’arbre, c'est bien-être; HTTP x2 -v")
            .into_iter()
            .map(|w| w.text)
            .collect();
        assert_eq!(
            found,
            ["Read", "the", "see", "and", "l’arbre", "c'est", "bien-être"]
        );
        let w = &words("  héllo wörld")[1];
        assert_eq!(w.range, 8..13);
    }

    #[test]
    fn checks_three_languages() {
        let mut c = all();
        for good in [
            "receive",
            "Tomorrow",
            "aujourd'hui",
            "l'arbre",
            "qu’elle",
            "être",
            "mañana",
            "corazón",
            "acción",
            "élèves",
        ] {
            assert!(c.check(good), "{good}");
        }
        for bad in [
            "recieve",
            "tommorow",
            "aujourdhui",
            "corazon",
            "developpement",
        ] {
            assert!(!c.check(bad), "{bad}");
        }
        let mistakes: Vec<String> = c
            .mistakes("Je n'ai pas recu le mesage, the teh dog")
            .into_iter()
            .map(|w| w.text)
            .collect();
        assert_eq!(mistakes, ["recu", "mesage", "teh"]);
    }

    #[test]
    fn suggests_and_fixes_obvious_mistakes() {
        let mut c = all();
        assert!(c.suggest("recieve").contains(&"receive".to_owned()));
        assert_eq!(c.autocorrection("recieve", "").as_deref(), Some("receive"));
        assert_eq!(c.autocorrection("Recieve", "").as_deref(), Some("Receive"));
        assert_eq!(c.autocorrection("RECIEVE", "").as_deref(), Some("RECEIVE"));
        assert_eq!(c.autocorrection("receive", ""), None, "a right word stays");
        assert_eq!(c.autocorrection("teh", ""), None, "too short to be sure");
        assert_eq!(c.autocorrection("xqzwvkt", ""), None, "nothing close");
        let mut fr = Checker::new(&[Lang::Fr]);
        assert!(fr.suggest("mesage").contains(&"message".to_owned()));
        assert_eq!(fr.autocorrection("bonjuor", "").as_deref(), Some("bonjour"));
        // The language of the sentence decides.
        assert_eq!(
            c.guess("Je suis allé à la maison avec mes amis"),
            Some(Lang::Fr)
        );
        assert_eq!(c.guess("I went home with my friends"), Some(Lang::En));
        assert_eq!(c.guess("Fui a la casa con mis amigos"), Some(Lang::Es));
        assert_eq!(
            c.autocorrection("maisno", "Je rentre à la").as_deref(),
            Some("maison")
        );
        // A word of another language is not a typo of this one: « merci »
        // became « mercy », « maison » « mason ».
        let mut en = Checker::new(&[Lang::En]);
        for word in [
            "pomme", "chaque", "quand", "maison", "Merci", "livre", "quelle", "manzana", "donde",
        ] {
            assert_eq!(en.autocorrection(word, ""), None, "{word}");
        }
        assert_eq!(en.autocorrection("becuase", "").as_deref(), Some("because"));
        // A French sentence takes no English word.
        let mut both = Checker::new(&[Lang::Fr, Lang::En]);
        assert_eq!(
            both.autocorrection("becuase", "Je suis rentré à la maison"),
            None
        );
        assert_eq!(
            both.autocorrection("becuase", "I went home").as_deref(),
            Some("because")
        );
        let es = Checker::new(&[Lang::Es]);
        assert!(es.suggest("cancion").contains(&"canción".to_owned()));
    }

    #[test]
    fn keeps_the_words_one_adds() {
        let mut c = all();
        assert!(!c.check("Vyronique"));
        c.add("Vyronique");
        assert!(c.check("vyronique") && c.check("Vyronique"));
        c.set_personal(["  Kubeflow ".to_owned()]);
        assert!(c.check("kubeflow") && !c.check("Vyronique"));
    }

    #[test]
    fn measures_distances() {
        assert_eq!(distance("recieve", "receive"), 1);
        assert_eq!(distance("teh", "the"), 1);
        assert_eq!(distance("chat", "chats"), 1);
        assert_eq!(distance("abc", "xyz"), 3);
        assert_eq!(same_case("Teh", "the"), "The");
    }
}
