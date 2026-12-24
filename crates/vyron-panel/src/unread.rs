//! What a reading of the project did not see.
//!
//! In a large online project, some files are not on this computer. A tool that
//! says "nothing found" speaks only of those that are: its window says so, in
//! the same line for all, drawn by [`crate::modal`].

use crate::look::Palette;
use std::path::Path;
use std::sync::Arc;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_filesystem::Away;

/// The files of the project that were not there when it was read.
#[derive(Debug, Clone, Default)]
pub enum Unread {
    /// The project was not read yet.
    #[default]
    NotRead,
    /// Every file is on this computer.
    Nothing,
    /// Some are only online; which ones is not known yet.
    Unsure,
    /// These are only online: the list, and how many are under the folder
    /// read.
    Files(Arc<Away>, usize),
}

impl Unread {
    /// What a reading of `folder` leaves out, by the list of now.
    pub fn of(away: &Arc<Away>, folder: &Path) -> Unread {
        // A folder the list cannot place is not taken for a whole one.
        let count = match away.covers(folder) {
            true => away.count_under(folder),
            false => away.len(),
        };
        Unread::Files(away.clone(), count)
    }

    /// The same, for a reading of one folder only.
    pub fn under(self, folder: &Path) -> Unread {
        match self {
            Unread::Files(away, _) => Unread::of(&away, folder),
            other => other,
        }
    }

    /// Whether both leave out the same files, for the same reason.
    pub fn is(&self, other: &Unread) -> bool {
        match (self, other) {
            (Unread::NotRead, Unread::NotRead)
            | (Unread::Nothing, Unread::Nothing)
            | (Unread::Unsure, Unread::Unsure) => true,
            (Unread::Files(a, _), Unread::Files(b, _)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    /// Whether everything there is was read, as far as is known.
    pub fn is_whole(&self) -> bool {
        matches!(
            self,
            Unread::NotRead | Unread::Nothing | Unread::Files(_, 0)
        )
    }

    /// The line about it, when there is something to say.
    pub fn text(&self, t: &Strings) -> Option<String> {
        match self {
            _ if self.is_whole() => None,
            Unread::Files(_, 1) => Some(t.oa_not_searched_one.to_owned()),
            Unread::Files(_, n) => Some(fill(t.oa_not_searched, &[n])),
            _ => Some(t.oa_not_searched_some.to_owned()),
        }
    }

    /// The same, for what was read a moment ago: `now` is what a reading
    /// would leave out at this instant.
    pub fn told(&self, now: &Unread, t: &Strings) -> Option<String> {
        match self {
            // Read before the list came: nothing is downloaded without it.
            Unread::NotRead | Unread::Unsure => now.text(t),
            read if read.is(now) => read.text(t),
            _ => Some(t.oa_changed_since.to_owned()),
        }
    }
}

/// The window about to be drawn says what its reading left out, for one that
/// is not a [`crate::tool::Tool`].
pub fn say(ctx: &egui::Context, host: &dyn crate::host::Host, read: &Unread) {
    crate::modal::not_read(ctx, read.told(&host.unread(), host.strings()));
}

/// Draws the line, when there is one.
pub fn line(ui: &mut egui::Ui, text: Option<&str>, colors: &Palette) {
    let Some(text) = text else {
        return;
    };
    let text = format!("{}  {text}", crate::icons::CLOUD);
    let text = egui::RichText::new(text).size(12.0).color(colors.warning);
    ui.add(egui::Label::new(text).wrap());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::borrow::Cow;
    use std::path::PathBuf;

    #[test]
    fn the_line_says_what_was_not_read() {
        let t = vyron_core::Locale::En.strings();
        let root = std::env::temp_dir().join("shop");
        let list = |files: &[&str]| {
            let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
            Arc::new(Away::new(&root, &files, false, |s| Cow::Borrowed(s)))
        };
        let two = list(&["docs/a.md", "src/b.rs"]);
        let all = Unread::of(&two, &root);
        assert_eq!(
            all.text(t).unwrap(),
            "2 files of the project are not on this computer: they are not included here."
        );
        let one = Unread::of(&two, &root.join("docs"));
        assert_eq!(one.text(t).as_deref(), Some(t.oa_not_searched_one));
        assert_eq!(Unread::of(&two, &root.join("web")).text(t), None);
        assert_eq!(Unread::Nothing.text(t), None);
        assert_eq!(
            Unread::Unsure.text(t).as_deref(),
            Some(t.oa_not_searched_some)
        );

        // Before any reading, what it would leave out; then what it did.
        assert_eq!(Unread::NotRead.told(&all, t), all.text(t));
        assert_eq!(all.told(&Unread::of(&two, &root), t), all.text(t));
        assert_eq!(Unread::Unsure.told(&all, t), all.text(t));
        // A download later, "nothing found" is not about the files that came.
        let since = Some(t.oa_changed_since.to_owned());
        assert_eq!(
            all.told(&Unread::of(&list(&["docs/a.md"]), &root), t),
            since
        );
        assert_eq!(all.told(&Unread::Nothing, t), since);
        assert_eq!(Unread::Nothing.told(&Unread::Nothing, t), None);
    }
}
