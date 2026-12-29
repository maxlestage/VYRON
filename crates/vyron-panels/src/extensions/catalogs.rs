//! The catalogs the person added, beside that of VYRON: where they are, what
//! they have, and what is looked for in all of them.

use vyron_extensions::address::{BadAddress, of_catalog};
use vyron_extensions::{Entry, Index};
use vyron_filesystem::project::Job;

/// The most extensions shown at once: past them, one searches.
pub const MOST_SHOWN: usize = 60;

/// From how many extensions online there is a place to search.
pub const SEARCH_FROM: usize = 8;

/// The most catalogs one has.
pub const MOST: usize = 20;

/// The catalogs added.
#[derive(Default)]
pub struct Catalogs {
    /// Them, in the order of the settings.
    pub list: Vec<Added>,
    /// The address being typed.
    pub typed: String,
    /// Why it was refused.
    pub wrong: Option<Wrong>,
    /// What is searched in the names and what they do.
    pub search: String,
}

/// A catalog added.
pub struct Added {
    /// The address of its index.
    pub url: String,
    /// It being read, beside the interface.
    pub job: Option<Job<Result<Index, String>>>,
    /// It, once read, or why it could not be.
    pub read: Option<Result<Index, String>>,
}

/// Why a catalog is not added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrong {
    /// What was typed is not an address of one.
    Address(BadAddress),
    /// It is there already.
    There,
    /// There are enough.
    Many,
}

impl Catalogs {
    /// Follows the settings: what was read of those that stay is kept.
    pub fn follow(&mut self, urls: &[String]) {
        let wanted = || urls.iter().take(MOST);
        if self.list.iter().map(|one| &one.url).eq(wanted()) {
            return;
        }
        let mut before = std::mem::take(&mut self.list);
        for url in wanted() {
            // One written by hand is held to the same rule as one typed.
            if of_catalog(url).as_ref() != Ok(url) || self.list.iter().any(|one| &one.url == url) {
                continue;
            }
            let there = before.iter().position(|one| &one.url == url);
            let one = match there {
                Some(place) => before.swap_remove(place),
                None => Added {
                    url: url.clone(),
                    job: None,
                    read: None,
                },
            };
            self.list.push(one);
        }
    }

    /// The address to add, from what was typed.
    pub fn to_add(&self, main: &str) -> Result<String, Wrong> {
        let url = of_catalog(&self.typed).map_err(Wrong::Address)?;
        if url == main || self.list.iter().any(|one| one.url == url) {
            return Err(Wrong::There);
        }
        if self.list.len() >= MOST {
            return Err(Wrong::Many);
        }
        Ok(url)
    }

    /// Those that were read.
    pub fn indexes(&self) -> impl Iterator<Item = &Index> + Clone {
        self.list
            .iter()
            .filter_map(|one| one.read.as_ref()?.as_ref().ok())
    }

    /// What was read of the one at this address.
    pub fn at(&self, url: &str) -> Option<&Index> {
        let one = self.list.iter().find(|one| one.url == url)?;
        one.read.as_ref()?.as_ref().ok()
    }

    /// Whether one is being read.
    pub fn reading(&self) -> bool {
        self.list.iter().any(|one| one.job.is_some())
    }
}

/// Whether an extension has every word of what is searched, in this language.
pub fn matches(search: &str, e: &Entry, locale: &str) -> bool {
    if search.trim().is_empty() {
        return true;
    }
    let folded = vyron_core::folded;
    let all = [
        e.name_in(locale),
        e.description_in(locale),
        &e.author,
        &e.id,
    ];
    let all = folded(&all.join("\n"));
    let words = folded(search);
    words.split_whitespace().all(|word| all.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(list: &[&str]) -> Vec<String> {
        list.iter().map(|&one| one.to_owned()).collect()
    }

    #[test]
    fn the_catalogs_follow_the_settings_and_keep_what_was_read() {
        let mut all = Catalogs::default();
        let (a, b) = (
            "https://a.example/index.json",
            "https://b.example/index.json",
        );
        all.follow(&urls(&[a, b]));
        all.list[1].read = Some(Err("no".into()));
        all.follow(&urls(&[b, "http://c.example/index.json", b, a]));
        let list: Vec<&str> = all.list.iter().map(|one| one.url.as_str()).collect();
        assert_eq!(list, [b, a]);
        assert_eq!(all.list[0].read, Some(Err("no".into())));
        all.follow(&[]);
        assert!(all.list.is_empty());
    }

    #[test]
    fn a_catalog_is_added_once_from_its_address() {
        let main = "https://vyron.example/index.json";
        let mut all = Catalogs {
            typed: "https://a.example".into(),
            ..Catalogs::default()
        };
        let a = all.to_add(main).unwrap();
        assert_eq!(a, "https://a.example/index.json");
        all.follow(&[a]);
        assert_eq!(all.to_add(main), Err(Wrong::There));
        all.typed = "https://vyron.example/".into();
        assert_eq!(all.to_add(main), Err(Wrong::There));
        all.typed = "a.example".into();
        assert_eq!(all.to_add(main), Err(Wrong::Address(BadAddress::NotHttps)));
        let many: Vec<String> = (0..MOST)
            .map(|i| format!("https://{i}.example/index.json"))
            .collect();
        all.follow(&many);
        all.typed = "https://a.example".into();
        assert_eq!(all.to_add(main), Err(Wrong::Many));
    }
}
