//! What the language server says of a document.

use crate::document::Document;
use egui::{Color32, FontId, Frame, Margin, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::i18n::fill;
use vyron_core::process::Sides;
use vyron_core::{Language, Strings};
use vyron_editor::{Rope, TextVersion};
use vyron_filesystem::{DocumentAt, DocumentId};
use vyron_lsp::Client;
use vyron_lsp::proto::{
    self, Block, Capabilities, Completion, Diagnostic, Encoding, Finder, Position, Severity,
    TextEdit,
};
use vyron_lsp::servers::{self, Server as Spec};
use vyron_panel::icons;
use vyron_panel::look::{Palette, mix};
/// A problem of the server, placed in the text of a document.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// The characters it is about.
    pub range: Range<usize>,
    /// How serious.
    pub severity: Severity,
    /// What.
    pub message: String,
}

/// The color of a severity.
pub fn severity_color(s: Severity, colors: &Palette) -> Color32 {
    match s {
        Severity::Error => colors.error,
        Severity::Warning => colors.warning,
        Severity::Info => colors.info,
        Severity::Hint => colors.text_muted,
    }
}

/// The place of a character of the document, as the server counts it.
pub fn to_lsp(doc: &Document, at: usize, enc: Encoding) -> Position {
    let rope = doc.buffer.rope();
    let at = at.min(rope.len_chars());
    let line = rope.char_to_line(at);
    let column = at - rope.line_to_char(line);
    Position {
        line,
        character: enc.to_server(&rope.line(line), column),
    }
}

/// The character of the document at a place the server gives.
pub fn from_lsp(doc: &Document, p: Position, enc: Encoding) -> usize {
    placed(doc.buffer.rope(), p, enc)
}

/// The character of a text at a place the server gives.
fn placed(rope: &Rope, p: Position, enc: Encoding) -> usize {
    if p.line >= rope.len_lines() {
        return rope.len_chars();
    }
    rope.line_to_char(p.line) + enc.from_server(&rope.line(p.line), p.character)
}

/// The icon of a severity.
pub fn severity_icon(s: Severity) -> &'static str {
    match s {
        Severity::Error => icons::ERROR,
        Severity::Warning => icons::WARNING,
        _ => icons::INFO,
    }
}

/// Where a server is.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerState {
    /// Started, not ready yet.
    Starting,
    /// Answering.
    Ready,
    /// It could not start, or it stopped: why.
    Failed(String),
}

/// A document as the server knows it.
#[derive(Debug, Clone)]
pub struct Opened {
    /// The version sent.
    pub version: i64,
    /// The version of the buffer it was.
    pub buffer: TextVersion,
    /// The document had changes not saved.
    pub dirty: bool,
    /// The text sent (shared with the buffer: it costs nothing to keep),
    /// to send only what changed since.
    pub text: Rope,
    /// When the text was last sent.
    pub sent: std::time::Instant,
}

/// To a server that takes only whole texts, changes go at most this often:
/// the keys typed meanwhile go together.
pub const FULL_SYNC_EVERY: std::time::Duration = std::time::Duration::from_millis(75);

/// Past this many messages not written yet (a server that does not read),
/// changes wait, and go together once it reads again.
pub const MAX_BACKLOG: usize = 64;

/// A language server and its project.
pub struct Server {
    /// What the server is and how it starts.
    pub spec: &'static Spec,
    /// The folder of its project.
    pub root: PathBuf,
    /// The connection, while the server runs.
    pub client: Option<Client>,
    /// Whether it answers.
    pub state: ServerState,
    /// What it said it can do.
    pub caps: Capabilities,
    /// The id of the `initialize` request.
    pub init: i64,
    /// The files given to the server, and what was sent of each.
    pub open: HashMap<PathBuf, Opened>,
    /// Work in progress, by token.
    pub progress: HashMap<String, proto::Progress>,
    /// The program, to start it again.
    pub program: PathBuf,
    /// The container where it runs, when it is not this computer.
    pub place: Option<Arc<Sides>>,
    /// When it stopped and was started again, in the last minutes.
    pub restarts: Vec<std::time::Instant>,
}

/// A server that stops is started again, at most this many times…
pub const RESTARTS: usize = 3;

/// …in this time.
pub const RESTARTS_WITHIN: std::time::Duration = std::time::Duration::from_secs(5 * 60);

impl Server {
    /// How the server counts columns.
    pub fn encoding(&self) -> Encoding {
        self.caps.encoding
    }

    /// What it is doing, in a few words.
    pub fn busy(&self) -> Option<String> {
        let p = self.progress.values().next()?;
        let mut text = p.title.clone().unwrap_or_default();
        if let Some(m) = &p.message {
            if !text.is_empty() {
                text.push_str(" · ");
            }
            text.push_str(m);
        }
        if let Some(pct) = p.percentage {
            text.push_str(&format!(" {pct}%"));
        }
        Some(text)
    }
}

/// Where to go from a name, besides its definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goto {
    /// Where its type is defined.
    TypeDefinition,
    /// The implementations of the trait, interface or method it names.
    Implementation,
}

/// The definition of a name, shown in a card under its line.
pub struct Peek {
    /// The document it was asked from: the card goes with it.
    pub doc: DocumentId,
    /// The line of the caret then: moving away closes the card.
    pub from_line: usize,
    /// Where on the screen the card goes.
    pub at: egui::Pos2,
    /// The file of the definition.
    pub path: PathBuf,
    /// Where the definition starts, as the server said it.
    pub position: proto::Position,
    /// The first line shown, and the lines.
    pub first: usize,
    /// The lines shown.
    pub text: String,
    /// The language of the file, for its colors.
    pub language: Language,
    /// How many other definitions there are.
    pub others: usize,
    /// How the server counts columns.
    pub encoding: Encoding,
}

