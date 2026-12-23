//! What is told of the copies of what the agent changes
//! ([`vyron_filesystem::copies`]).

use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_filesystem::copies::NotKept;

/// Why there is no copy, in words.
pub fn why_text(why: &NotKept, t: &Strings) -> String {
    match why {
        NotKept::TooLarge => t.fk_why_large.into(),
        NotKept::Full => t.fk_why_full.into(),
        NotKept::Changing => t.fk_why_changing.into(),
        NotKept::Unreadable(_) => t.fk_why_unreadable.into(),
        NotKept::NotAFile => t.fk_why_not_file.into(),
        NotKept::Disk(why) => fill(t.fk_why_disk, &[&t.plain(why)]),
        NotKept::Nowhere => t.fk_why_nowhere.into(),
    }
}
