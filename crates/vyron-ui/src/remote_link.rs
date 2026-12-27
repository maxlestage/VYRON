//! A link to the lines of the caret on the site of the repository
//! (GitHub, GitLab, Bitbucket, Azure DevOps, Codeberg, Gitea): copied, or
//! opened. The link names the commit, so it stays right when the file changes.

use crate::git_text;
use crate::workbench::Workbench;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_understand::changelog::Web;

/// The lines of a selection, from 1: a selection that ends at the start
/// of a line leaves that line out.
pub fn selected_lines(
    rope: &vyron_editor::Rope,
    selection: &vyron_editor::Selection,
) -> (usize, usize) {
    let r = selection.range();
    let first = rope.char_to_line(r.start);
    let mut last = rope.char_to_line(r.end);
    if last > first && rope.line_to_char(last) == r.end {
        last -= 1;
    }
    (first + 1, last + 1)
}

/// The link, and what may make it wrong.
struct Found {
    url: String,
    /// The file differs from the commit: its lines may not match.
    changed: bool,
    /// The commit is on no remote branch yet: the page may not exist.
    unpushed: bool,
}

impl Workbench {
    /// The link to the lines of the caret, or None with a message saying
    /// why there is none.
    fn line_link(&mut self) -> Option<Found> {
        let t = self.strings();
        let d = self.active_document()?;
        let (first, last) = selected_lines(d.buffer.rope(), &d.buffer.selection());
        let text = d.buffer.text();
        let encoding = d.encoding;
        let Some(path) = d.path.clone() else {
            self.say(Level::Info, t.rl_no_file.to_owned());
            return None;
        };
        // Git follows the configuration of the repository of the file, which
        // may not be the folder open.
        if !self.may_run_in(&path) {
            return None;
        }
        let repo = path
            .parent()
            .and_then(vyron_git::Repo::discover)
            .filter(|r| r.relative(&path).is_some());
        let Some(repo) = repo else {
            self.say(Level::Info, t.rl_no_repo.to_owned());
            return None;
        };
        let remote = repo.remote_url("origin").or_else(|| {
            let out = repo.output(&["remote"]).ok()?;
            let told = String::from_utf8_lossy(&out);
            repo.remote_url(vyron_git::named_remotes(&told).next()?)
        });
        let Some(web) = remote.as_deref().and_then(Web::of) else {
            self.say(Level::Info, t.rl_no_remote.to_owned());
            return None;
        };
        let head = repo
            .output(&["rev-parse", "HEAD"])
            .ok()
            .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
            .filter(|h| !h.is_empty());
        let Some(head) = head else {
            self.say(Level::Info, t.rl_no_commit.to_owned());
            return None;
        };
        let relative = repo.relative(&path)?;
        let relative = relative.to_string_lossy().replace('\\', "/");
        let head_text = git_text::of_last_commit(&repo, &path, encoding);
        let changed = head_text.as_deref() != Some(text.as_str());
        let unpushed = repo
            .output(&["branch", "-r", "--contains", "HEAD"])
            .map(|o| o.iter().all(u8::is_ascii_whitespace))
            .unwrap_or(true);
        Some(Found {
            url: web.lines(&head, &relative, first, last),
            changed,
            unpushed,
        })
    }

    /// Says what was done with the link, and what may make it wrong.
    fn say_link(&mut self, done: &str, found: &Found) {
        let t = self.strings();
        let mut text = fill(done, &[&found.url]);
        let mut level = Level::Info;
        for (yes, warning) in [
            (found.changed, t.rl_changed),
            (found.unpushed, t.rl_unpushed),
        ] {
            if yes {
                text.push('\n');
                text.push_str(warning);
                level = Level::Warn;
            }
        }
        self.say(level, text);
    }

    /// Copies the link to the lines of the caret.
    pub(crate) fn copy_line_link(&mut self) {
        let Some(found) = self.line_link() else {
            return;
        };
        if let Some(ctx) = self.repaint.get() {
            ctx.copy_text(found.url.clone());
        }
        self.editing.clipboard.push(&found.url);
        let t = self.strings();
        self.say_link(t.rl_copied, &found);
    }

    /// Opens the lines of the caret on the site of the repository.
    pub(crate) fn open_line_link(&mut self) {
        let Some(found) = self.line_link() else {
            return;
        };
        self.app.open_url = Some(found.url.clone());
        let t = self.strings();
        self.say_link(t.rl_opened, &found);
    }
}