/// What a request was for.
#[derive(Debug, Clone)]
pub enum Pending {
    /// The completion of the word being typed.
    Completion {
        /// The document.
        doc: DocumentId,
        /// Where the word being completed starts.
        start: usize,
        /// The text the server completes.
        asked: Completed,
    },
    /// The help of a word.
    Hover {
        /// The document.
        doc: DocumentId,
        /// The word hovered.
        range: Range<usize>,
    },
    /// Where a symbol is defined, to go there.
    Definition,
    /// The definition, to show in a card rather than go there.
    Peek {
        /// The document.
        doc: DocumentId,
    },
    /// Where a type is defined, or the implementations of a trait.
    Goto(Goto),
    /// The function at the caret, to ask its calls (`true`) or what it
    /// calls.
    CallItem {
        /// Its calls rather than what it calls.
        incoming: bool,
    },
    /// The calls of a function, or what it calls.
    Calls {
        /// Its calls rather than what it calls.
        incoming: bool,
        /// The name of the symbol.
        name: String,
    },
    /// The type at the caret, to ask its supertypes (`true`) or subtypes.
    TypeItem {
        /// Its supertypes rather than its subtypes.
        supertypes: bool,
    },
    /// The supertypes of a type, or its subtypes.
    Types {
        /// Its supertypes rather than its subtypes.
        supertypes: bool,
        /// The name of the symbol.
        name: String,
    },
    /// The action that organizes the imports of a document.
    OrganizeImports(TextsRead),
    /// The symbols of the project for what was typed.
    ProjectSymbols {
        /// What was typed.
        query: String,
    },
    /// A question of the agent: its answer goes back to it.
    Agent,
    /// The places that use a symbol.
    References {
        /// The name of the symbol.
        name: String,
    },
    /// The changes that rename a symbol.
    Rename(TextsRead),
    /// What refers to a file about to be renamed.
    WillRename(TextsRead),
    /// The formatting of a document, at a version.
    Format {
        /// The document.
        doc: DocumentId,
        /// The version of its text.
        version: TextVersion,
    },
    /// The signature of the call being typed.
    Signature {
        /// The document.
        doc: DocumentId,
    },
    /// The symbols of a document, for the palette.
    Symbols {
        /// The document.
        doc: DocumentId,
    },
    /// The outline of a document, at a version.
    Outline {
        /// The document.
        doc: DocumentId,
        /// The version of its text.
        version: TextVersion,
    },
    /// Formatting before a save: the save follows the answer.
    FormatThenSave {
        /// The document.
        doc: DocumentId,
        /// The version of its text.
        version: TextVersion,
    },
    /// The actions at the caret.
    Actions {
        /// The document.
        doc: DocumentId,
    },
    /// The changes of an action chosen, for the texts of its list.
    Resolve(TextsRead),
    /// A command run on the server: its answer says nothing to show.
    Command,
    /// The inlay hints of a document, at a version.
    Inlay {
        /// The document.
        doc: DocumentId,
        /// The version of its text.
        version: TextVersion,
        /// How its server counts columns.
        enc: Encoding,
        /// The lines asked; None: all of them.
        window: Option<Range<usize>>,
    },
    /// The code lenses of a document, at a version.
    Lens {
        /// The document.
        doc: DocumentId,
        /// The version of its text.
        version: TextVersion,
    },
    /// A code lens resolved: its title and command.
    LensResolve {
        /// The document.
        doc: DocumentId,
        /// The version of its text.
        version: TextVersion,
        /// Where the lens is, in characters.
        at: usize,
    },
    /// The colors of the names of a document, at a version.
    Semantic {
        /// The document.
        doc: DocumentId,
        /// The version of its text.
        version: TextVersion,
        /// How its server counts columns.
        enc: Encoding,
        /// The lines asked; None: all of them.
        window: Option<Range<usize>>,
    },
    /// The places of the symbol under the caret, for a place of it.
    Marks {
        /// The document.
        doc: DocumentId,
        /// The version of its text.
        version: TextVersion,
        /// The caret when they were asked.
        caret: usize,
        /// How its server counts columns.
        enc: Encoding,
    },
}

impl Pending {
    /// The texts the server had, for the changes that can be in several files.
    pub fn read(&self) -> Option<&TextsRead> {
        match self {
            Pending::OrganizeImports(read)
            | Pending::Rename(read)
            | Pending::WillRename(read)
            | Pending::Resolve(read) => Some(read),
            _ => None,
        }
    }

    /// Whether the person waits for it to change files.
    pub fn changes_files(&self) -> bool {
        self.read().is_some() || matches!(self, Pending::Format { .. })
    }
}

/// What the server offers to do at the caret, for the palette.
pub struct Actions {
    /// The document.
    pub doc: DocumentId,
    /// The server asked.
    pub server: usize,
    /// The texts it had when it was asked.
    pub read: TextsRead,
    /// None while the server looks for them.
    pub list: Option<Vec<proto::CodeAction>>,
}

/// The symbols of a document, for the palette.
pub struct Symbols {
    /// The document.
    pub doc: DocumentId,
    /// How its server counts columns.
    pub enc: Encoding,
    /// None while the server reads them.
    pub list: Option<Vec<proto::Symbol>>,
}

