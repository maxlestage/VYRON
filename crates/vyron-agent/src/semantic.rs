//! The semantic search, of the agent and of the person: the code cut in
//! pieces, each turned into a vector by a model of embeddings; a question
//! finds the pieces whose vectors are nearest, even when they hold none of
//! its words.
//!
//! Optional: only with a model of embeddings chosen, since the code then
//! goes to the provider; the private files are left out, and the secrets
//! written in the others are masked. The vectors are kept in a file, by the
//! text of each piece: a piece that did not change is never sent again.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, Weak};
use vyron_ai::Provider;
use vyron_filesystem::Exclude;
use vyron_filesystem::projects::Project;
use vyron_filesystem::text::decode;
use vyron_git::online::Pointer;
use vyron_security::veil::Known;

/// The lines of a piece.
pub const PIECE_LINES: usize = 40;
/// How far the next piece starts: pieces overlap a little.
const STEP: usize = 30;
/// The most pieces of a project: past them, the rest is left out.
pub const MOST_PIECES: usize = 4000;
/// The pieces sent at once.
const BATCH: usize = 32;
/// How many batches are sent before their vectors are kept on the disk.
const SAVED_EVERY: usize = 16;
/// The most characters of a piece sent.
const PIECE_CHARS: usize = 4000;
/// The most vectors kept, before those of a code long gone are dropped.
const MOST_KEPT: usize = 3 * MOST_PIECES;

/// The file that keeps the vectors of a project, in `folder`: one for each
/// model, whose vectors say nothing to another.
pub fn file_for(folder: &Path, project: &Project, provider: &Provider) -> PathBuf {
    let model = fingerprint(&made_by(provider));
    project.file(folder, &format!("-{model:016x}.json"))
}

/// Who makes vectors: the same name elsewhere may be another model.
fn made_by(p: &Provider) -> String {
    let address = fingerprint(p.endpoint.trim().trim_end_matches('/'));
    format!("{} {} {address:016x}", p.entry.id, p.model)
}

/// The largest file read.
const MOST_BYTES: u64 = crate::tools::MAX_READ;

/// Whether a file is worth searching by meaning: code, or text, that is not
/// private.
pub fn worth(path: &str) -> bool {
    if !crate::rule::may_read(crate::is_private(path)) {
        return false;
    }
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    crate::symbols::knows(path)
        || matches!(
            ext.as_str(),
            "md" | "txt"
                | "rst"
                | "toml"
                | "yaml"
                | "yml"
                | "html"
                | "css"
                | "sql"
                | "vue"
                | "svelte"
        )
}

/// A piece of a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// The file, relative to the root, with `/`.
    pub path: String,
    /// Its first line, from 1.
    pub start: usize,
    /// Its last line.
    pub end: usize,
    /// Its text, after a line with the name of its file: its secrets
    /// masked.
    pub text: String,
}

/// The pieces of a project, or of a folder of it.
#[derive(Debug, Default)]
pub struct Gathered {
    /// The pieces, in the order of the files.
    pub pieces: Vec<Piece>,
    /// Whether some were left out, past [`MOST_PIECES`].
    pub left_out: bool,
}

/// The pieces of the files of `root` that are in `under` (a file or a
/// folder, relative to the root with `/`; empty: everywhere). `open` holds
/// the texts not saved yet, by path: they are taken as they are. The secrets
/// `known` from elsewhere are masked too.
pub fn gather(
    root: &Path,
    exclude: &Exclude,
    under: &str,
    open: &HashMap<String, String>,
    known: &Known,
    cancel: &AtomicBool,
) -> Gathered {
    let mut out = Gathered::default();
    let folder = format!("{under}/");
    for f in vyron_filesystem::project::list_files(root, exclude, cancel).0 {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let rel = f.to_string_lossy().replace('\\', "/");
        let inside = under.is_empty() || rel == under || rel.starts_with(&folder);
        if !inside || !worth(&rel) {
            continue;
        }
        if out.pieces.len() >= MOST_PIECES {
            out.left_out = true;
            break;
        }
        match open.get(&rel) {
            Some(text) => out.pieces.extend(pieces_knowing(&rel, text, known)),
            None => {
                if let Some(text) = text_of(&root.join(&f)) {
                    out.pieces.extend(pieces_knowing(&rel, &text, known));
                }
            }
        }
    }
    if out.pieces.len() > MOST_PIECES {
        out.pieces.truncate(MOST_PIECES);
        out.left_out = true;
    }
    out
}

