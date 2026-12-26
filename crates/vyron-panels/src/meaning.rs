//! The search by meaning of the person: a question in plain words finds
//! the pieces of code that answer it, by the model of embeddings chosen.
//! What it keeps, and its work done in the background; the workbench draws
//! its window.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_agent::semantic::{Gathered, Piece, Semantic, gather};
use vyron_agent::symbols;
use vyron_ai::Provider;
use vyron_filesystem::Exclude;
use vyron_panel::task::{self, Repaint, Task};
use vyron_panel::unread::Unread;

/// The most pieces shown.
pub const SHOWN: usize = 20;
/// The lines shown of each.
const LINES: usize = 8;
/// The most names of what a piece defines.
const NAMES: usize = 4;
/// What the names of the models of embeddings hold.
const EMBEDDINGS: [&str; 5] = ["embed", "bge-", "minilm", "gte-", "e5-"];

/// The model proposed with Ollama: it reads questions in many languages.
pub const OLLAMA_MODEL: &str = "embeddinggemma";

/// A piece of code that answers.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    /// Its file, relative to the root, with `/`.
    pub path: String,
    /// Its first and last lines, from 1.
    pub lines: (usize, usize),
    /// How near the question it is, from -1 to 1.
    pub near: f32,
    /// What it defines: `fn total`, `struct Cart`…
    pub names: Vec<String>,
    /// The line shown first, from 1: that of its first definition.
    pub line: usize,
    /// Its first lines, from `line` on.
    pub code: String,
}

/// What a search found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Answer {
    /// The question asked.
    pub question: String,
    /// The nearest pieces, the nearest first.
    pub hits: Vec<Hit>,
    /// How many pieces were compared.
    pub searched: usize,
    /// Whether the project holds more pieces than were read.
    pub left_out: bool,
}

/// What to search, and where.
pub struct Ask {
    /// The folder of the project.
    pub root: PathBuf,
    /// The files left out.
    pub exclude: Arc<Exclude>,
    /// The texts not saved yet, by path relative to the root.
    pub open: HashMap<String, String>,
    /// Where the model of embeddings is.
    pub provider: Provider,
    /// Where the vectors are kept: asked on the thread of the search, that
    /// waits for the project to be known.
    pub file: Box<dyn FnOnce() -> Option<PathBuf> + Send>,
}

/// The choice of the model, while it is made.
#[derive(Default)]
pub struct Setup {
    /// The provider, as the settings name it.
    pub provider: String,
    /// The model.
    pub model: String,
    /// The models of embeddings the provider lists, or why it does not.
    pub offered: Option<Result<Vec<String>, String>>,
    /// The key being typed, for a provider that wants one.
    pub key: String,
    /// Why the key could not be kept.
    pub key_error: Option<String>,
    listing: Option<Task<Result<Vec<String>, String>>>,
}

impl Setup {
    /// The choice on this provider and this model.
    pub fn on(provider: String, model: String) -> Setup {
        Setup {
            provider,
            model,
            ..Setup::default()
        }
    }

    /// Asks the provider for its models of embeddings.
    pub fn list(&mut self, provider: Provider, repaint: &Repaint) {
        self.offered = None;
        self.listing = Some(Task::spawn("vyron-embeddings-models", repaint, move |_| {
            vyron_ai::models(&provider).map(|all| {
                all.into_iter()
                    .map(|m| m.id)
                    .filter(|id| {
                        let id = id.to_lowercase();
                        EMBEDDINGS.iter().any(|e| id.contains(e))
                    })
                    .collect()
            })
        }));
    }

    /// Whether the provider is being asked.
    pub fn listing(&self) -> bool {
        self.listing.is_some()
    }

    /// Whether this model of the list is the one chosen: Ollama says
    /// `name:latest` for `name`.
    pub fn is_chosen(&self, listed: &str) -> bool {
        let short = |m: &str| m.strip_suffix(":latest").unwrap_or(m).to_owned();
        short(listed) == short(self.model.trim())
    }

    /// Whether the provider said that it has the model chosen.
    pub fn has_it(&self) -> bool {
        matches!(&self.offered, Some(Ok(all)) if all.iter().any(|m| self.is_chosen(m)))
    }