/// The symbols of the project, searched as the name is typed.
pub struct ProjectSymbols {
    /// The server asked.
    pub server: usize,
    /// How it counts columns.
    pub enc: Encoding,
    /// What the list answers.
    pub answered: Option<String>,
    /// What was asked, while its answer is awaited.
    pub asked: Option<String>,
    /// What was found, best first as the server sorts them.
    pub list: Vec<proto::ProjectSymbol>,
    /// When nothing was found for a name: a server still reading the
    /// project may know it a little later, so it is asked again.
    pub empty_since: Option<std::time::Instant>,
    /// How many times the same name was asked again.
    pub tries: u8,
}

/// How long after an empty answer the same name is asked again.
pub const SYMBOLS_AGAIN: std::time::Duration = std::time::Duration::from_secs(1);

/// How many times, at most, while the palette stays open on that name.
pub const SYMBOLS_TRIES: u8 = 10;

/// The list of completion.
pub struct Menu {
    /// The document it completes.
    pub doc: DocumentId,
    /// The server that gave it ([`PATHS`] for files, `usize::MAX` for words).
    pub server: usize,
    /// Where the word being completed starts.
    pub start: usize,
    /// Everything the server offered.
    pub items: Vec<Completion>,
    /// The items shown, in order.
    pub shown: Vec<usize>,
    /// The item chosen, in `shown`.
    pub selected: usize,
    /// Below the caret, on the screen.
    pub anchor: Pos2,
    /// The server said the list is not complete: ask again as one types.
    pub incomplete: bool,
    /// The text the server completed, for its list.
    pub asked: Option<Completed>,
}

/// The text a server was asked to complete: it places what it offers in it,
/// and the word is typed further meanwhile.
#[derive(Debug, Clone)]
pub struct Completed {
    /// The text.
    pub text: Rope,
    /// Where the caret was.
    pub caret: usize,
}

impl Completed {
    /// Where the places of this text are in `now`, when nothing but the word
    /// that starts at `start` changed since.
    pub fn since(&self, now: &Rope, start: usize) -> Option<Moved<'_>> {
        let (before, after) = (self.text.len_chars(), now.len_chars());
        let rest = before.checked_sub(self.caret)?;
        let same = after >= start + rest
            && self.text.common_prefix(now) >= start
            && self.text.common_suffix(now) >= rest;
        same.then_some(Moved { asked: self, after })
    }
}

/// Where the places of a [`Completed`] text are now.
pub struct Moved<'a> {
    asked: &'a Completed,
    after: usize,
}

impl Moved<'_> {
    /// A range the server gives: around the word, it goes on around it.
    pub fn range(&self, range: proto::Range, enc: Encoding) -> Range<usize> {
        let place = |p| placed(&self.asked.text, p, enc);
        let (a, b) = (place(range.start), place(range.end));
        let (a, b) = (a.min(b), b.max(a));
        let rest = |at: usize| self.after - (self.asked.text.len_chars() - at);
        let caret = self.asked.caret;
        let start = if a > caret { rest(a) } else { a };
        let end = if b > caret || b == caret && a < b {
            rest(b)
        } else {
            b
        };
        start..end.max(start)
    }

    /// The edits the server gives.
    pub fn edits(&self, edits: &[TextEdit], enc: Encoding) -> Vec<(Range<usize>, String)> {
        let edits = edits.iter();
        edits
            .map(|e| (self.range(e.range, enc), e.text.clone()))
            .collect()
    }
}

/// The `server` of a list of the files of a folder, while a path is typed.
pub const PATHS: usize = usize::MAX - 1;

/// At most so many files of a folder are listed.
pub const PATHS_MOST: usize = 2000;

impl Menu {
    /// The words of the open files, not a server's list.
    pub fn of_words(&self) -> bool {
        self.server == usize::MAX
    }

    /// The files of a folder, while a path is typed.
    pub fn of_paths(&self) -> bool {
        self.server == PATHS
    }
}

/// The card of help under the pointer, or at the caret.
pub struct Card {
    /// The document it is about.
    pub doc: DocumentId,
    /// The word it is about.
    pub range: Range<usize>,
    /// Where on the screen it goes.
    pub at: Pos2,
    /// The problems at the word.
    pub problems: Vec<(Severity, String)>,
    /// The help of the server, once it answered.
    pub help: Option<Vec<Block>>,
    /// The server is asked.
    pub loading: bool,
    /// Opened with the keyboard: it stays until Escape or a move.
    pub keyboard: bool,
    /// The caret when it opened: a move closes a card opened with the keyboard.
    pub caret: usize,
    /// The picture the word names, `assets/logo.png`, shown in the card.
    pub image: Option<CardImage>,
}

/// A picture named in the code, read to be shown in a card.
pub struct CardImage {
    /// The file of the picture.
    pub path: PathBuf,
    /// The picture, or why it could not be read.
    pub read: Result<vyron_markdown::picture::Decoded, String>,
    /// The picture, once given to the graphics card.
    pub texture: Option<egui::TextureHandle>,
}

/// The largest side of a picture shown in a card, in pixels.
pub const CARD_IMAGE: usize = 1024;

/// The signature of the call being typed.
pub struct Signature {
    /// The document of the call.
    pub doc: DocumentId,
    /// The signature, as the server writes it.
    pub label: String,
    /// The parameter being typed, in `label`.
    pub param: Option<Range<usize>>,
    /// What the server says of it.
    pub help: Option<String>,
    /// Where on the screen it goes.
    pub at: Pos2,
    /// The line of the call: it closes when the caret leaves it.
    pub line: usize,
}

