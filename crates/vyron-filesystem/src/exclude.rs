//! The names hidden from the explorer: `target`, `.git`, `*.log`…

/// Names to hide. `*` stands for any text, `?` for one character.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exclude {
    patterns: Vec<Vec<char>>,
}

impl Exclude {
    /// Names to hide, from the patterns of the settings.
    pub fn new<S: AsRef<str>>(patterns: &[S]) -> Exclude {
        Exclude {
            patterns: patterns
                .iter()
                .map(|p| p.as_ref().trim())
                .filter(|p| !p.is_empty())
                .map(|p| p.chars().collect())
                .collect(),
        }
    }

    /// The patterns, as they are written.
    pub fn patterns(&self) -> impl Iterator<Item = String> {
        self.patterns.iter().map(|p| p.iter().collect())
    }

    /// Whether a name is hidden.
    pub fn matches(&self, name: &str) -> bool {
        let name: Vec<char> = name.chars().collect();
        self.patterns.iter().any(|p| glob(p, &name))
    }
}

/// Whether `name` matches `pattern`, with `*` and `?`.
fn glob(pattern: &[char], name: &[char]) -> bool {
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, n));
            p += 1;
        } else if let Some((sp, sn)) = star {
            p = sp + 1;
            n = sn + 1;
            star = Some((sp, sn + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_names_and_wildcards() {
        let e = Exclude::new(&["target", ".git", "*.log", "cache-??", "a*b*c", " "]);
        assert!(e.matches("target"));
        assert!(e.matches(".git"));
        assert!(!e.matches(".github"));
        assert!(e.matches("build.log"));
        assert!(e.matches(".log"));
        assert!(!e.matches("log"));
        assert!(e.matches("cache-01"));
        assert!(!e.matches("cache-1"));
        assert!(e.matches("abxbyc"));
        assert!(!e.matches("abxbcy"));
        assert!(!Exclude::default().matches("anything"));
    }
}
