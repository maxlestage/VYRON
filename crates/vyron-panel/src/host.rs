//! What a tool asks of the window it lives in.

use crate::ai_job::{AboutFile, AiJob};
use crate::look::Palette;
use crate::servers::Server;
use crate::unread::Unread;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use vyron_container::Rooms;
use vyron_core::checks::Checks;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_core::paths::{name_of, real};
use vyron_core::process::Runs;
use vyron_core::{Language, Strings};
use vyron_filesystem::projects::Known;
use vyron_filesystem::{By, Changes, Door, Exclude};
use vyron_filesystem::{DocumentId, TextVersion};

/// An agent in the project: at work, or whose changes wait to be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtWork {
    /// Its conversation.
    pub id: u64,
    /// What it was asked, in a line.
    pub about: String,
    /// Where it is, in words.
    pub state: String,
    /// The files it changes, and the one it is at: from the root.
    pub files: Vec<PathBuf>,
}

/// A function of the project, and what was measured of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Slow {
    /// Its name, with that of what it belongs to.
    pub name: String,
    /// Its file, from the root.
    pub file: PathBuf,
    /// Its first line, from 1.
    pub line: usize,
    /// Its part of all, in hundredths.
    pub part: f32,
    /// The same, as it is written.
    pub share: String,
    /// Whether that is memory, rather than time.
    pub memory: bool,
    /// The command it was measured in.
    pub command: String,
}

/// A place in the window of a tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Window {
    /// A step of a workflow of the project, by their ids.
    Step {
        /// The workflow.
        workflow: String,
        /// Its step.
        step: String,
    },
    /// Files that a step made, by the id of their version.
    Kept(String),
    /// The terminal of the project, not a tool: one is opened when there is
    /// none where the project is.
    Terminal,
    /// A job of the CI.
    Job {
        /// The file it is written in, from the root.
        file: PathBuf,
        /// Its id.
        job: String,
    },
}

/// What the versions of the languages say of a work about to start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Versions {
    /// Those the project asks for are here, or the person goes on without.
    #[default]
    Good,
    /// They are looked at, or the person is asked: to ask again at the next
    /// frame.
    Wait,
    /// The person does not start it.
    No,
}