/// The field of a new name.
pub struct RenameBox {
    /// The document of the symbol, when the box opened.
    pub doc: DocumentAt,
    /// Where the symbol is, in characters.
    pub at: usize,
    /// The new name typed.
    pub text: String,
    /// Where on the screen it goes.
    pub pos: Pos2,
    /// It takes the keyboard at the next frame.
    pub focus: bool,
}

/// A list of places (references, several definitions).
pub struct Places {
    /// What the places are.
    pub title: String,
    /// Each place: file, line, column, and the text of the line.
    pub items: Vec<(PathBuf, usize, usize, String)>,
    /// What was not searched, said above them.
    pub unread: Option<String>,
}

/// The server offered for a language that has none on the computer.
#[derive(Debug, Clone)]
pub struct Offer {
    /// The server offered.
    pub spec: &'static Spec,
    /// The command that installs it here, if there is one.
    pub command: Option<String>,
    /// The program the command needs, when the computer lacks it.
    pub missing_tool: Option<String>,
    /// The version of Rust of the project, when it is the one that lacks
    /// the server.
    pub toolchain: Option<String>,
}

/// A server being installed in the terminal: VYRON looks for it until it
/// is there.
#[derive(Debug, Clone)]
pub struct Installing {
    /// The language it is for.
    pub language: Language,
    /// Its name.
    pub name: &'static str,
    /// When it started, and when VYRON last looked, in seconds.
    pub since: f64,
    /// When VYRON last looked for it, in seconds.
    pub looked: f64,
    /// Its program and the folder of the project, when the program is there
    /// already and only says that the server is missing: it is run to know.
    pub try_in: Option<(PathBuf, PathBuf)>,
    /// Where it runs, when it is not this computer.
    pub place: Option<Arc<Sides>>,
}

/// The server to offer for a language in a container, where nothing is known
/// of what is there.
pub fn offer_there(language: Language) -> Option<Offer> {
    let specs = servers::for_language(language);
    let command = |spec: &Spec| spec.install.command_there().map(str::to_owned);
    let spec = specs.iter().find(|s| command(s).is_some());
    let spec = spec.or(specs.first())?;
    Some(Offer {
        spec,
        command: command(spec),
        missing_tool: None,
        toolchain: None,
    })
}

/// The server to offer for a language: the first one this computer can
/// install with what it has, else the first one.
pub fn offer_for(language: Language) -> Option<Offer> {
    let specs = servers::for_language(language);
    let offer = |spec: &'static Spec| {
        let command = spec.install.command_here();
        let missing_tool = command
            .as_deref()
            .map(servers::tool_of)
            .filter(|t| vyron_core::process::which(t).is_none())
            .map(str::to_owned);
        Offer {
            spec,
            command,
            missing_tool,
            toolchain: None,
        }
    };
    let all: Vec<Offer> = specs.iter().map(offer).collect();
    let ready = all
        .iter()
        .position(|o| o.command.is_some() && o.missing_tool.is_none());
    all.into_iter().nth(ready.unwrap_or(0))
}

/// What is known of the servers that run in a container, by its name.
#[derive(Default)]
pub struct InPlaces {
    /// The containers joined and left when this was looked for.
    pub seen: u64,
    /// Where their servers run.
    pub places: HashMap<String, Arc<Sides>>,
    /// The server each has for a language, once looked for.
    pub found: HashMap<(String, Language), Option<&'static Spec>>,
    /// The containers being asked for one.
    pub looking: HashMap<(String, Language), vyron_panel::task::Task<Option<&'static Spec>>>,
}

impl Drop for InPlaces {
    fn drop(&mut self) {
        self.places.values().for_each(|place| place.clear());
    }
}