    /// Forgets what the provider listed, or is about to: it was asked with
    /// another key.
    pub fn unlist(&mut self) {
        self.offered = None;
        self.listing = None;
    }

    /// Another provider is chosen.
    pub fn forget(&mut self) {
        self.unlist();
        self.key.clear();
        self.key_error = None;
    }
}

type Work = Task<(Semantic, Result<Answer, String>), (usize, usize)>;

/// The search by meaning.
#[derive(Default)]
pub struct Meaning {
    /// Whether its window is open.
    pub open: bool,
    /// The folder it searches.
    pub root: Option<PathBuf>,
    /// The question being written.
    pub question: String,
    /// The only folder searched, relative to the root; empty: everywhere.
    pub under: String,
    /// What the last search left out of the project.
    pub unread: Unread,
    /// The question takes the keyboard at the next frame.
    pub focus: bool,
    /// The choice of the model, while it is shown.
    pub setup: Option<Setup>,
    /// What was found last.
    pub answer: Option<Answer>,
    /// Why nothing was.
    pub error: Option<String>,
    /// How many pieces were sent, of how many, once it is known.
    pub sent: Option<(usize, usize)>,
    work: Option<Work>,
    /// The search, kept with its vectors while the window is open.
    kept: Option<Semantic>,
}

impl Meaning {
    /// Opens it on this project: what was found in another is forgotten.
    pub fn show(&mut self, root: Option<PathBuf>) {
        if self.root != root {
            *self = Meaning {
                root,
                ..Meaning::default()
            };
        }
        self.open = true;
        self.focus = true;
    }

    /// Closes it: its work stops, what was found stays for the next time.
    pub fn close(&mut self) {
        self.open = false;
        self.setup = None;
        self.stop();
        self.kept = None;
    }

    /// Whether it searches.
    pub fn searching(&self) -> bool {
        self.work.is_some()
    }

    /// Whether the model in use made what was found last.
    pub fn answered(&self) -> bool {
        self.error.is_none() && self.answer.as_ref().is_some_and(|a| a.searched > 0)
    }

    /// Stops the search. What was already sent is kept, not sent again.
    pub fn stop(&mut self) {
        self.work = None;
        self.sent = None;
    }

    /// Another model answers from now on.
    pub fn model_changed(&mut self) {
        self.stop();
        self.kept = None;
        self.answer = None;
        self.error = None;
    }

    /// Searches the question, when there is one.
    pub fn start(&mut self, ask: Ask, repaint: &Repaint) {
        let question = self.question.trim().to_owned();
        if question.is_empty() {
            return;
        }
        self.stop();
        self.error = None;
        let under = folder(&self.under);
        let semantic = self
            .kept
            .take()
            // A key or an address changed meanwhile counts from now on.
            .filter(|s| *s.provider() == ask.provider);
        self.work = Some(Task::spawn("vyron-meaning", repaint, move |w| {
            let file = (ask.file)();
            // Another project can be there now.
            let semantic = semantic.filter(|s| s.file() == file.as_deref());
            let mut semantic = semantic.unwrap_or_else(|| Semantic::new(ask.provider, file));
            let stop = w.stop_flag();
            // The model is the one the agent asks: it reads no more here.
            let known = vyron_agent::private_values(&ask.root);
            let Gathered { pieces, left_out } =
                gather(&ask.root, &ask.exclude, &under, &ask.open, &known, stop);
            let mut answer = Answer {
                question,
                searched: pieces.len(),
                left_out,
                ..Answer::default()
            };
            if pieces.is_empty() {
                return (semantic, Ok(answer));
            }
            // More than shown: some overlap a nearer one.
            let found =
                semantic.nearest(&answer.question, &pieces, SHOWN * 4, stop, &mut |n, of| {
                    w.send((n, of));
                });
            let found = found.map(|found| {
                answer.hits = apart(&found, &pieces)
                    .into_iter()
                    .take(SHOWN)
                    .map(|(near, i)| hit(&pieces[i], near))
                    .collect();
                answer
            });
            (semantic, found)
        }));
    }