/// The text of a file, if it is text and not too large. What stands for a
/// large file kept apart is not its text.
pub(crate) fn text_of(full: &Path) -> Option<String> {
    if std::fs::metadata(full).ok()?.len() > MOST_BYTES {
        return None;
    }
    let bytes = std::fs::read(full).ok()?;
    if Pointer::read(&bytes).is_some() {
        return None;
    }
    decode(&bytes).ok().map(|d| d.text)
}

/// The pieces of a file, in order: blank pieces are left out, and the
/// secrets masked, since the pieces go to the model.
pub fn pieces(path: &str, text: &str) -> Vec<Piece> {
    pieces_knowing(path, text, &Known::default())
}

/// The same, the secrets `known` from elsewhere masked too.
fn pieces_knowing(path: &str, text: &str, known: &Known) -> Vec<Piece> {
    let mut known = known.clone();
    let masked = known.hide(text, 0..text.len());
    // Its name goes with each piece.
    let shown = known.hide(path, 0..path.len());
    let lines: Vec<&str> = masked.lines().collect();
    let mut out = Vec::new();
    let mut start = 0;
    while start < lines.len() {
        let end = (start + PIECE_LINES).min(lines.len());
        let body = lines[start..end].join("\n");
        if !body.trim().is_empty() {
            let mut text = format!("{shown}\n{body}");
            if text.len() > PIECE_CHARS {
                let mut cut = PIECE_CHARS;
                while !text.is_char_boundary(cut) {
                    cut -= 1;
                }
                text.truncate(cut);
            }
            out.push(Piece {
                path: path.to_owned(),
                start: start + 1,
                end,
                text,
            });
        }
        if end == lines.len() {
            break;
        }
        start += STEP;
    }
    out
}

/// How near two vectors point, from -1 to 1.
pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let (mut dot, mut na, mut nb) = (0.0f32, 0.0f32, 0.0f32);
    for (x, y) in a.iter().zip(b) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na.sqrt() * nb.sqrt())
    }
}

/// A stable fingerprint of a text (FNV-1a), to know a piece again.
fn fingerprint(text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// The vectors kept, by model and text.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    /// The model that made them (`made_by`).
    model: String,
    /// The vector of each piece, by the fingerprint of its text.
    vectors: HashMap<String, Vec<f32>>,
    /// The search that used each last, by the same.
    #[serde(default)]
    used: HashMap<String, u64>,
    /// How many searches there were.
    #[serde(default)]
    searches: u64,
    /// Whether some are not in the file yet.
    #[serde(skip)]
    changed: bool,
}

impl Kept {
    /// What a file holds, if this model made it.
    fn read(file: &Path, model: &str) -> Option<Kept> {
        let kept: Kept = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        (kept.model == model).then_some(kept)
    }

    /// A search uses these.
    fn search(&mut self, keys: &[String]) {
        self.searches += 1;
        for key in keys {
            self.used.insert(key.clone(), self.searches);
        }
    }

    /// Keeps a vector that the last search asked for.
    fn insert(&mut self, key: &str, vector: Vec<f32>) {
        self.vectors.insert(key.to_owned(), vector);
        self.used.insert(key.to_owned(), self.searches);
        self.changed = true;
    }

    /// Takes what another VYRON wrote since.
    fn merge(&mut self, other: Kept) {
        for (key, vector) in other.vectors {
            self.vectors.entry(key).or_insert(vector);
        }
        for (key, n) in other.used {
            let used = self.used.entry(key).or_default();
            *used = n.max(*used);
        }
        self.searches = self.searches.max(other.searches);
    }

    /// Past `most`, drops the vectors used the longest ago: each change of
    /// the code leaves some that nothing asks any more.
    fn trim(&mut self, most: usize) {
        let extra = self.vectors.len().saturating_sub(most);
        if extra > 0 {
            let used = |k: &String| self.used.get(k).copied().unwrap_or_default();
            let mut old: Vec<(u64, String)> =
                self.vectors.keys().map(|k| (used(k), k.clone())).collect();
            old.sort_unstable();
            for (_, key) in old.iter().take(extra) {
                self.vectors.remove(key);
            }
        }
        let vectors = &self.vectors;
        self.used.retain(|k, _| vectors.contains_key(k));
    }
}

/// The vectors in use, by file and model: the agent and the search of the
/// person share them, so that none is asked twice nor lost.
type Shared = Arc<Mutex<Kept>>;
type InUse = HashMap<(PathBuf, String), Weak<Mutex<Kept>>>;
static IN_USE: LazyLock<Mutex<InUse>> = LazyLock::new(Mutex::default);

