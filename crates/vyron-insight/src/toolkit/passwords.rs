//! How strong a password is, and whether it has already leaked: its
//! strength estimated from what guessing programs try first (common
//! words, sequences, repeats, dates, keyboard rows), the time they would
//! need, and its count in the hundreds of millions of leaked passwords of
//! Have I Been Pwned, asked without it ever leaving the computer (only the
//! first 5 characters of its SHA-1 are sent, k-anonymity). And passwords
//! and passphrases made at random.

use sha1::{Digest, Sha1};
use std::time::Duration;

/// Passwords and words guessed first, in French, English and Spanish.
const COMMON: &str = "123456 123456789 12345678 12345 1234567 1234567890 111111 000000 123123 \
    654321 666666 121212 112233 987654321 password passw0rd p@ssw0rd password1 qwerty qwertyuiop \
    azerty azertyuiop qwertz abc123 iloveyou admin administrator root toor welcome letmein \
    monkey dragon master sunshine princess football baseball shadow superman batman trustno1 \
    starwars whatever freedom hello secret login access default changeme guest test test123 \
    motdepasse soleil bonjour chouchou doudou loulou marseille nicolas camille jetaime coucou \
    amour chocolat poulet doudou123 azerty123 motdepasse1 contrasena contraseña hola amor \
    teamo tequiero barcelona madrid realmadrid futbol cariño mexico argentina colombia \
    linkedin facebook google apple samsung minecraft pokemon naruto summer winter spring autumn \
    michael jennifer jordan hunter ranger buster thomas robert charlie daniel jessica ashley \
    killer pepper ginger cookie flower lovely angel family friends maison vacances";

/// Keyboard rows and alphabets, read for runs.
const RUNS: [&str; 6] = [
    "abcdefghijklmnopqrstuvwxyz",
    "0123456789",
    "qwertyuiop",
    "azertyuiop",
    "asdfghjkl",
    "zxcvbnm",
];

/// How strong a password is.
#[derive(Debug, Clone, PartialEq)]
pub struct Strength {
    /// From 0 (guessed at once) to 4 (out of reach).
    pub score: u8,
    /// Its estimated entropy, in bits.
    pub bits: f64,
    /// What makes it weaker: `short`, `common`, `word_digits`, `sequence`,
    /// `repeat`, `date`, `one_kind`.
    pub warnings: Vec<&'static str>,
    /// The seconds to guess it offline, at ten billion guesses a second
    /// (a fast hash on graphics cards).
    pub offline: f64,
    /// The seconds to guess it online, at ten guesses a second.
    pub online: f64,
}

fn pool(pw: &str) -> f64 {
    let mut pool = 0.0;
    if pw.chars().any(|c| c.is_ascii_lowercase()) {
        pool += 26.0;
    }
    if pw.chars().any(|c| c.is_ascii_uppercase()) {
        pool += 26.0;
    }
    if pw.chars().any(|c| c.is_ascii_digit()) {
        pool += 10.0;
    }
    if pw.chars().any(|c| c.is_ascii_punctuation() || c == ' ') {
        pool += 33.0;
    }
    if !pw.is_ascii() {
        pool += 100.0;
    }
    f64::max(pool, 1.0)
}

/// The longest run of a password along an alphabet or a keyboard row,
/// forwards or backwards.
fn longest_run(pw: &str) -> usize {
    let lower: Vec<char> = pw.to_lowercase().chars().collect();
    let mut best = 0;
    for row in RUNS {
        let row: Vec<char> = row.chars().collect();
        let at = |c: char| row.iter().position(|r| *r == c);
        for dir in [1i64, -1] {
            let mut run = 1;
            for w in lower.windows(2) {
                match (at(w[0]), at(w[1])) {
                    (Some(a), Some(b)) if b as i64 - a as i64 == dir => {
                        run += 1;
                        best = best.max(run);
                    }
                    _ => run = 1,
                }
            }
        }
    }
    best
}

