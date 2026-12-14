//! The semantic search of the agent: the code cut in pieces, each turned
//! into a vector by a model of embeddings; a question finds the pieces
//! whose vectors are nearest, even when they hold none of its words.
//!
//! Optional: only with a model of embeddings chosen, since the code then
//! goes to the provider. The vectors are kept in a file, by the text of
//! each piece: a piece that did not change is never sent again.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_ai::Provider;

/// The lines of a piece.
pub const PIECE_LINES: usize = 40;
/// How far the next piece starts: pieces overlap a little.
const STEP: usize = 30;
/// The most pieces of a project: past them, the rest is left out.
pub const MOST_PIECES: usize = 4000;
/// The pieces sent at once.
const BATCH: usize = 32;
/// The most characters of a piece sent.
const PIECE_CHARS: usize = 4000;

/// The file that keeps the vectors of a project, in `folder`.
pub fn file_for(folder: &Path, root: &Path) -> PathBuf {
    folder.join(format!(
        "{:016x}.json",
        fingerprint(&root.to_string_lossy())
    ))
}

/// Whether a file is worth searching by meaning: code, or text.
pub fn worth(path: &str) -> bool {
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
    /// Its text, with the name of its file.
    pub text: String,
}

/// The pieces of a file, in order: blank pieces are left out.
pub fn pieces(path: &str, text: &str) -> Vec<Piece> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut start = 0;
    while start < lines.len() {
        let end = (start + PIECE_LINES).min(lines.len());
        let body = lines[start..end].join("\n");
        if !body.trim().is_empty() {
            let mut text = format!("{path}\n{body}");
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
    /// The model that made them.
    model: String,
    /// The vector of each piece, by the fingerprint of its text.
    vectors: HashMap<String, Vec<f32>>,
}

/// The semantic search of a project.
#[derive(Debug)]
pub struct Semantic {
    provider: Provider,
    file: Option<PathBuf>,
    kept: Option<Kept>,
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

    /// The vectors kept, read the first time.
    fn kept(&mut self) -> &mut Kept {
        let model = self.provider.model.clone();
        self.kept.get_or_insert_with(|| {
            self.file
                .as_ref()
                .and_then(|f| std::fs::read(f).ok())
                .and_then(|b| serde_json::from_slice::<Kept>(&b).ok())
                .filter(|k| k.model == model)
                .unwrap_or_else(|| Kept {
                    model,
                    vectors: HashMap::new(),
                })
        })
    }

    /// Keeps the vectors in their file.
    fn save(&self) {
        if let (Some(file), Some(kept)) = (&self.file, &self.kept) {
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(bytes) = serde_json::to_vec(kept) {
                let _ = std::fs::write(file, bytes);
            }
        }
    }

    /// The pieces nearest a question, the nearest first, with how near.
    /// The pieces not yet known are sent to the model first.
    pub fn nearest(
        &mut self,
        question: &str,
        pieces: &[Piece],
        most: usize,
        cancel: &AtomicBool,
    ) -> Result<Vec<(f32, usize)>, String> {
        let keys: Vec<String> = pieces
            .iter()
            .map(|p| format!("{:016x}", fingerprint(&p.text)))
            .collect();
        let missing: Vec<usize> = {
            let kept = self.kept();
            let mut seen = std::collections::HashSet::new();
            (0..pieces.len())
                .filter(|&i| !kept.vectors.contains_key(&keys[i]) && seen.insert(keys[i].clone()))
                .collect()
        };
        for batch in missing.chunks(BATCH) {
            if cancel.load(Ordering::Relaxed) {
                self.save();
                return Err("Stopped.".into());
            }
            let texts: Vec<String> = batch.iter().map(|&i| pieces[i].text.clone()).collect();
            let vectors = vyron_ai::embed(&self.provider, &texts);
            let vectors = match vectors {
                Ok(v) => v,
                Err(e) => {
                    self.save();
                    return Err(format!("the model of embeddings failed: {e}"));
                }
            };
            self.sent += texts.len();
            let kept = self.kept();
            for (&i, v) in batch.iter().zip(vectors) {
                kept.vectors.insert(keys[i].clone(), v);
            }
        }
        if !missing.is_empty() {
            self.save();
        }
        let asked = vyron_ai::embed(&self.provider, &[question.to_owned()])
            .map_err(|e| format!("the model of embeddings failed: {e}"))?;
        let asked = asked.into_iter().next().unwrap_or_default();
        let kept = self.kept();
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
    fn vectors_that_point_the_same_way_are_near() {
        assert!((cosine(&[1.0, 0.0], &[2.0, 0.0]) - 1.0).abs() < 1e-6);
        assert!(cosine(&[1.0, 0.0], &[0.0, 1.0]).abs() < 1e-6);
        assert_eq!(cosine(&[0.0, 0.0], &[1.0, 0.0]), 0.0);
        assert_eq!(fingerprint("a"), fingerprint("a"));
        assert_ne!(fingerprint("a"), fingerprint("b"));
    }
}