/// Language servers.
#[derive(Default)]
pub struct LspState {
    /// The servers running.
    pub servers: Vec<Server>,
    /// Counts the servers that became ready: what none could answer is
    /// asked again then.
    pub ready: u64,
    /// The server installed for a language, once looked for.
    pub found: HashMap<Language, Option<(&'static Spec, PathBuf)>>,
    /// The servers of the projects that run in a container.
    pub there: InPlaces,
    /// The languages whose server the tests chose: never looked for again.
    pub chosen: std::collections::HashSet<Language>,
    /// The server of each file.
    pub by_path: HashMap<PathBuf, usize>,
    /// The requests sent and not answered, by server and id.
    pub pending: HashMap<(usize, i64), Pending>,
    /// The problems of each file.
    pub diagnostics: HashMap<PathBuf, Vec<Diagnostic>>,
    /// The commands of extensions some of them come from.
    pub finders: Vec<Finder>,
    /// Changes each time problems come.
    pub generation: u64,
    /// The generation at which the problems of each file last came.
    pub changed: HashMap<PathBuf, u64>,
    /// The list of completion, while open.
    pub menu: Option<Menu>,
    /// The card of help, while open.
    pub card: Option<Card>,
    /// Where the card was drawn last, so that the pointer can go into it.
    pub card_rect: Option<Rect>,
    /// The word under the pointer, and since when.
    pub resting: Option<(DocumentId, Range<usize>, f64)>,
    /// The word whose card the pointer resting on it opened, with the
    /// version of the text: while the pointer stays there and the text does
    /// not change, the server is not asked again, even when it had nothing
    /// to say (the card then closed at once).
    pub rested: Option<(DocumentId, Range<usize>, TextVersion)>,
    /// The signature of the call being typed, while shown.
    pub signature: Option<Signature>,
    /// The definition shown in a card (Alt+F12).
    pub peek: Option<Peek>,
    /// The field of a new name, while open.
    pub rename: Option<RenameBox>,
    /// The places listed, while open.
    pub places: Option<Places>,
    /// The symbols of a document, for Go to Symbol.
    pub symbols: Option<Symbols>,
    /// The symbols of the project found for what is typed in the palette.
    pub project_symbols: Option<ProjectSymbols>,
    /// The outline of the active document.
    pub outline: Option<crate::outline::Outline>,
    /// The code actions at the caret.
    pub actions: Option<Actions>,
    /// The documents waiting for their formatting before being saved, and
    /// until when.
    pub format_saves: HashMap<DocumentId, std::time::Instant>,
    /// What a lens runs once the files are saved.
    pub lens_run: Option<crate::lens::Starts>,
    /// The window of help about the server of a language.
    pub help: Option<Language>,
    /// Languages already said to have no server.
    pub told: HashSet<Language>,
    /// Languages whose offer of a server was put off, this session.
    pub later: HashSet<Language>,
    /// The server offered for a language with none, and the command that
    /// installs it here: looked for once.
    pub offers: HashMap<Language, Offer>,
    /// A server being installed in the terminal.
    pub installing: Option<Installing>,
    /// Whether the server being installed starts now.
    pub trying: Option<vyron_panel::task::Task<bool>>,
    /// The window had the keyboard at the last frame.
    pub was_focused: bool,
    /// Show the card at the caret at the next frame (after a jump).
    pub pending_card: bool,
    /// The last request of completion: older answers are too late.
    pub last_completion: Option<(usize, i64)>,
    /// Where the pointer clicked: no card there until it moves.
    pub clicked_at: Option<Pos2>,
    /// A file renamed in the explorer, waiting for what refers to it.
    pub file_rename: Option<FileRename>,
}

/// A document that was open when a server was asked.
#[derive(Debug, Clone)]
struct Known {
    at: DocumentAt,
    path: Option<PathBuf>,
    /// The server had this text, from VYRON or from the disk.
    read: bool,
}

/// The texts a server had when it was asked: the places it answers with are
/// theirs. One that worked on an older text and does not say so is believed,
/// since nobody can know.
#[derive(Debug, Clone, Default)]
pub struct TextsRead {
    open: Vec<Known>,
    /// How many of the works that write files were over: what the others
    /// write came after.
    over: u64,
}

impl TextsRead {
    /// With the works that were over, and no document open.
    pub fn new(over: u64) -> Self {
        let open = Vec::new();
        Self { open, over }
    }

    /// Adds a document open; `read` when the server had its text.
    pub fn note(&mut self, doc: &Document, read: bool) {
        let (at, path) = (doc.at(), doc.path.clone());
        self.open.push(Known { at, path, read });
    }

    /// Whether the text of the document changed since.
    pub fn changed(&self, doc: &Document) -> bool {
        let at = doc.at();
        self.open.iter().any(|k| k.at.id == at.id && k.at != at)
    }

    /// Whether the document still has the text that was read.
    pub fn is_still(&self, doc: &Document) -> bool {
        let at = doc.at();
        self.open.iter().any(|known| known.read && known.at == at)
    }

    /// Whether the file at `path` still has it, in its document if it is
    /// open. `written` is the last work that wrote it.
    pub fn is_still_in(&self, path: &Path, doc: Option<&Document>, written: u64) -> bool {
        let known = |known: &Known| match doc {
            Some(doc) => known.at.id == doc.id,
            None => known.path.as_deref() == Some(path),
        };
        match doc {
            Some(doc) if self.open.iter().any(known) => self.is_still(doc),
            // Closed since, nobody knows with which text.
            None if self.open.iter().any(known) => false,
            // Opened since: it is the file as long as nothing changed it.
            Some(doc) if doc.buffer.version() != TextVersion::default() || doc.is_dirty() => false,
            _ => written <= self.over,
        }
    }
}

/// What a server wants to change.
#[derive(Debug, Clone)]
pub struct Wanted {
    /// How it counts the columns.
    pub enc: Encoding,
    /// The changes, by file.
    pub files: Vec<proto::FileEdits>,
    /// The texts they are for.
    pub read: TextsRead,
}

/// A file or a folder to rename once the servers said what refers to it.
pub struct FileRename {
    /// The path before.
    pub from: PathBuf,
    /// The path after.
    pub to: PathBuf,
    /// The servers not answered yet.
    pub waiting: usize,
    /// What they want to change.
    pub wanted: Vec<Wanted>,
    /// When the servers were asked: past a while, the rename goes on without them.
    pub since: std::time::Instant,
}

/// The most code lenses of a document resolved at once.
pub const LENSES_RESOLVED: usize = 200;

/// How long the servers have to answer before the file is renamed all the
/// same.
pub const WILL_RENAME_WAIT: std::time::Duration = std::time::Duration::from_secs(4);

impl LspState {
    /// A file waits for the servers before it is renamed.
    pub fn renaming_file(&self) -> bool {
        self.file_rename.is_some()
    }

    /// The errors and warnings of every file.
    pub fn counts(&self) -> (usize, usize) {
        let mut e = 0;
        let mut w = 0;
        for d in self.diagnostics.values().flatten() {
            match d.severity {
                Severity::Error => e += 1,
                Severity::Warning => w += 1,
                _ => {}
            }
        }
        (e, w)
    }

