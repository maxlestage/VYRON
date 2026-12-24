//! The files of the project that are not on this computer: in a large online
//! project, some are only online. The agent is told so of each. Taken for
//! missing, it would make them again, over what others wrote.
//!
//! So are the large files kept apart (Git LFS) that were not downloaded: the
//! small text that stands for one is not given for the file.

use super::{Workspace, show, size_of};
use std::path::{Path, PathBuf};
use vyron_filesystem::Away;
use vyron_git::online::Pointer;

/// What is said after the name of a file or a folder that is only online.
const ONLINE: &str = "(online, not downloaded)";

/// How many files are not on this computer, and what that means here.
fn files(count: usize, what: &str) -> String {
    match count {
        1 => format!("1 file of the project is not on this computer and was not {what}."),
        n => format!("{n} files of the project are not on this computer and were not {what}."),
    }
}

/// What the model is told of a file whose bytes only stand for a large one.
pub(super) fn stands_for(bytes: &[u8], rel: &str) -> Option<String> {
    let size = size_of(Pointer::read(bytes)?.size());
    Some(format!(
        "{} is a large file kept apart (Git LFS, {size}) and is not downloaded: its content is not on this computer. Ask the person to download it; do not write in its place.",
        show(rel)
    ))
}

/// One line of a listing.
struct Line {
    name: String,
    folder: bool,
    /// Its size; none when it is only online.
    size: Option<u64>,
}

impl Workspace {
    /// The list of what is only online, and how it writes a place of the
    /// project.
    fn listed(&self, full: &Path) -> Option<(&Away, PathBuf)> {
        let (away, root) = self.away.as_ref()?;
        let inside = full.strip_prefix(&self.root).ok()?;
        Some((away, root.join(inside)))
    }

    /// What the model is told of a path where nothing is on the disk, and
    /// something is online.
    pub(super) fn not_here(&self, full: &Path, rel: &str) -> Option<String> {
        let (away, place) = self.listed(full)?;
        let proposed = self.staged.as_ref().is_some_and(|s| s.contains_key(rel));
        if proposed || !away.in_the_way(&place) || full.symlink_metadata().is_ok() {
            return None;
        }
        Some(format!(
            "{} exists in the online project but is not on this computer. Ask the person to download it; do not create it.",
            show(rel)
        ))
    }

    /// Whether this folder has files of the project, here or only online.
    pub(super) fn has_folder(&self, dir: &Path) -> bool {
        let online = || {
            let listed = self.listed(dir);
            dir.symlink_metadata().is_err()
                && listed.is_some_and(|(away, place)| away.count_under(&place) > 0)
        };
        dir.is_dir() || online()
    }

    /// What was not looked at under a folder where these files are `here`,
    /// as the end of an answer.
    pub(super) fn left_out(&self, dir: &Path, here: &[PathBuf], what: &str) -> Option<String> {
        let (away, place) = self.listed(dir)?;
        let count = away.left_out(&place, &self.exclude, here).len();
        (count > 0).then(|| files(count, what))
    }

    /// The same, for the folder of a path the model wrote: `text`, and that.
    pub(super) fn with_left_out(&self, text: String, path: &str, what: &str) -> String {
        let path = if path.trim().is_empty() { "." } else { path };
        let Ok((dir, _)) = self.resolve(path) else {
            return text;
        };
        match self.left_out(&dir, &[], what) {
            Some(left) => format!("{text}\n{left}"),
            None => text,
        }
    }

    /// What the agent is told of them before it begins.
    pub(crate) fn away_told(&self) -> Option<String> {
        let (away, root) = self.away.as_ref()?;
        let files = match away.count_under(root) {
            0 => return None,
            1 => "1 file of the project is".to_owned(),
            n => format!("{n} files of the project are"),
        };
        Some(format!(
            "{files} online only, not on this computer: you cannot read them, and searches and tests leave them out. Never create a file in the place of one. If you need some, finish, and say which ones the person must download."
        ))
    }

    /// The lines of a folder, the folders first, up to `depth`.
    pub(super) fn walk(
        &self,
        dir: &Path,
        level: usize,
        depth: usize,
        out: &mut Vec<String>,
        cut: &mut bool,
    ) {
        let mut lines: Vec<Line> = Vec::new();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(kind) = e.file_type() else { continue };
            lines.push(Line {
                name: e.file_name().to_string_lossy().into_owned(),
                folder: kind.is_dir(),
                size: Some(e.metadata().map(|m| m.len()).unwrap_or(0)),
            });
        }
        if let Some((away, place)) = self.listed(dir) {
            for e in away.children(&place) {
                // Here in part, or here since the list was made.
                if dir.join(&e.name).symlink_metadata().is_err() {
                    lines.push(Line {
                        name: e.name,
                        folder: e.is_dir,
                        size: None,
                    });
                }
            }
        }
        lines.sort_by(|a, b| b.folder.cmp(&a.folder).then_with(|| a.name.cmp(&b.name)));
        for line in lines {
            if out.len() >= super::LIST_ENTRIES {
                *cut = true;
                return;
            }
            let name = &line.name;
            if self.exclude.matches(name) {
                continue;
            }
            let indent = "  ".repeat(level);
            match (line.folder, line.size) {
                (true, Some(_)) => out.push(format!("{indent}{name}/")),
                (true, None) => out.push(format!("{indent}{name}/  {ONLINE}")),
                (false, Some(size)) => out.push(format!("{indent}{name}  ({})", size_of(size))),
                (false, None) => out.push(format!("{indent}{name}  {ONLINE}")),
            }
            if line.folder && level + 1 < depth {
                self.walk(&dir.join(name), level + 1, depth, out, cut);
            }
        }
    }
}