    /// Takes what came of the search, and of the list of the models;
    /// `lost` is what to say if one stopped unexpectedly.
    pub fn poll(&mut self, lost: &str) {
        if let Some(work) = &mut self.work {
            if let Some(last) = work.items().pop() {
                self.sent = Some(last);
            }
            if let Some(ended) = work.poll() {
                self.work = None;
                self.sent = None;
                match ended {
                    task::Ended::Done((semantic, found)) => {
                        self.kept = Some(semantic);
                        match found {
                            Ok(answer) => self.answer = Some(answer),
                            Err(e) => self.error = Some(e),
                        }
                    }
                    task::Ended::Lost => self.error = Some(lost.to_owned()),
                }
            }
        }
        if let Some(setup) = &mut self.setup
            && let Some(listing) = &mut setup.listing
            && let Some(ended) = listing.poll()
        {
            setup.listing = None;
            setup.offered = Some(task::done_or(ended, lost));
        }
    }
}

/// A folder as the person writes it, relative to the root with `/`.
pub fn folder(written: &str) -> String {
    let path = written.trim().replace('\\', "/");
    path.split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect::<Vec<_>>()
        .join("/")
}

/// The pieces found that share no line with a nearer one: pieces overlap,
/// and the same code twice says nothing more.
fn apart(found: &[(f32, usize)], pieces: &[Piece]) -> Vec<(f32, usize)> {
    let mut kept: Vec<(f32, usize)> = Vec::new();
    for &(near, i) in found {
        let p = &pieces[i];
        let seen = kept.iter().any(|&(_, k)| {
            let q = &pieces[k];
            q.path == p.path && p.start <= q.end && q.start <= p.end
        });
        if !seen {
            kept.push((near, i));
        }
    }
    kept
}

/// What is shown of a piece.
fn hit(piece: &Piece, near: f32) -> Hit {
    // Its text starts with a line that names its file.
    let body = piece.text.split_once('\n').map_or("", |(_, body)| body);
    let defined = symbols::definitions(&piece.path, body);
    let lines: Vec<&str> = body.lines().collect();
    let first = defined
        .first()
        .map(|s| s.line.saturating_sub(1))
        .or_else(|| lines.iter().position(|l| !l.trim().is_empty()))
        .unwrap_or(0);
    let shown: Vec<&str> = lines.iter().skip(first).take(LINES).copied().collect();
    let indent = shown
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start_matches([' ', '\t']).len())
        .min()
        .unwrap_or(0);
    let code: Vec<&str> = shown
        .iter()
        .map(|l| l.get(indent..).unwrap_or(""))
        .collect();
    Hit {
        path: piece.path.clone(),
        lines: (piece.start, piece.end),
        near,
        names: defined
            .iter()
            .take(NAMES)
            .map(|s| format!("{} {}", s.kind, s.name))
            .collect(),
        line: piece.start + first,
        code: code.join("\n").trim_end().to_owned(),
    }
}

/// The line of a hit in the text as it is now, from 0: the code found may
/// have moved since. The place where most of its lines are, the nearest to
/// where it was; the line it had, when less than half of them are together.
pub fn line_now(text: &str, hit: &Hit) -> usize {
    let was = hit.line.saturating_sub(1);
    let code: Vec<&str> = hit.code.lines().map(str::trim).collect();
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let same = |i: usize| {
        let there = lines[i..].iter().zip(&code);
        there.filter(|(a, b)| a == b && !a.is_empty()).count()
    };
    let words = code.iter().filter(|l| !l.is_empty()).count();
    (0..lines.len())
        .map(|i| (same(i), i))
        .filter(|&(n, _)| n > 0 && n * 2 >= words)
        .max_by_key(|&(n, i)| (n, std::cmp::Reverse(i.abs_diff(was))))
        .map_or(was, |(_, i)| i)
}