    /// Puts the problems of a file that a server found, or VYRON without one
    /// (none: no more), so that the marks of the editor follow. Those that
    /// extensions found stay.
    pub fn set_diagnostics(&mut self, path: PathBuf, mut list: Vec<Diagnostic>) {
        let before = self.diagnostics.remove(&path).unwrap_or_default();
        list.extend(before.into_iter().filter(|d| d.by.is_some()));
        self.now_has(path, list);
    }

    fn now_has(&mut self, path: PathBuf, list: Vec<Diagnostic>) {
        self.generation += 1;
        self.changed.insert(path.clone(), self.generation);
        if list.is_empty() {
            self.diagnostics.remove(&path);
        } else {
            self.diagnostics.insert(path, list);
        }
    }

    /// Puts what a command of an extension found, by file, in place of what it
    /// had found when it was last given the same document.
    pub fn found_by(&mut self, finder: Finder, found: HashMap<PathBuf, Vec<Diagnostic>>) {
        self.forget_found(|known| *known == finder);
        if found.is_empty() {
            return;
        }
        for (path, list) in found {
            let mut all = self.diagnostics.remove(&path).unwrap_or_default();
            all.extend(list.into_iter().map(|d| Diagnostic {
                by: Some(Box::new(finder.clone())),
                ..d
            }));
            self.now_has(path, all);
        }
        self.finders.push(finder);
    }

    /// Takes back what some commands of extensions found.
    pub fn forget_found(&mut self, gone: impl Fn(&Finder) -> bool) {
        if !self.finders.iter().any(&gone) {
            return;
        }
        self.finders.retain(|finder| !gone(finder));
        let is_gone = |d: &Diagnostic| d.by.as_deref().is_some_and(&gone);
        let files: Vec<PathBuf> = (self.diagnostics.iter())
            .filter(|(_, list)| list.iter().any(is_gone))
            .map(|(path, _)| path.clone())
            .collect();
        for path in files {
            let mut list = self.diagnostics.remove(&path).unwrap_or_default();
            list.retain(|d| !is_gone(d));
            self.now_has(path, list);
        }
    }

    /// How the places of a problem of a file are counted.
    pub fn counted(&self, path: &Path, d: &Diagnostic) -> Encoding {
        match d.by {
            Some(_) => Encoding::default(),
            None => (self.by_path.get(path))
                .and_then(|&s| self.servers.get(s))
                .map(Server::encoding)
                .unwrap_or_default(),
        }
    }

    /// Whether a running server serves a file (and formats it, if asked).
    pub fn serves(&self, path: &Path, formatting: bool) -> bool {
        self.by_path
            .get(path)
            .and_then(|&s| self.servers.get(s))
            .is_some_and(|s| {
                !matches!(s.state, ServerState::Failed(_)) && (!formatting || s.caps.formatting)
            })
    }
}

/// Applies edits to a text that is not open (a rename in another file).
pub fn apply_to_text(text: &str, edits: &[(Encoding, TextEdit)]) -> String {
    let mut starts = vec![0];
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    let offset = |p: Position, enc: Encoding| -> usize {
        let Some(&s) = starts.get(p.line) else {
            return text.len();
        };
        let end = starts.get(p.line + 1).copied().unwrap_or(text.len());
        let line = &text[s..end];
        let chars = enc.from_server(line, p.character);
        s + line
            .char_indices()
            .nth(chars)
            .map_or(line.len(), |(i, _)| i)
    };
    let mut spans: Vec<(usize, usize, &str)> = edits
        .iter()
        .map(|(enc, e)| {
            let (start, end) = (offset(e.range.start, *enc), offset(e.range.end, *enc));
            (start, end, e.text.as_str())
        })
        .collect();
    // From the end, and those of one place stay in their order.
    spans.sort_by_key(|s| (s.0, s.1));
    let mut out = text.to_owned();
    for (a, b, t) in spans.into_iter().rev() {
        if a <= b && b <= out.len() {
            out.replace_range(a..b, t);
        }
    }
    out
}

/// The edits of a server, as ranges of characters of the document.
pub fn doc_edits(doc: &Document, edits: &[TextEdit], enc: Encoding) -> Vec<(Range<usize>, String)> {
    edits
        .iter()
        .map(|e| {
            let a = from_lsp(doc, e.range.start, enc);
            let b = from_lsp(doc, e.range.end, enc);
            (a.min(b)..b.max(a), e.text.clone())
        })
        .collect()
}

/// The word around a character: letters, digits and `_`.
pub fn word_around(doc: &Document, at: usize) -> Range<usize> {
    let rope = doc.buffer.rope();
    let line = rope.char_to_line(at.min(rope.len_chars()));
    let start = rope.line_to_char(line);
    let chars: Vec<char> = rope.line(line).chars().collect();
    let column = at - start;
    match crate::matching::word_at(&chars, column) {
        Some((a, b)) => start + a..start + b,
        None => at..at,
    }
}

/// Where the word before the caret starts.
pub fn word_start(doc: &Document, caret: usize) -> usize {
    let rope = doc.buffer.rope();
    let mut at = caret;
    while at > 0
        && rope
            .char_at(at - 1)
            .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$')
    {
        at -= 1;
    }
    at
}

/// What changed from `old` to `new`, as one range: where it is in `old`, in
/// the units of the server, and the characters of `new` that replace it.
/// The pieces both texts share are skipped whole: it costs little, however
/// long the text, after a small change.
pub fn changed_range(old: &Rope, new: &Rope, encoding: Encoding) -> (proto::Range, usize, usize) {
    let shortest = old.len_chars().min(new.len_chars());
    let prefix = old.common_prefix(new).min(shortest);
    let suffix = old.common_suffix(new).min(shortest - prefix);
    let place = |at: usize| {
        let line = old.char_to_line(at);
        let start = old.line_to_char(line);
        let before = old.slice(start, at);
        proto::Position {
            line,
            character: encoding.to_server(&before, at - start),
        }
    };
    let range = proto::Range {
        start: place(prefix),
        end: place(old.len_chars() - suffix),
    };
    (range, prefix, new.len_chars() - suffix)
}

/// How well `query` matches `text`: lower is better; `None` if it does not.
pub fn score(text: &str, query: &str) -> Option<u32> {
    if query.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = text.chars().map(|c| c.to_ascii_lowercase()).collect();
    let q: Vec<char> = query.chars().map(|c| c.to_ascii_lowercase()).collect();
    if t.starts_with(&q) {
        // Same case is better still.
        return Some(if text.starts_with(query) { 0 } else { 1 });
    }
    // Letters in order; gaps cost.
    let mut i = 0;
    let mut cost = 10;
    let mut last = None;
    for c in &q {
        let found = t[i..].iter().position(|x| x == c)?;
        if let Some(l) = last
            && i + found != l + 1
        {
            cost += 3;
        }
        last = Some(i + found);
        i += found + 1;
    }
    Some(cost + i as u32 / 4)
}

/// The frame of the cards and lists that float over the editor.
pub fn popup_frame(colors: &Palette) -> Frame {
    Frame::new()
        .fill(colors.surface_alt)
        .stroke(Stroke::new(1.0, mix(colors.border, colors.text, 0.08)))
        .corner_radius(8)
        .inner_margin(Margin::same(8))
        .shadow(egui::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(70),
        })
}