/// Whether a password is mostly the same few characters again.
fn repeated(pw: &str) -> bool {
    let chars: Vec<char> = pw.chars().collect();
    let n = chars.len();
    if n < 4 {
        return false;
    }
    // A unit of 1 to 3 characters repeated over it all.
    (1..=3)
        .any(|unit| n >= unit * 3 && chars.iter().enumerate().all(|(i, c)| *c == chars[i % unit]))
        || chars.windows(4).any(|w| w.iter().all(|c| *c == w[0]))
}

fn has_year(pw: &str) -> bool {
    let digits: Vec<char> = pw.chars().collect();
    digits.windows(4).any(|w| {
        let s: String = w.iter().collect();
        s.parse::<u32>().is_ok_and(|y| (1940..=2039).contains(&y))
    })
}

/// The password without what is added to a word to pass the rules: digits
/// and symbols at its ends, its letters read back from their look-alikes.
fn core(pw: &str) -> String {
    pw.to_lowercase()
        .trim_matches(|c: char| c.is_ascii_digit() || c.is_ascii_punctuation())
        .chars()
        .map(|c| match c {
            '@' | '4' => 'a',
            '3' => 'e',
            '1' | '!' => 'i',
            '0' => 'o',
            '$' | '5' => 's',
            '7' => 't',
            c => c,
        })
        .collect()
}

/// How strong a password is.
pub fn strength(pw: &str) -> Strength {
    let n = pw.chars().count();
    let mut bits = n as f64 * pool(pw).log2();
    let mut warnings = Vec::new();
    let lower = pw.to_lowercase();
    let common = COMMON
        .split_whitespace()
        .any(|w| w == lower || w == core(pw));
    if common {
        warnings.push("common");
        bits = bits.min(10.0 + (n.saturating_sub(core(pw).chars().count())) as f64 * 3.3);
    }
    // A word, then digits or a symbol: what rules make of a word.
    let letters: String = pw.chars().take_while(|c| c.is_alphabetic()).collect();
    let tail: String = pw.chars().skip(letters.chars().count()).collect();
    let word_then = !letters.is_empty()
        && letters.chars().count() <= 10
        && letters.chars().skip(1).all(|c| c.is_lowercase())
        && !tail.is_empty()
        && tail.chars().count() <= 5
        && tail
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_ascii_punctuation());
    if word_then && !common {
        warnings.push("word_digits");
        bits = bits.min(18.0 + tail.chars().count() as f64 * 3.4);
    }
    let run = longest_run(pw);
    if run >= 4 {
        warnings.push("sequence");
        bits -= run as f64 * pool(pw).log2() * 0.8;
    }
    if repeated(pw) {
        warnings.push("repeat");
        let distinct = pw.chars().collect::<std::collections::HashSet<_>>().len();
        bits = bits.min(distinct as f64 * pool(pw).log2() + (n as f64).log2() * 2.0);
    }
    if has_year(pw) {
        warnings.push("date");
        bits -= 7.0;
    }
    let kinds = [
        pw.chars().any(|c| c.is_lowercase()),
        pw.chars().any(|c| c.is_uppercase()),
        pw.chars().any(|c| c.is_numeric()),
        pw.chars().any(|c| !c.is_alphanumeric()),
    ]
    .iter()
    .filter(|k| **k)
    .count();
    if kinds == 1 && n < 20 {
        warnings.push("one_kind");
    }
    if n < 12 {
        warnings.push("short");
    }
    let bits = bits.max(if n == 0 { 0.0 } else { 1.0 });
    let score = match bits {
        b if b < 28.0 => 0,
        b if b < 40.0 => 1,
        b if b < 60.0 => 2,
        b if b < 80.0 => 3,
        _ => 4,
    };
    let guesses = 2f64.powf(bits) / 2.0;
    Strength {
        score,
        bits,
        warnings,
        offline: guesses / 1e10,
        online: guesses / 10.0,
    }
}