/// The window of VYRON, as a tool sees it: its texts, its messages, the
/// model of the settings, a file to pick, a new document to open.
pub trait Host {
    /// The texts of the interface, in the language of the settings.
    fn strings(&self) -> &'static Strings;
    /// Says something in the status bar and the log.
    fn say(&mut self, level: Level, text: String);
    /// Asks the model of the settings one question.
    fn ask_ai(&mut self, system: &str, question: String) -> AiJob;
    /// Asks it about some lines of a file.
    fn ask_ai_about(&mut self, system: &str, question: AboutFile) -> AiJob;
    /// A file the person picks, from the project when one is open.
    fn pick_file(&mut self) -> Option<PathBuf>;
    /// Opens a new document holding this text.
    fn open_scratch(&mut self, text: &str, language: Language);
    /// What wakes the window when work done elsewhere has something to show.
    fn repaint(&self) -> Arc<OnceLock<egui::Context>>;
    /// How the window shows an answer of the model (its Markdown).
    fn answer_view(&self) -> AnswerView;
    /// How the window shows Markdown.
    fn markdown_view(&self) -> MarkdownView;
    /// How the window colours code.
    fn code_view(&self) -> CodeView;
    /// The folder of the project, when one is open.
    fn root(&self) -> Option<PathBuf>;
    /// The file of the document shown, if it has one.
    fn active_path(&self) -> Option<PathBuf>;
    /// Where VYRON keeps a file of its own, beside its state; `None`
    /// when it keeps no files (as in the tests).
    fn kept_file(&self, name: &str) -> Option<PathBuf>;
    /// The program of VYRON that puts up a wall around a command; `None`
    /// where this computer has none.
    fn wall(&self) -> Option<PathBuf>;
    /// The commands of the extensions that a step of a workflow can run on
    /// the project at `root`.
    fn checks(&mut self, root: &Path) -> Option<Arc<dyn Checks>>;
    /// Which project a folder is: what is kept of it is named after its
    /// identity. It is looked for on a thread, and may be known later.
    fn project(&self, root: &Path) -> Known;
    /// The same, looked at again: another folder can have been put there. For
    /// what is about to be kept or read, once, and not at each frame.
    fn project_now(&mut self, root: &Path) -> Known;
    /// Whether the Work Journal stopped writing down what is done.
    fn journal_paused(&self) -> bool;
    /// Pauses the Work Journal, or lets it write again (kept for the next
    /// sessions).
    fn set_journal_paused(&mut self, paused: bool);
    /// The patterns of the files the settings leave out.
    fn excluded(&self) -> Vec<String>;
    /// The same, ready to match paths.
    fn exclude(&self) -> Arc<Exclude>;
    /// What a reading of the project leaves out now: the files that are only
    /// online. A tool keeps it with what it reads.
    fn unread(&self) -> Unread;
    /// Whether the project is whole on this computer, with its own
    /// repository: neither a light copy of one online nor one of another
    /// computer.
    fn is_whole(&self) -> bool;
    /// Whether something of this path is only online: nothing is written at
    /// its place, and the window says why.
    fn keeps_from_writing(&mut self, path: &Path) -> bool;
    /// Opens a folder as the project.
    fn open_project(&mut self, folder: PathBuf);
    /// Opens a file at a line and column (counted from 0).
    fn open_file(&mut self, path: PathBuf, line: usize, column: usize);
    /// Opens a file where its caret was, or a folder as the project.
    fn open_path(&mut self, path: PathBuf);
    /// The text selected in the document shown, when some is.
    fn selected_text(&self) -> Option<String>;
    /// The whole text of the document shown.
    fn document_text(&self) -> Option<String>;
    /// The language of the document shown.
    fn active_language(&self) -> Option<Language>;
    /// The name of the tab of the document shown.
    fn active_title(&self) -> Option<String>;
    /// Opens the search bar of the document shown with this search.
    fn find_in_file(&mut self, query: String, regex: bool, case_sensitive: bool);
    /// Gives the keyboard back to the editor.
    fn focus_editor(&mut self);
    /// The id and the version of the text of the document open on
    /// `path`, when one is.
    fn document_version(&self, path: &Path) -> Option<(DocumentId, TextVersion)>;
    /// The text of the document open on `path`, when one is.
    fn document_text_of(&self, path: &Path) -> Option<String>;
    /// Puts `text` into the document open on `path` as one step that undo
    /// takes back, and shows it; `false` when no document is open on it.
    fn replace_document_text(&mut self, path: &Path, text: &str) -> bool;
    /// The Git repository of the project, when it has one.
    fn git_repo(&self) -> Option<vyron_git::Repo>;
    /// Why Git is not read in the project, though it has some: nobody
    /// trusted its folder yet. A tool that finds no Git says it instead of
    /// saying that there is none.
    fn git_waits(&self) -> Option<String>;
    /// What gives the folders Git ignores under a folder. It runs Git: call
    /// it on a thread.
    fn ignored_folders(&self) -> fn(&Path) -> Vec<PathBuf>;
    /// The folder of the saves kept on this computer, when the settings
    /// keep them.
    fn history_dir(&self) -> Option<PathBuf>;
    /// The folder of the copies of what the agent changes, when VYRON keeps
    /// files.
    fn copies_dir(&self) -> Option<PathBuf>;
    /// The folder of the journal of what the AI did, when VYRON keeps files.
    fn ai_journal_dir(&self) -> Option<PathBuf>;
    /// The server where `remote`, the address Git has of the project, is;
    /// none when it is not one on the web. The token of the account VYRON has
    /// there goes to this server only.
    fn server_of(&self, remote: &str) -> Option<Server>;
    /// Opens the window where the person connects their account of `server`.
    fn connect_account(&mut self, server: &Server);
    /// The part of the keychain that holds the keys of the workflows.
    fn workflow_keys(&self) -> vyron_settings::Drawer;
    /// The part of the keychain that holds the keys of this computer on the
    /// servers of teams.
    fn team_keys(&self) -> vyron_settings::Drawer;
    /// How many times the notes of the project (Project Memory) changed since
    /// VYRON opened; none when they cannot be read, or without a project.
    fn notes_changed(&self) -> Option<u64>;
    /// Those notes, as their file has them.
    fn notes(&self) -> Option<String>;
    /// Puts notes that came from the others with those of the project: `read`
    /// is what was put together with them, so that what the person wrote
    /// meanwhile stays. False when nothing could be written.
    fn take_notes(&mut self, read: &str, now: &str) -> bool;
    /// Where the person wants a file of this name saved, from the project
    /// when one is open. None too where nothing can be written: the reason is
    /// said.
    fn save_place(&mut self, name: &str) -> Option<PathBuf>;
    /// Whether a file is open with changes not saved yet.
    fn is_unsaved(&self, path: &Path) -> bool;
    /// The door of the project at `root`, for a tool that writes files in it.
    fn door(&self, root: &Path) -> Door;
    /// Tells the window what was written: all those who show it follow, once
    /// the tool is done.
    fn changed(&mut self, changes: Changes);
    /// Writes one file of the project, and tells it.
    fn write(&mut self, root: &Path, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        let mut door = self.door(root);
        let done = door.write(path, bytes, None);
        self.changed(door.close());
        done
    }
    /// A program run for the project at `root` is over: what it wrote is
    /// followed, and how it ended is said, by the name of its project when
    /// another one is shown. One that had to stop has nothing to say.
    fn run_over(&mut self, root: &Path, said: Option<(Level, String)>) {
        self.changed(Changes::anything_in(By::Tool, real(root)));
        let Some((level, mut text)) = said else {
            return;
        };
        if self.root().as_deref() != Some(root) {
            text = fill(self.strings().in_project, &[&name_of(root), &text]);
        }
        self.say(level, text);
        self.work_ended(root, matches!(level, Level::Warn | Level::Error));
    }
    /// What a person who is in another window is told of that end.
    fn work_ended(&mut self, _root: &Path, _failed: bool) {}
    /// Whether the code that `place` (a folder, or a file) holds may run:
    /// not while the person has not trusted its folder. When it may not,
    /// the window says so, and how to trust it. A tool asks before it runs
    /// a program for the project.
    fn may_run(&mut self, place: &Path) -> bool;
    /// Whether nothing of `place` may run, without a word: for what the person
    /// did not ask at this moment.
    fn is_held(&self, place: &Path) -> bool;
    /// Whether what is measured for the project `left` goes on: the person goes
    /// to another one. Not when they close its folder, nor when it can be
    /// taken away or is not trusted any more.
    fn goes_on(&self, left: &Path) -> bool;
    /// What the window runs at this moment. A tool that runs a program for the
    /// project takes its place in it, and keeps it until the end.
    fn runs(&self) -> Runs;
    /// The development containers that were joined. None where they cannot see
    /// the project open: it is not whole on this computer.
    fn rooms(&self) -> Option<Rooms>;
    /// A task as the person chose to build the project: in Release, or not.
    fn as_built(&self, task: &vyron_filesystem::tasks::Task) -> vyron_filesystem::tasks::Task {
        task.clone()
    }
    /// Whether the versions of the languages that the project in `root` asks
    /// for are here, for these commands, each in its folder from there. A
    /// tool asks before it starts them, again as long as it must wait: one
    /// that is missing is told before the failure.
    fn versions(&mut self, _root: &Path, _commands: &[(PathBuf, String)]) -> Versions {
        Versions::Good
    }
    /// Runs a command in a new tab of the terminal, unless the folder open
    /// is not trusted: the window then says so.
    fn run_in_terminal(&mut self, title: String, command: String);
    /// The same for several that go on while they succeed, from `folder`, and
    /// on this computer even when the project has joined a container: for what
    /// needs the accounts of the person. Gives whether they started.
    fn run_here_in_terminal(&mut self, folder: &Path, title: String, commands: &[String]) -> bool;
    /// Sends the HTTP request under the caret of the document shown.
    fn send_http_at_caret(&mut self);
    /// The agents at work in the project, and those whose changes wait for
    /// the person.
    fn agents(&self) -> Vec<AtWork>;
    /// Shows the conversation of one.
    fn show_agent(&mut self, id: u64);
    /// The functions of the project that were measured, the one that costs
    /// the most first.
    fn slow(&self) -> Vec<Slow>;
    /// Shows a place in the window of another tool.
    fn show_window(&mut self, to: Window);
}

/// Draws an answer of the model.
pub type AnswerView = fn(&mut egui::Ui, &AiJob, &'static Strings, &Palette);

/// Draws Markdown.
pub type MarkdownView = fn(&mut egui::Ui, &str, &'static Strings, &Palette);

/// Colours code: its text, its language, the size of its letters.
pub type CodeView = fn(&str, Option<Language>, f32, &Palette) -> egui::text::LayoutJob;