/// One file of vectors is written at a time.
static SAVING: Mutex<()> = Mutex::new(());

/// What a lock holds, even when a thread stopped while it had it.
fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The semantic search of a project.
#[derive(Debug)]
pub struct Semantic {
    provider: Provider,
    file: Option<PathBuf>,
    kept: Option<Shared>,
    /// Pieces sent to the model, since the start.
    pub sent: usize,
}

impl Semantic {
    /// A search with the model of embeddings of `provider`
    /// (`provider.model`); the vectors kept in `file`, if any.
    pub fn new(provider: Provider, file: Option<PathBuf>) -> Semantic {
        Semantic {
            provider,
            file,
            kept: None,
            sent: 0,
        }
    }

    /// Who makes the vectors.
    pub fn provider(&self) -> &Provider {
        &self.provider
    }

    /// Where the vectors are kept, if they are.
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// The vectors kept: those in use, or read the first time.
    fn kept(&mut self) -> Shared {
        if let Some(kept) = &self.kept {
            return kept.clone();
        }
        let model = made_by(&self.provider);
        let read = || {
            let kept = self.file.as_ref().and_then(|f| Kept::read(f, &model));
            Arc::new(Mutex::new(kept.unwrap_or_else(|| Kept {
                model: model.clone(),
                ..Kept::default()
            })))
        };
        let kept = match &self.file {
            None => read(),
            Some(file) => {
                let mut in_use = locked(&IN_USE);
                in_use.retain(|_, k| k.strong_count() > 0);
                let key = (file.clone(), model.clone());
                if let Some(kept) = in_use.get(&key).and_then(Weak::upgrade) {
                    kept
                } else {
                    let kept = read();
                    in_use.insert(key, Arc::downgrade(&kept));
                    kept
                }
            }
        };
        self.kept = Some(kept.clone());
        kept
    }

    /// Keeps the vectors in their file, when there are new ones: a model
    /// that never answered erases nothing.
    fn save(&self) {
        let (Some(file), Some(kept)) = (&self.file, &self.kept) else {
            return;
        };
        let _one = locked(&SAVING);
        if !locked(kept).changed {
            return;
        }
        // Another VYRON may have written some since.
        let written = Kept::read(file, &made_by(&self.provider));
        let bytes = {
            let mut kept = locked(kept);
            kept.changed = false;
            if let Some(written) = written {
                kept.merge(written);
            }
            kept.trim(MOST_KEPT);
            serde_json::to_vec(&*kept)
        };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let written = bytes
            .map_err(std::io::Error::other)
            .and_then(|b| vyron_filesystem::write_atomic(file, &b));
        if written.is_err() {
            locked(kept).changed = true;
        }
    }