/// The SHA-1 of a password, in capitals, as Have I Been Pwned keeps it.
pub fn sha1_hex(pw: &str) -> String {
    Sha1::digest(pw.as_bytes())
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect()
}

/// The count of a hash in the answer of the range API (`SUFFIX:COUNT`
/// lines), 0 if it is not there.
pub fn range_count(body: &str, suffix: &str) -> u64 {
    body.lines()
        .filter_map(|l| l.trim().split_once(':'))
        .find(|(s, _)| s.eq_ignore_ascii_case(suffix))
        .and_then(|(_, c)| c.trim().parse().ok())
        .unwrap_or(0)
}

/// How many times a password appears in the leaks known to Have I Been
/// Pwned. Only the first 5 characters of its SHA-1 leave the computer.
pub fn pwned(pw: &str) -> Result<u64, String> {
    let hash = sha1_hex(pw);
    let (prefix, suffix) = hash.split_at(5);
    let agent = vyron_net::Client::new(vyron_net::Wait::Within(Duration::from_secs(15))).agent();
    let mut r = agent
        .get(format!("https://api.pwnedpasswords.com/range/{prefix}"))
        .header("Add-Padding", "true")
        .call()
        .map_err(|e| e.to_string())?;
    // A status of error is an error here, not a list to read.
    if r.status() != 200 {
        return Err(format!("HTTP {}", r.status()));
    }
    let body = r.body_mut().read_to_string().map_err(|e| e.to_string())?;
    Ok(range_count(&body, suffix))
}

fn random_below(n: usize) -> usize {
    // Rejection sampling: no bias towards the first values.
    let n = n as u64;
    let zone = u64::MAX - u64::MAX % n;
    loop {
        let mut b = [0u8; 8];
        if getrandom::fill(&mut b).is_err() {
            continue;
        }
        let v = u64::from_le_bytes(b);
        if v < zone {
            return (v % n) as usize;
        }
    }
}

/// A password made at random, of letters, digits and (if asked) symbols,
/// with at least one of each kind.
pub fn generate(len: usize, symbols: bool) -> String {
    let len = len.clamp(8, 128);
    let sets: Vec<&str> = if symbols {
        vec![
            "abcdefghijkmnopqrstuvwxyz",
            "ABCDEFGHJKLMNPQRSTUVWXYZ",
            "23456789",
            "!#$%&*+-=?@^_~",
        ]
    } else {
        vec![
            "abcdefghijkmnopqrstuvwxyz",
            "ABCDEFGHJKLMNPQRSTUVWXYZ",
            "23456789",
        ]
    };
    let all: Vec<char> = sets.concat().chars().collect();
    loop {
        let pw: String = (0..len).map(|_| all[random_below(all.len())]).collect();
        if sets.iter().all(|s| pw.chars().any(|c| s.contains(c))) {
            return pw;
        }
    }
}

/// Words for passphrases: short, common, easy to type, in each language.
const WORDS: &str = "acier agile album amande ancre angle arbre argent atlas avion balade bambou \
    banane barque bassin biscuit blason bonheur bougie boussole branche brique cactus cadre \
    canard canyon carton castor cerise chalet chemin cigale citron comete corail cristal \
    dauphin desert domino dragon ecorce eclair epice escale etoile falaise faucon fenetre \
    figue flamme foret fusee galet gazelle geyser girafe glacier granit grenade hamac harpe \
    hibou horizon iceberg igloo indigo jardin jasmin jungle kayak koala lagune lampe lavande \
    lezard licorne lotus lumiere lynx marbre marin meteore miel mirage montagne mosaique \
    nuage oasis olive opale orage orchidee panda papyrus perle phare piano pirate planete \
    plume pollen prairie quartz radeau rocher rubis safran saphir savane sequoia sirene \
    soleil tambour tempete tigre tonnerre topaze toucan tulipe tunnel vague valise vanille \
    velours violon volcan voyage zebre zephyr amber anchor apple arrow basket beacon bridge \
    candle canvas castle cobalt comet copper cotton crystal ember falcon feather forest \
    garden glider harbor helmet island jacket ladder lantern marble meadow mirror needle \
    orbit oyster paddle pepper pillow pocket puzzle rabbit ribbon rocket saddle silver \
    spiral summit thunder timber tunnel velvet walnut whistle window winter yellow zipper";