/// The path of a file as the pieces name it, relative to the root.
pub fn relative(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    Some(rel.to_string_lossy().replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_agent::semantic::pieces;

    #[test]
    fn a_piece_is_shown_from_its_first_definition() {
        let text = format!(
            "{}impl Cart {{\n    /// The price of all.\n    pub fn total(&self) -> u32 {{\n        self.items.iter().map(|i| i.cents).sum()\n    }}\n}}\n",
            "        }\n    }\n\n".repeat(4)
        );
        let found = pieces("src/cart.rs", &text);
        let h = hit(&found[0], 0.5);
        assert_eq!(h.path, "src/cart.rs");
        assert_eq!(h.lines, (1, 18));
        assert!(h.names.contains(&"fn total".to_owned()), "{:?}", h.names);
        let shown = text.lines().nth(h.line - 1).unwrap();
        assert_eq!(
            h.code.lines().next().unwrap().trim_start(),
            shown.trim_start()
        );
        assert!(h.code.contains("fn total"), "{}", h.code);
        // A text without definitions: from its first words.
        let h = hit(&pieces("notes.md", "\n\n  Bonjour Nora\n")[0], 0.1);
        assert_eq!((h.line, h.code.as_str()), (3, "Bonjour Nora"));
        assert!(h.names.is_empty());
    }

    #[test]
    fn the_same_code_is_not_shown_twice() {
        let text: String = (1..=100).map(|i| format!("line {i}\n")).collect();
        let mut all = pieces("a.txt", &text);
        all.extend(pieces("b.txt", &text));
        // Pieces of `a`: 1–40, 31–70, 61–100; then those of `b`.
        let found = [(0.9, 1), (0.8, 0), (0.7, 2), (0.6, 3), (0.5, 5), (0.4, 4)];
        assert_eq!(apart(&found, &all), [(0.9, 1), (0.6, 3), (0.5, 5)]);
    }

    #[test]
    fn a_folder_is_read_as_the_person_writes_it() {
        for (written, meant) in [
            ("", ""),
            (" . ", ""),
            ("./src/", "src"),
            ("src\\cart", "src/cart"),
            ("/src//cart/", "src/cart"),
        ] {
            assert_eq!(folder(written), meant, "{written:?}");
        }
    }

    #[test]
    fn another_project_forgets_what_was_found() {
        let mut m = Meaning::default();
        m.show(Some("/a".into()));
        m.question = "where?".into();
        m.answer = Some(Answer::default());
        m.close();
        m.show(Some("/a".into()));
        assert!(m.open && m.answer.is_some());
        m.show(Some("/b".into()));
        assert!(m.open && m.answer.is_none() && m.question.is_empty());
    }

    #[test]
    fn a_hit_is_found_again_where_its_code_went() {
        let text = "// One.\n\npub fn total() -> u32 {\n    0\n}\n";
        let h = hit(&pieces("src/cart.rs", text)[0], 0.5);
        assert_eq!((h.line, line_now(text, &h)), (3, 2));
        let moved = format!("{}{text}", "// New.\n".repeat(30));
        assert_eq!(line_now(&moved, &h), 32);
        assert_eq!(line_now("nothing of it", &h), 2);
        // The same first line twice: the rest tells which.
        let class = |n: u32| format!("def __init__(self):\n    self.n = {n}\n    self.go()\n\n");
        let text = format!("{}{}", class(1), class(2));
        let h = Hit {
            line: 5,
            code: class(2).trim_end().to_owned(),
            ..h
        };
        let moved = format!("{}{text}", "# New.\n".repeat(3));
        assert_eq!(line_now(&moved, &h), 7);
    }

    #[test]
    fn a_model_already_there_is_not_to_download() {
        let mut setup = Setup::on("ollama".into(), OLLAMA_MODEL.into());
        assert!(!setup.has_it(), "not asked yet");
        setup.offered = Some(Ok(vec!["qwen3-embedding:0.6b".into()]));
        assert!(!setup.has_it());
        setup.offered = Some(Ok(vec!["embeddinggemma:latest".into()]));
        assert!(setup.has_it());
        // Another size of it is another download.
        setup.model = "embeddinggemma:300m-qat-q4_0".into();
        assert!(!setup.has_it());
        setup.offered = Some(Err("no answer".into()));
        assert!(!setup.has_it());
    }
}