    /// The pieces nearest a question, the nearest first, with how near.
    /// The pieces not yet known are sent to the model first: `sent` is told
    /// how many are, of how many.
    pub fn nearest(
        &mut self,
        question: &str,
        pieces: &[Piece],
        most: usize,
        cancel: &AtomicBool,
        sent: &mut dyn FnMut(usize, usize),
    ) -> Result<Vec<(f32, usize)>, String> {
        let kept = self.kept();
        let keys: Vec<String> = pieces
            .iter()
            .map(|p| format!("{:016x}", fingerprint(&p.text)))
            .collect();
        if cancel.load(Ordering::Relaxed) {
            return Err("Stopped.".into());
        }
        // The question goes first: its vector tells whether those kept are
        // of the same model, which may have changed behind its name.
        sent(0, 0);
        let asked = crate::door::embed(&self.provider, &[question.to_owned()])?;
        let asked = asked.into_iter().next().unwrap_or_default();
        let known = |kept: &Kept, i: usize| {
            let vector = kept.vectors.get(&keys[i]);
            vector.is_some_and(|v| v.len() == asked.len())
        };
        let missing: Vec<usize> = {
            let mut kept = locked(&kept);
            kept.search(&keys);
            let mut seen = HashSet::new();
            (0..pieces.len())
                .filter(|&i| !known(&kept, i) && seen.insert(&keys[i]))
                .collect()
        };
        for (n, batch) in missing.chunks(BATCH).enumerate() {
            sent(n * BATCH, missing.len());
            if cancel.load(Ordering::Relaxed) {
                self.save();
                return Err("Stopped.".into());
            }
            // Another search may have asked for some meanwhile.
            let batch: Vec<usize> = {
                let kept = locked(&kept);
                let new = |i: &usize| !known(&kept, *i);
                batch.iter().copied().filter(new).collect()
            };
            if batch.is_empty() {
                continue;
            }
            let texts: Vec<String> = batch.iter().map(|&i| pieces[i].text.clone()).collect();
            let vectors =
                crate::door::embed(&self.provider, &texts).inspect_err(|_| self.save())?;
            self.sent += texts.len();
            {
                let mut kept = locked(&kept);
                for (i, v) in batch.into_iter().zip(vectors) {
                    kept.insert(&keys[i], v);
                }
            }
            // A large project takes a while: what is done is not to do again.
            if n % SAVED_EVERY == SAVED_EVERY - 1 {
                self.save();
            }
        }
        if !missing.is_empty() {
            sent(missing.len(), missing.len());
            self.save();
        }
        let kept = locked(&kept);
        let mut scored: Vec<(f32, usize)> = keys
            .iter()
            .enumerate()
            .filter_map(|(i, k)| kept.vectors.get(k).map(|v| (cosine(&asked, v), i)))
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        scored.truncate(most);
        Ok(scored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_cut_in_overlapping_pieces() {
        let text: String = (1..=75).map(|i| format!("line {i}\n")).collect();
        let found = pieces("src/a.rs", &text);
        let spans: Vec<(usize, usize)> = found.iter().map(|p| (p.start, p.end)).collect();
        assert_eq!(spans, [(1, 40), (31, 70), (61, 75)]);
        assert!(found[0].text.starts_with("src/a.rs\nline 1\n"));
        assert!(pieces("empty.rs", "\n\n  \n").is_empty());
        // A huge line is cut, on a character.
        let long = pieces("x.txt", &"é".repeat(5000));
        assert!(long[0].text.len() <= PIECE_CHARS);
    }

    #[test]
    fn each_model_has_its_file_and_old_vectors_go() {
        let mut p = Provider::new(vyron_ai::find("custom"));
        p.model = "embed".into();
        let id = "0123456789abcdef0123456789abcdef";
        let shop = Project::new(id.parse().unwrap());
        let file = |p: &Provider| file_for(Path::new("data"), &shop, p);
        let here = file(&p);
        // What an older VYRON kept is taken over under this end.
        assert_eq!(
            here,
            Path::new("data").join(format!("{id}-{:016x}.json", fingerprint(&made_by(&p))))
        );
        for (endpoint, model) in [("http://b/v1", "embed"), ("http://a/v1", "other")] {
            let mut other = p.clone();
            other.endpoint = endpoint.into();
            other.model = model.into();
            assert_ne!(file(&other), here);
        }
        let mut kept = Kept::default();
        for i in 0..10 {
            kept.vectors.insert(i.to_string(), vec![1.0]);
        }
        // The whole project, then a folder: only what is over goes, the
        // oldest first.
        let all: Vec<String> = (1..10).map(|i| i.to_string()).collect();
        kept.search(&all);
        kept.search(&all[..3]);
        kept.trim(10);
        assert_eq!(kept.vectors.len(), 10);
        kept.trim(9);
        assert!(!kept.vectors.contains_key("0"));
        assert_eq!(kept.vectors.len(), 9);
        kept.trim(3);
        let mut left: Vec<_> = kept.vectors.keys().cloned().collect();
        left.sort();
        assert_eq!(left, all[..3]);
        assert_eq!(kept.used.len(), 3);
        // Those that come after a save are not the first to go.
        let new: Vec<String> = (20..23).map(|i| i.to_string()).collect();
        kept.search(&new);
        kept.trim(3);
        for key in &new {
            kept.insert(key, vec![1.0]);
            kept.trim(3);
        }
        assert!(new.iter().all(|k| kept.vectors.contains_key(k)));
    }

    #[test]
    fn vectors_that_point_the_same_way_are_near() {
        assert!((cosine(&[1.0, 0.0], &[2.0, 0.0]) - 1.0).abs() < 1e-6);
        assert!(cosine(&[1.0, 0.0], &[0.0, 1.0]).abs() < 1e-6);
        assert_eq!(cosine(&[0.0, 0.0], &[1.0, 0.0]), 0.0);
        assert_eq!(fingerprint("a"), fingerprint("a"));
        assert_ne!(fingerprint("a"), fingerprint("b"));
    }
}