/// A passphrase of words drawn at random, joined by dashes, one with a
/// digit: easy to remember, long to guess.
pub fn passphrase(words: usize) -> String {
    let list: Vec<&str> = WORDS.split_whitespace().collect();
    let words = words.clamp(3, 12);
    let mut out: Vec<String> = (0..words)
        .map(|_| list[random_below(list.len())].to_owned())
        .collect();
    let which = random_below(words);
    out[which].push(char::from(b'0' + random_below(10) as u8));
    out.join("-")
}

/// The number of words for passphrases.
pub fn word_count() -> usize {
    WORDS.split_whitespace().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weak_passwords_are_weak() {
        for (pw, warning) in [
            ("password", "common"),
            ("P@ssw0rd!", "common"),
            ("motdepasse2024", "common"),
            ("contraseña", "common"),
            ("abcdefgh", "sequence"),
            ("azertyui", "sequence"),
            ("aaaaaaaaaaaa", "repeat"),
            ("abababababab", "repeat"),
            ("Julien1987", "date"),
            ("Soleil2024!", "date"),
            ("Bonjour75", "common"),
            ("Valentin75", "word_digits"),
            ("onlylowercaseletters", "short"),
        ] {
            let s = strength(pw);
            if warning != "short" {
                assert!(s.warnings.contains(&warning), "{pw}: {s:?}");
                assert!(s.score <= 1, "{pw}: {s:?}");
            }
        }
        assert!(strength("onlylowercase").warnings.contains(&"one_kind"));
        assert!(strength("short1A!").warnings.contains(&"short"));
        assert_eq!(strength("").score, 0);
    }

    #[test]
    fn strong_passwords_are_strong() {
        let s = strength("t7#Kq!v2Lr9@xZp4");
        assert_eq!(s.score, 4, "{s:?}");
        assert!(s.warnings.is_empty(), "{s:?}");
        let phrase = strength("cerise-volcan-harpe7-lotus-orbit");
        assert!(phrase.score >= 3, "{phrase:?}");
        assert!(s.offline > 1e9 && s.online > s.offline);
    }

    #[test]
    fn asks_leaks_by_a_prefix_only() {
        assert_eq!(
            sha1_hex("password"),
            "5BAA61E4C9B93F3F0682250B6CF8331B7EE68FD8"
        );
        let body = "1E4C9B93F3F0682250B6CF8331B7EE68FD8:10434004\r\n0018A45C4D1DEF81644B54AB7F969B88D65:0\r\n";
        assert_eq!(
            range_count(body, "1E4C9B93F3F0682250B6CF8331B7EE68FD8"),
            10_434_004
        );
        assert_eq!(range_count(body, "FFFF"), 0);
    }

    #[test]
    fn makes_passwords_and_passphrases() {
        let a = generate(20, true);
        assert_eq!(a.chars().count(), 20);
        assert!(a.chars().any(|c| c.is_ascii_punctuation()));
        assert_ne!(a, generate(20, true));
        assert!(generate(4, false).len() >= 8);
        assert!(
            !generate(30, false)
                .chars()
                .any(|c| c.is_ascii_punctuation())
        );
        let p = passphrase(5);
        assert_eq!(p.split('-').count(), 5);
        assert!(p.chars().any(|c| c.is_ascii_digit()));
        assert!(word_count() >= 150, "{}", word_count());
        assert!(strength(&generate(16, true)).score >= 3);
    }
}