/// Cuts a long text: a card is help at a glance, not a page.
pub fn shorten(text: &str, lines: usize, chars: usize) -> String {
    let mut out: String = text.lines().take(lines).collect::<Vec<_>>().join("\n");
    if out.chars().count() > chars {
        out = out.chars().take(chars).collect();
    }
    if out.len() < text.trim_end().len() {
        out.push_str(" …");
    }
    out
}

/// Draws the help of a server: paragraphs and code.
pub fn show_blocks(ui: &mut Ui, blocks: &[Block], colors: &Palette, font_size: f32) {
    // Cards cannot scroll (they take the size of what they show): long
    // help is cut, and the first blocks are the ones that matter.
    for (i, b) in blocks.iter().take(8).enumerate() {
        if i > 0 {
            ui.add_space(4.0);
        }
        match b {
            Block::Code(code) => {
                Frame::new()
                    .fill(mix(colors.surface_alt, colors.background, 0.6))
                    .corner_radius(5)
                    .inner_margin(Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(shorten(code, 18, 1600))
                                .font(FontId::monospace(font_size * 0.92))
                                .color(colors.text),
                        );
                    });
            }
            Block::Text(text) => {
                ui.label(
                    RichText::new(shorten(text, 14, 900))
                        .size(12.5)
                        .color(colors.text_muted),
                );
            }
            Block::Rule => {
                ui.separator();
            }
        }
    }
}

/// The colour of a kind of completion item.
pub fn kind_color(kind: u64, colors: &Palette) -> Color32 {
    match kind {
        2..=4 => colors.accent,
        5 | 10 | 20 => colors.info,
        6 | 12 | 21 => colors.success,
        7 | 8 | 13 | 22 | 25 => colors.warning,
        14 => colors.error,
        _ => colors.text_muted,
    }
}

