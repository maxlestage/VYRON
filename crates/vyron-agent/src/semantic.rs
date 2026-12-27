//! The semantic search, of the agent and of the person: the code cut in
//! pieces, each turned into a vector by a model of embeddings; a question
//! finds the pieces whose vectors are nearest, even when they hold none of
//! its words.
//!
//! Optional: only with a model of embeddings chosen, since the code then
//! goes to the provider; the private files are left out, and the secrets
//! written in the others are masked. The vectors are kept in a file, by the
//! text of each piece: a piece that did not change is never sent again.

use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, Weak};
use vyron_ai::Provider;
use vyron_filesystem::Exclude;
use vyron_filesystem::project::{list_files, several};
use vyron_filesystem::projects::Project;
use vyron_filesystem::text::decode;
use vyron_git::online::Pointer;
use vyron_security::veil::Known;

/// The lines of a piece.
pub const PIECE_LINES: usize = 40;
/// How far the next piece starts: pieces overlap a little.
const STEP: usize = 30;
/// The most pieces of a project, about three million lines: past them, the
/// rest is left out.
pub const MOST_PIECES: usize = 100_000;
/// How many files are read before their pieces are counted.
const AT_ONCE: usize = 512;
/// The pieces sent at once.
const BATCH: usize = 32;
/// How many vectors come at least before they are kept on the disk, and how
/// many of those already there, one part of this many: a file that grows is
/// written again less often.
const SAVED_EVERY: usize = 512;
const SAVED_PART: usize = 4;
/// The most characters of a piece sent.
const PIECE_CHARS: usize = 4000;
/// The most vectors kept, before those of a code long gone are dropped.
const MOST_KEPT: usize = MOST_PIECES + MOST_PIECES / 2;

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
    let asked = |f: PathBuf| {
        let rel = f.to_string_lossy().replace('\\', "/");
        let inside = under.is_empty() || rel == under || rel.starts_with(&folder);
        (inside && worth(&rel)).then_some((f, rel))
    };
    let files = list_files(root, exclude, cancel).0;
    let files: Vec<(PathBuf, String)> = files.into_iter().filter_map(asked).collect();
    for some in files.chunks(AT_ONCE) {
        if out.pieces.len() >= MOST_PIECES {
            out.left_out = true;
            break;
        }
        let found = several(some, cancel, |(f, rel)| match open.get(rel) {
            Some(text) => Some(pieces_knowing(rel, text, known)),
            None => Some(pieces_knowing(rel, &text_of(&root.join(f))?, known)),
        });
        out.pieces.extend(found.into_iter().flatten());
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

/// Where a vector points, each of its numbers on one byte: how long it is
/// says nothing, and so many are kept.
#[derive(Debug, Clone, PartialEq)]
struct Way(Box<[i8]>);

impl Way {
    fn of(vector: &[f32]) -> Way {
        let most = vector.iter().fold(0.0f32, |most, x| most.max(x.abs()));
        let scale = if most > 0.0 && most.is_finite() {
            127.0 / most
        } else {
            0.0
        };
        // No number of a vector is over its largest.
        #[allow(clippy::cast_possible_truncation)]
        Way(vector.iter().map(|x| (x * scale).round() as i8).collect())
    }

    /// How near another it points, from -1 to 1.
    fn near(&self, other: &Way) -> f32 {
        let (mut dot, mut na, mut nb) = (0i64, 0i64, 0i64);
        // In parts whose sums are never too large.
        for (a, b) in self.0.chunks(1024).zip(other.0.chunks(1024)) {
            let (mut d, mut x, mut y) = (0i32, 0i32, 0i32);
            for (a, b) in a.iter().zip(b) {
                let (a, b) = (i32::from(*a), i32::from(*b));
                d += a * b;
                x += a * a;
                y += b * b;
            }
            dot += i64::from(d);
            na += i64::from(x);
            nb += i64::from(y);
        }
        if na == 0 || nb == 0 {
            return 0.0;
        }
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let near = dot as f64 / ((na as f64).sqrt() * (nb as f64).sqrt());
        near as f32
    }
}

/// A stable fingerprint of a text (FNV-1a), to know a piece again.
fn fingerprint(text: &str) -> u64 {
    sum(text.as_bytes())
}

/// The same, of any bytes.
fn sum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// What a file of vectors starts with.
const HEAD: &[u8] = b"vyron-vectors 2\n";

/// A vector kept.
#[derive(Debug, Clone, PartialEq)]
struct One {
    way: Way,
    /// The search that used it last.
    used: u64,
}

/// The vectors kept, by model and text.
#[derive(Debug, Default)]
struct Kept {
    /// The model that made them (`made_by`).
    model: String,
    /// The vector of each piece, by the fingerprint of its text.
    vectors: HashMap<u64, One>,
    /// How many searches there were.
    searches: u64,
    /// How many are not in the file yet.
    new: usize,
}

/// The same, as an older VYRON wrote it.
#[derive(Deserialize)]
struct Older {
    model: String,
    vectors: HashMap<String, Vec<f32>>,
    #[serde(default)]
    used: HashMap<String, u64>,
    #[serde(default)]
    searches: u64,
}

impl Older {
    fn kept(self) -> Kept {
        let one = |(key, vector): (String, Vec<f32>)| {
            let used = self.used.get(&key).copied().unwrap_or_default();
            let way = Way::of(&vector);
            Some((u64::from_str_radix(&key, 16).ok()?, One { way, used }))
        };
        Kept {
            model: self.model,
            vectors: self.vectors.into_iter().filter_map(one).collect(),
            searches: self.searches,
            new: 0,
        }
    }
}

impl Kept {
    /// What a file holds, if this model made it. One that is damaged holds
    /// nothing: its vectors are asked for again.
    fn read(file: &Path, model: &str) -> Option<Kept> {
        let bytes = std::fs::read(file).ok()?;
        let kept = if bytes.starts_with(b"{") {
            serde_json::from_slice::<Older>(&bytes).ok()?.kept()
        } else {
            Kept::parsed(&bytes)?
        };
        (kept.model == model).then_some(kept)
    }

    /// The bytes of a file: its head, the model, the searches and how many
    /// vectors, each with its key, the search that used it last and its
    /// numbers, then the sum of all that.
    fn bytes(&self) -> Vec<u8> {
        let number = |out: &mut Vec<u8>, n: usize| {
            out.extend(u64::try_from(n).unwrap_or(u64::MAX).to_le_bytes());
        };
        let mut out = HEAD.to_vec();
        number(&mut out, self.model.len());
        out.extend(self.model.as_bytes());
        out.extend(self.searches.to_le_bytes());
        number(&mut out, self.vectors.len());
        for (key, one) in &self.vectors {
            out.extend(key.to_le_bytes());
            out.extend(one.used.to_le_bytes());
            number(&mut out, one.way.0.len());
            out.extend(one.way.0.iter().map(|x| x.to_le_bytes()[0]));
        }
        let sum = sum(&out);
        out.extend(sum.to_le_bytes());
        out
    }

    fn parsed(bytes: &[u8]) -> Option<Kept> {
        let (all, last) = bytes.split_last_chunk::<8>()?;
        if sum(all) != u64::from_le_bytes(*last) {
            return None;
        }
        let mut rest = all.strip_prefix(HEAD)?;
        let model = {
            let len = usize::try_from(number(&mut rest)?).ok()?;
            let (model, after) = rest.split_at_checked(len)?;
            rest = after;
            String::from_utf8(model.to_vec()).ok()?
        };
        let searches = number(&mut rest)?;
        let mut vectors = HashMap::new();
        for _ in 0..number(&mut rest)? {
            let (key, used) = (number(&mut rest)?, number(&mut rest)?);
            let len = usize::try_from(number(&mut rest)?).ok()?;
            let (way, after) = rest.split_at_checked(len)?;
            rest = after;
            let way = Way(way.iter().map(|x| i8::from_le_bytes([*x])).collect());
            vectors.insert(key, One { way, used });
        }
        Some(Kept {
            model,
            vectors,
            searches,
            new: 0,
        })
    }

    /// A search uses these.
    fn search(&mut self, keys: &[u64]) {
        self.searches += 1;
        for key in keys {
            if let Some(one) = self.vectors.get_mut(key) {
                one.used = self.searches;
            }
        }
    }

    /// Keeps a vector that the last search asked for.
    fn insert(&mut self, key: u64, vector: &[f32]) {
        let (way, used) = (Way::of(vector), self.searches);
        self.vectors.insert(key, One { way, used });
        self.new += 1;
    }

    /// Takes what another VYRON wrote since.
    fn merge(&mut self, other: Kept) {
        for (key, one) in other.vectors {
            let here = self.vectors.entry(key).or_insert_with(|| one.clone());
            here.used = here.used.max(one.used);
        }
        self.searches = self.searches.max(other.searches);
    }

    /// Past `most`, drops the vectors used the longest ago: each change of
    /// the code leaves some that nothing asks any more.
    fn trim(&mut self, most: usize) {
        let extra = self.vectors.len().saturating_sub(most);
        if extra > 0 {
            let mut old: Vec<(u64, u64)> =
                self.vectors.iter().map(|(k, one)| (one.used, *k)).collect();
            old.sort_unstable();
            for (_, key) in old.iter().take(extra) {
                self.vectors.remove(key);
            }
        }
    }
}

/// The next number of a file of vectors.
fn number(rest: &mut &[u8]) -> Option<u64> {
    let (n, after) = rest.split_first_chunk::<8>()?;
    *rest = after;
    Some(u64::from_le_bytes(*n))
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
    /// The most pieces sent for a question: all those not known yet, without
    /// it.
    pub most_sent: Option<usize>,
    /// Pieces that the last question left out: not known, and not sent.
    pub unread: usize,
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
            most_sent: None,
            unread: 0,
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
        if locked(kept).new == 0 {
            return;
        }
        // Another VYRON may have written some since.
        let written = Kept::read(file, &made_by(&self.provider));
        let bytes = {
            let mut kept = locked(kept);
            kept.new = 0;
            if let Some(written) = written {
                kept.merge(written);
            }
            kept.trim(MOST_KEPT);
            kept.bytes()
        };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if vyron_filesystem::write_atomic(file, &bytes).is_err() {
            locked(kept).new += 1;
        }
    }

    /// The pieces nearest a question, the nearest first, with how near.
    /// The pieces not yet known are sent to the model first: `sent` is told
    /// how many are, of how many. Past [`Semantic::most_sent`], the others
    /// are left out, and counted in [`Semantic::unread`].
    pub fn nearest(
        &mut self,
        question: &str,
        pieces: &[Piece],
        most: usize,
        cancel: &AtomicBool,
        sent: &mut dyn FnMut(usize, usize),
    ) -> Result<Vec<(f32, usize)>, String> {
        let kept = self.kept();
        let keys: Vec<u64> = pieces.iter().map(|p| fingerprint(&p.text)).collect();
        if cancel.load(Ordering::Relaxed) {
            return Err("Stopped.".into());
        }
        // The question goes first: its vector tells whether those kept are
        // of the same model, which may have changed behind its name.
        sent(0, 0);
        let asked = crate::door::embed(&self.provider, &[question.to_owned()])?;
        let asked = Way::of(&asked.into_iter().next().unwrap_or_default());
        let known = |kept: &Kept, i: usize| {
            let vector = kept.vectors.get(&keys[i]);
            vector.is_some_and(|v| v.way.0.len() == asked.0.len())
        };
        let mut missing: Vec<usize> = {
            let mut kept = locked(&kept);
            kept.search(&keys);
            let mut seen = HashSet::new();
            (0..pieces.len())
                .filter(|&i| !known(&kept, i) && seen.insert(keys[i]))
                .collect()
        };
        let most_sent = self.most_sent.unwrap_or(usize::MAX);
        self.unread = missing.len().saturating_sub(most_sent);
        missing.truncate(most_sent);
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
            // A large project takes a while: what is done is not to do again.
            let enough = {
                let mut kept = locked(&kept);
                for (i, v) in batch.into_iter().zip(vectors) {
                    kept.insert(keys[i], &v);
                }
                kept.new >= SAVED_EVERY.max(kept.vectors.len() / SAVED_PART)
            };
            if enough {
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
            .filter_map(|(i, k)| kept.vectors.get(k).map(|v| (asked.near(&v.way), i)))
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        scored.truncate(most);
        Ok(scored)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Changes a file of vectors, as another VYRON does.
    fn change(file: &Path, provider: &Provider, how: impl FnOnce(&mut Kept)) {
        let mut kept = Kept::read(file, &made_by(provider)).unwrap();
        how(&mut kept);
        std::fs::write(file, kept.bytes()).unwrap();
    }

    /// One more vector is in the file.
    pub(crate) fn write_too(file: &Path, provider: &Provider, key: u64) {
        change(file, provider, |kept| kept.insert(key, &[1.0, 0.0, 0.1]));
    }

    /// Whether the file has this one.
    pub(crate) fn holds(file: &Path, provider: &Provider, key: u64) -> bool {
        let kept = Kept::read(file, &made_by(provider)).unwrap();
        kept.vectors.contains_key(&key)
    }

    /// The vectors of the file lose a number.
    pub(crate) fn shorten(file: &Path, provider: &Provider) {
        change(file, provider, |kept| {
            for one in kept.vectors.values_mut() {
                one.way = Way(one.way.0[1..].into());
            }
        });
    }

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
            kept.insert(i, &[1.0]);
        }
        // The whole project, then a folder: only what is over goes, the
        // oldest first.
        let all: Vec<u64> = (1..10).collect();
        kept.search(&all);
        kept.search(&all[..3]);
        kept.trim(10);
        assert_eq!(kept.vectors.len(), 10);
        kept.trim(9);
        assert!(!kept.vectors.contains_key(&0));
        assert_eq!(kept.vectors.len(), 9);
        kept.trim(3);
        let mut left: Vec<u64> = kept.vectors.keys().copied().collect();
        left.sort_unstable();
        assert_eq!(left, all[..3]);
        // Those that come after a save are not the first to go.
        let new: Vec<u64> = (20..23).collect();
        kept.search(&new);
        kept.trim(3);
        for key in &new {
            kept.insert(*key, &[1.0]);
            kept.trim(3);
        }
        assert!(new.iter().all(|k| kept.vectors.contains_key(k)));
    }

    #[test]
    fn vectors_are_read_as_they_were_written_and_a_damaged_file_holds_none() {
        let dir = std::env::temp_dir().join(format!("vyron-vectors-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("kept.json");
        let mut kept = Kept {
            model: "custom embed é".into(),
            ..Kept::default()
        };
        kept.search(&[]);
        kept.insert(1, &[0.5, -0.25, 0.0]);
        kept.search(&[]);
        kept.insert(u64::MAX, &[]);
        let bytes = kept.bytes();
        std::fs::write(&file, &bytes).unwrap();
        let read = |model: &str| Kept::read(&file, model);
        let back = read("custom embed é").unwrap();
        assert_eq!(back.vectors, kept.vectors);
        assert_eq!((back.searches, back.new), (2, 0));
        assert!(read("another").is_none());
        // Cut short, or a single byte changed.
        for at in 0..bytes.len() {
            std::fs::write(&file, &bytes[..at]).unwrap();
            assert!(read("custom embed é").is_none(), "{at}");
            let mut wrong = bytes.clone();
            wrong[at] ^= 1;
            std::fs::write(&file, &wrong).unwrap();
            assert!(read("custom embed é").is_none(), "{at}");
        }
        // What an older VYRON wrote is taken over.
        let older = r#"{"model":"custom embed é","vectors":{"000000000000000a":[0.5,-0.25,0.0],"?":[1.0]},"used":{"000000000000000a":4},"searches":7}"#;
        std::fs::write(&file, older).unwrap();
        let back = read("custom embed é").unwrap();
        let way = Way::of(&[0.5, -0.25, 0.0]);
        assert_eq!(back.vectors, HashMap::from([(10, One { way, used: 4 })]));
        assert_eq!(back.searches, 7);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn vectors_that_point_the_same_way_are_near() {
        let near = |a: &[f32], b: &[f32]| Way::of(a).near(&Way::of(b));
        assert!((near(&[1.0, 0.0], &[2.0, 0.0]) - 1.0).abs() < 1e-6);
        assert!(near(&[1.0, 0.0], &[0.0, 1.0]).abs() < 1e-6);
        assert_eq!(near(&[0.0, 0.0], &[1.0, 0.0]), 0.0);
        assert_eq!(near(&[f32::NAN], &[f32::INFINITY]), 0.0);
        // On one byte each, long vectors are as near as with all their bits.
        let long = |n: usize| -> Vec<f32> {
            let at = |i: usize| f32::from(u16::try_from(i * n % 1009).unwrap()) / 1009.0 - 0.5;
            (1..3000).map(at).collect()
        };
        let (a, b) = (long(17), long(31));
        let sum = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
        let exact = sum(&a, &b) / (sum(&a, &a) * sum(&b, &b)).sqrt();
        assert!((near(&a, &b) - exact).abs() < 0.005);
        assert_eq!(fingerprint("a"), fingerprint("a"));
        assert_ne!(fingerprint("a"), fingerprint("b"));
    }
}