/// A picture named in the code: itself, at most 320 × 220 and never
/// larger than it is, then its name, size, format and weight.
pub fn image_in_card(ui: &mut Ui, image: &CardImage, t: &Strings, colors: &Palette) {
    let name = image
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match (&image.read, &image.texture) {
        (Ok(read), Some(texture)) => {
            let size = texture.resolution_vec2();
            let k = (320.0 / size.x).min(220.0 / size.y).min(1.0);
            let shown = size * k;
            // A checkerboard behind: transparent parts stay visible.
            let (rect, _) = ui.allocate_exact_size(shown, Sense::hover());
            let painter = ui.painter_at(rect);
            let cell = 8.0;
            let (light, dark) = (Color32::from_gray(200), Color32::from_gray(160));
            let mut y = rect.top();
            let mut row = 0;
            while y < rect.bottom() {
                let mut x = rect.left();
                let mut col = row;
                while x < rect.right() {
                    let c = Rect::from_min_max(
                        pos2(x, y),
                        pos2((x + cell).min(rect.right()), (y + cell).min(rect.bottom())),
                    );
                    painter.rect_filled(c, 0.0, if col % 2 == 0 { light } else { dark });
                    x += cell;
                    col += 1;
                }
                y += cell;
                row += 1;
            }
            painter.image(
                texture.id(),
                rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            ui.label(
                RichText::new(format!(
                    "{name}  ·  {} × {}  ·  {}  ·  {}",
                    read.width,
                    read.height,
                    read.format,
                    t.size(read.bytes)
                ))
                .size(11.5)
                .color(colors.text_muted),
            );
            ui.label(
                RichText::new(t.term_open_hint)
                    .size(11.0)
                    .color(colors.text_muted),
            );
        }
        (Err(e), _) => {
            ui.label(
                RichText::new(vyron_core::i18n::fill(t.img_unreadable, &[&name, e]))
                    .size(12.0)
                    .color(colors.text_muted),
            );
        }
        _ => {
            vyron_panel::spinner::spinner(ui);
        }
    }
}

/// The lines shown before the definition, and from it.
pub const PEEK_BEFORE: usize = 3;

/// The lines shown from the definition on.
pub const PEEK_AFTER: usize = 22;

/// "This program is needed first", with a link to get it.
pub fn tool_needed(ui: &mut Ui, t: &Strings, colors: &Palette, tool: &str) {
    ui.label(
        RichText::new(format!(
            "{}  {}",
            icons::WARNING,
            fill(t.lsp_needs_tool, &[&tool])
        ))
        .size(12.0)
        .color(colors.warning),
    );
    if let Some(page) = servers::tool_page(tool) {
        ui.hyperlink_to(
            RichText::new(fill(t.lsp_get_tool, &[&tool])).size(12.0),
            page,
        );
    }
}

/// Past this many characters, a server is asked about the lines shown and
/// some around them only: its answer for a whole big file (the colors of
/// every name, the hints of every line) would weigh gigabytes once read.
pub const WINDOW_FROM: usize = 1_000_000;

/// The lines asked before and after those shown, on a big file.
pub const WINDOW_AROUND: usize = 300;

/// The lines a server is asked about for a document: all of them (None),
/// or, on a big file, those shown and some around.
pub fn window(doc: &Document) -> Option<Range<usize>> {
    let rope = doc.buffer.rope();
    if rope.len_chars() <= WINDOW_FROM {
        return None;
    }
    let shown = &doc.view.shown;
    let lines = rope.len_lines();
    let start = shown.start.saturating_sub(WINDOW_AROUND).min(lines);
    let end = shown
        .end
        .max(shown.start + 1)
        .saturating_add(WINDOW_AROUND)
        .min(lines);
    Some(start..end.max(start))
}

/// Whether what was asked for `have` (None: the whole text) holds the lines
/// shown.
pub fn covers(have: Option<&Range<usize>>, shown: &Range<usize>) -> bool {
    have.is_none_or(|h| h.start <= shown.start && shown.end <= h.end)
}

/// The place of lines in a text, for a server: from the start of the first
/// to the start of the one after the last, or the end of the text.
pub fn lines_range(rope: &Rope, lines: Range<usize>, enc: Encoding) -> proto::Range {
    let count = rope.len_lines();
    let start = proto::Position {
        line: lines.start.min(count.saturating_sub(1)),
        character: 0,
    };
    let end = if lines.end < count {
        proto::Position {
            line: lines.end,
            character: 0,
        }
    } else {
        let last = count.saturating_sub(1);
        let text = rope.line(last);
        proto::Position {
            line: last,
            character: enc.to_server(&text, text.chars().count()),
        }
    };
    proto::Range { start, end }
}

/// The text of the line before the caret, at most [`LONG_LINE`] characters
/// of it: on a line of millions (a minified file), what is typed is near.
///
/// [`LONG_LINE`]: vyron_highlight::LONG_LINE
pub fn line_before(rope: &vyron_editor::Rope, caret: usize) -> String {
    let line_start = rope.line_to_char(rope.char_to_line(caret));
    let from = line_start.max(caret.saturating_sub(vyron_highlight::LONG_LINE));
    rope.slice(from, caret).to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_end_of_a_very_long_line_is_read_before_the_caret() {
        let short = vyron_editor::Rope::from("a\nlet p = \"./src/ma");
        assert_eq!(line_before(&short, short.len_chars()), "let p = \"./src/ma");
        let long: String = "x".repeat(200_000) + " \"./src/ma";
        let rope = vyron_editor::Rope::from(long.as_str());
        let before = line_before(&rope, rope.len_chars());
        assert_eq!(before.chars().count(), vyron_highlight::LONG_LINE);
        assert_eq!(vyron_core::paths::typed(&before), Some("./src/ma"));
    }

    use super::*;

    #[test]
    fn scores() {
        assert_eq!(score("println", "pri"), Some(0));
        assert_eq!(score("Println", "pri"), Some(1));
        assert!(score("print_line", "pln").is_some());
        assert_eq!(score("abc", "x"), None);
        assert!(score("to_string", "ts").unwrap() > score("to_string", "to").unwrap());
    }

    #[test]
    fn edits_in_files_not_open() {
        let edits = vec![
            TextEdit {
                range: proto::Range {
                    start: Position {
                        line: 1,
                        character: 4,
                    },
                    end: Position {
                        line: 1,
                        character: 5,
                    },
                },
                text: "total".into(),
            },
            TextEdit {
                range: proto::Range {
                    start: Position {
                        line: 0,
                        character: 2,
                    },
                    end: Position {
                        line: 0,
                        character: 3,
                    },
                },
                text: "total".into(),
            },
        ];
        let edits: Vec<_> = (edits.into_iter())
            .map(|edit| (Encoding::Utf16, edit))
            .collect();
        let out = apply_to_text("é a\nlet a = 1;\n", &edits);
        assert_eq!(out, "é total\nlet total = 1;\n");
    }

    /// Two lines put at one place stay in the order the server gave them.
    #[test]
    fn what_goes_at_one_place_stays_in_order() {
        let at = Position {
            line: 1,
            character: 0,
        };
        let line = |text: &str| {
            let range = proto::Range { start: at, end: at };
            let text = text.to_owned();
            (Encoding::Utf16, TextEdit { range, text })
        };
        let out = apply_to_text("one\nfour\n", &[line("two\n"), line("three\n")]);
        assert_eq!(out, "one\ntwo\nthree\nfour\n");
    }
}
