//! The languages of the interface: French, English and Spanish.
//!
//! Every text of the interface lives here, once per language. A text with
//! holes takes its values in order: `fill("Ln {}, Col {}", &[3, 14])`.

use crate::CommandId;
use serde::{Deserialize, Serialize};

/// A language of the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    /// Français.
    Fr,
    /// English.
    #[default]
    En,
    /// Español.
    Es,
}

impl Locale {
    /// Every language of the interface.
    pub const ALL: [Locale; 3] = [Locale::Fr, Locale::En, Locale::Es];

    /// The language of the system, from `LC_ALL`, `LC_MESSAGES` or `LANG`;
    /// English when it is none of the three.
    pub fn from_env() -> Locale {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .find(|v| !v.is_empty())
            .map(|v| Locale::from_tag(&v))
            .unwrap_or_default()
    }

    /// The language of a tag such as `fr_FR.UTF-8` or `es-ES`.
    pub fn from_tag(tag: &str) -> Locale {
        match tag.get(..2).map(str::to_ascii_lowercase).as_deref() {
            Some("fr") => Locale::Fr,
            Some("es") => Locale::Es,
            _ => Locale::En,
        }
    }

    /// The name of the language, in itself.
    pub fn native_name(self) -> &'static str {
        match self {
            Locale::Fr => "Français",
            Locale::En => "English",
            Locale::Es => "Español",
        }
    }

    /// The texts of the interface in this language.
    pub fn strings(self) -> &'static Strings {
        match self {
            Locale::Fr => &FR,
            Locale::En => &EN,
            Locale::Es => &ES,
        }
    }
}

/// Puts the values in the holes (`{}`) of a text, in order.
pub fn fill(template: &str, values: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut values = values.iter();
    let mut rest = template;
    while let Some(i) = rest.find("{}") {
        out.push_str(&rest[..i]);
        match values.next() {
            Some(v) => out.push_str(&v.to_string()),
            None => out.push_str("{}"),
        }
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

/// Every text of the interface, in one language.
#[derive(Debug)]
#[allow(missing_docs)]
pub struct Strings {
    // Menus.
    pub menu_file: &'static str,
    pub menu_edit: &'static str,
    pub menu_view: &'static str,
    pub menu_help: &'static str,
    pub recent_menu: &'static str,
    /// The title of each command, in the order of [`CommandId::ALL`].
    pub commands: [&'static str; 77],

    // The places of the window.
    pub explorer: &'static str,
    pub search: &'static str,
    pub git: &'static str,
    pub extensions: &'static str,
    pub projects: &'static str,
    pub ai: &'static str,
    pub docs: &'static str,
    pub inspector: &'static str,
    pub tools: &'static str,
    pub terminal: &'static str,
    pub problems: &'static str,
    pub debug: &'static str,
    pub output: &'static str,
    /// "Comes with phase {}: {}".
    pub coming_in_phase: &'static str,
    pub phase_names: [&'static str; 10],

    // Welcome.
    pub welcome_start: &'static str,
    pub welcome_recent: &'static str,
    pub welcome_no_recent: &'static str,
    pub welcome_shortcuts: &'static str,
    pub welcome_phase: &'static str,

    // Explorer.
    pub no_folder: &'static str,
    pub empty_folder: &'static str,
    pub loading: &'static str,
    pub collapse_all: &'static str,

    // Documents.
    pub untitled: &'static str,
    /// "{} has changes that are not saved."
    pub unsaved_text: &'static str,
    pub unsaved_title: &'static str,
    /// "{} documents have changes that are not saved."
    pub unsaved_many: &'static str,
    pub save: &'static str,
    pub dont_save: &'static str,
    pub cancel: &'static str,
    pub close: &'static str,

    // Status bar.
    /// "Ln {}, Col {}".
    pub line_col: &'static str,
    /// "{} selected".
    pub selected: &'static str,
    /// "Spaces: {}".
    pub spaces: &'static str,
    /// "Tab size: {}".
    pub tab_size_status: &'static str,
    pub no_branch: &'static str,
    pub ready: &'static str,

    // Messages.
    /// "{} is too large to open ({} MB, the limit is {} MB)."
    pub file_too_large: &'static str,
    /// "{} looks like a binary file: VYRON does not open it as text."
    pub file_binary: &'static str,
    /// "Could not read {}: {}"
    pub file_error: &'static str,
    /// "Could not save {}: {}"
    pub save_error: &'static str,
    /// "{} saved."
    pub saved: &'static str,
    /// "Some characters of {} were not valid: they were replaced."
    pub file_lossy: &'static str,
    pub settings_reloaded: &'static str,
    /// "The settings have a problem: {}"
    pub settings_problem: &'static str,

    // Preferences.
    pub settings_title: &'static str,
    pub appearance: &'static str,
    pub theme: &'static str,
    pub themes_all: &'static str,
    pub themes_dark: &'static str,
    pub themes_light: &'static str,
    /// Under the tagline: {} is the key of the guide.
    pub welcome_guide: &'static str,
    /// Title of the guide.
    pub guide_title: &'static str,
    /// Hint of the search field.
    pub guide_search: &'static str,
    /// Button: run the command.
    pub guide_try: &'static str,
    /// No shortcut.
    pub guide_no_key: &'static str,
    /// No command matches.
    pub guide_nothing: &'static str,
    /// How to change shortcuts.
    pub guide_keys_note: &'static str,
    /// Status bar: {} opens the help.
    pub guide_help_hint: &'static str,
    /// Button on the welcome screen.
    pub guide_open: &'static str,
    /// Button: other tips.
    pub guide_more_tips: &'static str,
    /// Topic.
    pub gt_start: &'static str,
    /// Topic.
    pub gt_write: &'static str,
    /// Topic.
    pub gt_carets: &'static str,
    /// Topic.
    pub gt_search: &'static str,
    /// Topic.
    pub gt_lsp: &'static str,
    /// Topic.
    pub gt_git: &'static str,
    /// Topic.
    pub gt_terminal: &'static str,
    /// Topic.
    pub gt_comfort: &'static str,
    /// Topic.
    pub gt_all: &'static str,
    /// Intro.
    pub gi_start: &'static str,
    /// Intro.
    pub gi_write: &'static str,
    /// Intro.
    pub gi_carets: &'static str,
    /// Intro.
    pub gi_search: &'static str,
    /// Intro.
    pub gi_lsp: &'static str,
    /// Intro.
    pub gi_git: &'static str,
    /// Intro.
    pub gi_terminal: &'static str,
    /// Intro.
    pub gi_comfort: &'static str,
    /// Tip.
    pub tip_lsp: &'static str,
    /// Tip.
    pub tip_rename: &'static str,
    /// Tip.
    pub tip_carets: &'static str,
    /// Tip.
    pub tip_goto: &'static str,
    /// Tip.
    pub tip_terminal: &'static str,
    /// Tip.
    pub tip_git: &'static str,
    /// Tip.
    pub tip_problems: &'static str,
    /// Tip.
    pub tip_lines: &'static str,
    /// Tip.
    pub tip_guide: &'static str,
    /// Message: {} changes in this file.
    pub lsp_renamed_one: &'static str,
    /// Setting: problems at the end of the line.
    pub l_inline_problems: &'static str,
    /// Setting: open again the folder and the files of last time.
    pub l_restore_session: &'static str,
    /// What it does.
    pub d_restore_session: &'static str,
    /// Its description.
    pub d_inline_problems: &'static str,
    /// {} server cannot format.
    pub lsp_cannot_format: &'static str,
    /// Hint under a card opened with the keyboard.
    pub lsp_card_hint: &'static str,
    /// Button.
    pub lsp_copy: &'static str,
    /// Spoken label: {} errors, {} warnings.
    pub lsp_counts: &'static str,
    /// Tooltip of the counts.
    pub lsp_counts_help: &'static str,
    /// Title of a list of definitions.
    pub lsp_definitions: &'static str,
    /// The server stopped.
    pub lsp_failed: &'static str,
    /// Message.
    pub lsp_formatted: &'static str,
    /// Message.
    pub lsp_formatted_nothing: &'static str,
    /// Keys of the language features.
    pub lsp_keys: &'static str,
    /// Waiting for the server.
    pub lsp_loading: &'static str,
    /// Under the completion list.
    pub lsp_menu_hint: &'static str,
    /// Title: no server for {}.
    pub lsp_missing_title: &'static str,
    /// Message.
    pub lsp_no_definition: &'static str,
    /// Message.
    pub lsp_no_problem_here: &'static str,
    /// Message.
    pub lsp_no_references: &'static str,
    /// Link.
    pub lsp_page: &'static str,
    /// Under a list of places.
    pub lsp_places_hint: &'static str,
    /// Under no problems.
    pub lsp_problems_help: &'static str,
    /// Title: uses of {} ({}).
    pub lsp_references_of: &'static str,
    /// Under the rename field.
    pub lsp_rename_hint: &'static str,
    /// Message.
    pub lsp_rename_nothing: &'static str,
    /// Title of the rename field.
    pub lsp_rename_title: &'static str,
    /// Message: {} changes in {} files.
    pub lsp_renamed: &'static str,
    /// Button.
    pub lsp_restart: &'static str,
    /// Message.
    pub lsp_restarted: &'static str,
    /// Button.
    pub lsp_retry: &'static str,
    /// The folder of the project: {}.
    pub lsp_root: &'static str,
    /// Button.
    pub lsp_run_in_terminal: &'static str,
    /// When there is no command.
    pub lsp_see_page: &'static str,
    /// Title: {} server for {}.
    pub lsp_server_of: &'static str,
    /// Message: {} is starting.
    pub lsp_starting: &'static str,
    /// Tooltip.
    pub lsp_status_busy: &'static str,
    /// Status: no server for {}.
    pub lsp_status_missing: &'static str,
    /// Tooltip.
    pub lsp_status_missing_help: &'static str,
    /// Tooltip.
    pub lsp_status_ready: &'static str,
    /// Message.
    pub lsp_still_missing: &'static str,
    /// Message.
    pub lsp_unsupported: &'static str,
    /// What a language server is.
    pub lsp_what: &'static str,
    /// Button: another terminal.
    pub term_new: &'static str,
    /// Button: closes the terminal shown.
    pub term_kill: &'static str,
    /// Button: empties the screen.
    pub term_clear: &'static str,
    /// Button: shows the help of the terminal.
    pub term_help_button: &'static str,
    /// Title of the help of the terminal.
    pub term_help_title: &'static str,
    /// The help of the terminal, one line per point.
    pub term_help: &'static str,
    /// While the shell starts.
    pub term_starting: &'static str,
    /// The shell could not start; {} is the reason.
    pub term_failed: &'static str,
    /// What to check when the shell does not start.
    pub term_failed_help: &'static str,
    /// Button: start the shell again.
    pub term_retry: &'static str,
    /// The shell ended; {} is its code.
    pub term_exited: &'static str,
    /// The shell ended, without a code.
    pub term_exited_plain: &'static str,
    /// What to do after the shell ended.
    pub term_restart_hint: &'static str,
    /// Button: start a new shell in the same tab.
    pub term_restart: &'static str,
    /// Menu: copy the selection of the terminal.
    pub term_copy: &'static str,
    /// Menu: how to paste in the terminal.
    pub term_paste_hint: &'static str,
    /// Tooltip on a link of the terminal.
    pub term_open_hint: &'static str,
    /// A path of the terminal that is not a file; {} is the path.
    pub term_not_found: &'static str,
    /// Button: back to the last lines; {} is how many lines up.
    pub term_bottom: &'static str,
    /// No terminal is open.
    pub term_none: &'static str,
    /// How to open one.
    pub term_none_help: &'static str,
    /// Button: open a terminal.
    pub term_open: &'static str,
    /// The tasks of the project, as a menu of the palette.
    pub tasks: &'static str,
    /// The field of the list of the tasks.
    pub tasks_hint: &'static str,
    /// Before the tasks of `.vyron/tasks.toml`, in place of `cargo`, `npm`…
    pub tasks_yours: &'static str,
    /// Tasks asked for with no folder open.
    pub tasks_no_folder: &'static str,
    /// No task found, and where they are looked for.
    pub tasks_none: &'static str,
    /// The project has no build task.
    pub tasks_no_build: &'static str,
    /// The project has no test task.
    pub tasks_no_test: &'static str,
    /// "{} could not be read: {}": the file of the tasks, the problem.
    pub tasks_file_problem: &'static str,
    /// Run selection without a document.
    pub term_nothing_to_run: &'static str,
    /// The tip of the branch in the status bar.
    pub git_status_help: &'static str,
    /// Git view without a folder.
    pub git_no_folder: &'static str,
    /// Git is not installed.
    pub git_missing: &'static str,
    /// How to get Git.
    pub git_missing_help: &'static str,
    /// Reading the repository.
    pub git_reading: &'static str,
    /// The folder is not a repository.
    pub git_not_repo: &'static str,
    /// What a repository is.
    pub git_not_repo_help: &'static str,
    /// Initialize a repository.
    pub git_init: &'static str,
    /// What git init does.
    pub git_init_help: &'static str,
    /// The repository was made.
    pub git_initialized: &'static str,
    /// "Follows {}: {} to send, {} to receive".
    pub git_upstream: &'static str,
    /// The branch follows no remote.
    pub git_no_upstream: &'static str,
    /// Refresh.
    pub git_refresh: &'static str,
    /// The title of the help.
    pub git_help_title: &'static str,
    /// The help of the Git view.
    pub git_help: &'static str,
    /// The hint of the commit message.
    pub git_message_hint: &'static str,
    /// Help on the commit message.
    pub git_message_help: &'static str,
    /// Commit.
    pub git_commit: &'static str,
    /// Commit every change.
    pub git_commit_all: &'static str,
    /// What Commit does.
    pub git_commit_help: &'static str,
    /// What Commit all does.
    pub git_commit_all_help: &'static str,
    /// Amend the last commit.
    pub git_amend: &'static str,
    /// What amending does.
    pub git_amend_help: &'static str,
    /// Amending without a message.
    pub git_amend_keep: &'static str,
    /// Nothing to commit.
    pub git_clean: &'static str,
    /// The commit needs a message.
    pub git_message_empty: &'static str,
    /// "Git: {}" after an action.
    pub git_done: &'static str,
    /// "Git failed: {}".
    pub git_failed: &'static str,
    /// Staged changes.
    pub git_staged: &'static str,
    /// What staged means.
    pub git_staged_help: &'static str,
    /// Changes.
    pub git_changes: &'static str,
    /// What the changes are.
    pub git_changes_help: &'static str,
    /// Stage a file.
    pub git_stage: &'static str,
    /// Stage every file.
    pub git_stage_all: &'static str,
    /// Unstage a file.
    pub git_unstage: &'static str,
    /// Unstage every file.
    pub git_unstage_all: &'static str,
    /// Discard the changes of a file.
    pub git_discard: &'static str,
    /// The tip of a file of the Git view.
    pub git_file_help: &'static str,
    /// "Discard the changes of {}?"
    pub git_discard_question: &'static str,
    /// What discarding loses.
    pub git_discard_warning: &'static str,
    /// The button that discards.
    pub git_discard_yes: &'static str,
    /// A modified file.
    pub change_modified: &'static str,
    /// An added file.
    pub change_added: &'static str,
    /// A deleted file.
    pub change_deleted: &'static str,
    /// A renamed file.
    pub change_renamed: &'static str,
    /// A copied file.
    pub change_copied: &'static str,
    /// A file whose kind changed.
    pub change_type: &'static str,
    /// A new file.
    pub change_untracked: &'static str,
    /// A file in conflict.
    pub change_conflict: &'static str,
    /// "Changes: {}".
    pub diff_title: &'static str,
    /// How to read a diff.
    pub diff_help: &'static str,
    /// No differences.
    pub diff_none: &'static str,
    /// Open the file.
    pub diff_open_file: &'static str,
    /// "{} lines alike".
    pub diff_skipped: &'static str,
    /// "{} added lines".
    pub hunk_added: &'static str,
    /// "{} modified lines".
    pub hunk_modified: &'static str,
    /// "{} deleted lines".
    pub hunk_deleted: &'static str,
    /// Before the old lines.
    pub hunk_was: &'static str,
    /// Revert a block.
    pub hunk_revert: &'static str,
    /// What reverting does.
    pub hunk_revert_help: &'static str,
    /// See the file's diff.
    pub hunk_diff: &'static str,
    /// Keys of the changes.
    pub hunk_keys: &'static str,
    /// The tip of the margin markers.
    pub gutter_help: &'static str,
    /// The Selection menu.
    pub menu_selection: &'static str,
    /// How to add carets with the mouse.
    pub carets_mouse_help: &'static str,
    /// "{} carets", in the status bar.
    pub carets: &'static str,
    /// The category of the commands that go somewhere.
    pub menu_go: &'static str,
    /// The field of the search bar.
    pub find_hint: &'static str,
    /// The field of the replacement.
    pub replace_hint: &'static str,
    /// The option: a and A differ.
    pub match_case: &'static str,
    /// The option: whole words only.
    pub whole_word: &'static str,
    /// The button to the previous match.
    pub previous_match: &'static str,
    /// The button to the next match.
    pub next_match: &'static str,
    /// The button that replaces one match.
    pub replace_one: &'static str,
    /// The button that replaces every match.
    pub replace_all: &'static str,
    /// The button that shows the field of the replacement.
    pub show_replace: &'static str,
    /// No match.
    pub no_matches: &'static str,
    /// The current match, of how many.
    pub match_count: &'static str,
    /// How many matches were replaced.
    pub replaced: &'static str,
    /// The field of Go to File.
    pub files_hint: &'static str,
    /// While the files of the project are listed.
    pub files_loading: &'static str,
    /// Go to File with no project open.
    pub files_no_folder: &'static str,
    /// The field of Go to Line, with the number of lines.
    pub line_hint: &'static str,
    /// The choice of Go to Line.
    pub go_to_line: &'static str,
    /// The field of the search in the project.
    pub project_search_hint: &'static str,
    /// How many matches, in how many files.
    pub search_results: &'static str,
    /// While the project is searched.
    pub search_running: &'static str,
    /// When the search stopped at its limit.
    pub search_truncated: &'static str,
    /// Before anything is typed.
    pub search_empty: &'static str,
    pub interface_language: &'static str,
    pub ui_scale: &'static str,
    pub font_size: &'static str,
    pub editor_section: &'static str,
    pub tab_size: &'static str,
    pub insert_spaces: &'static str,
    pub line_numbers: &'static str,
    pub highlight_line: &'static str,
    pub files_section: &'static str,
    pub excluded: &'static str,
    pub large_file_limit: &'static str,
    pub final_newline: &'static str,
    pub trim_whitespace: &'static str,
    pub settings_file_hint: &'static str,

    // Inspector.
    pub path: &'static str,
    pub size: &'static str,
    pub lines: &'static str,
    pub encoding: &'static str,
    pub line_ending: &'static str,
    pub language: &'static str,
    pub no_document: &'static str,

    // Right sidebar.
    pub ai_privacy: &'static str,
    pub docs_text: &'static str,
    pub tools_text: &'static str,

    // Command palette.
    pub palette_hint: &'static str,
    pub no_results: &'static str,

    // About.
    pub about_text: &'static str,
    pub clear: &'static str,
    pub no_problems: &'static str,
    /// The interface language follows the system.
    pub system_language: &'static str,
    pub open_settings_file: &'static str,

    // Settings and welcome.
    pub settings_search: &'static str,
    pub layout_section: &'static str,
    pub cursor_blink: &'static str,
    pub d_theme: &'static str,
    pub d_locale: &'static str,
    pub d_ui_scale: &'static str,
    pub d_font_size: &'static str,
    pub d_tab_size: &'static str,
    pub d_insert_spaces: &'static str,
    pub d_line_numbers: &'static str,
    pub d_highlight: &'static str,
    pub d_cursor_blink: &'static str,
    pub open_editors: &'static str,
    pub common_section: &'static str,
    pub l_minimap: &'static str,
    pub d_minimap: &'static str,
    pub l_guides: &'static str,
    pub d_guides: &'static str,
    pub l_smooth_caret: &'static str,
    pub d_smooth_caret: &'static str,
    pub l_match_brackets: &'static str,
    pub d_match_brackets: &'static str,
    pub l_occurrences: &'static str,
    pub d_occurrences: &'static str,
    pub l_auto_close: &'static str,
    pub d_auto_close: &'static str,
    pub welcome_tips: &'static str,
    pub tip_palette: &'static str,
    pub tip_settings: &'static str,
    pub comfort_section: &'static str,
    pub l_break_every: &'static str,
    pub d_break_every: &'static str,
    pub l_break_length: &'static str,
    pub d_break_length: &'static str,
    pub l_eye_rest: &'static str,
    pub d_eye_rest: &'static str,
    pub break_title: &'static str,
    pub break_text: &'static str,
    pub break_start: &'static str,
    pub break_later: &'static str,
    pub break_resume: &'static str,
    pub break_running: &'static str,
    pub break_over: &'static str,
    pub eye_rest: &'static str,
    pub session_time: &'static str,
    pub focus_exit: &'static str,
    pub tip_focus: &'static str,
    pub minutes: &'static str,
    pub d_large_file: &'static str,
    pub d_final_newline: &'static str,
    pub d_trim: &'static str,
    pub d_exclude: &'static str,
    pub l_nesting: &'static str,
    pub d_nesting: &'static str,
    pub l_nesting_expand: &'static str,
    pub d_nesting_expand: &'static str,
    pub l_patterns: &'static str,
    pub d_patterns: &'static str,
    pub add_rule: &'static str,
    pub reset: &'static str,
    pub d_shortcuts: &'static str,
    pub sources: &'static str,
    pub enable: &'static str,
    pub disable: &'static str,
}

impl Strings {
    /// The title of a command.
    pub fn command(&self, command: CommandId) -> &'static str {
        let i = CommandId::ALL
            .iter()
            .position(|c| *c == command)
            .unwrap_or_default();
        self.commands[i]
    }

    /// "Comes with phase N: name", for a part of VYRON that is not built yet.
    pub fn coming(&self, phase: usize) -> String {
        let name = self.phase_names[phase.clamp(1, 10) - 1];
        fill(self.coming_in_phase, &[&phase, &name])
    }
}

/// Les textes en français.
pub static FR: Strings = Strings {
    menu_file: "Fichier",
    menu_edit: "Édition",
    menu_view: "Affichage",
    menu_help: "Aide",
    recent_menu: "Dossiers récents",
    commands: [
        "Nouveau fichier",
        "Ouvrir un fichier…",
        "Ouvrir un dossier…",
        "Enregistrer",
        "Enregistrer sous…",
        "Tout enregistrer",
        "Fermer l'onglet",
        "Fermer le dossier",
        "Quitter",
        "Annuler",
        "Rétablir",
        "Tout sélectionner",
        "Aller au fichier…",
        "Aller à la ligne…",
        "Aller au changement suivant",
        "Aller au changement précédent",
        "Rechercher",
        "Remplacer",
        "Occurrence suivante",
        "Occurrence précédente",
        "Sélectionner l'occurrence suivante",
        "Sélectionner toutes les occurrences",
        "Ajouter un curseur au-dessus",
        "Ajouter un curseur en dessous",
        "Garder un seul curseur",
        "Rechercher dans le projet",
        "Commenter / décommenter",
        "Dupliquer la ligne",
        "Monter la ligne",
        "Descendre la ligne",
        "Supprimer la ligne",
        "Palette de commandes",
        "Barre latérale gauche",
        "Barre latérale droite",
        "Panneau inférieur",
        "Thème clair / sombre",
        "Agrandir",
        "Réduire",
        "Taille normale",
        "Onglet suivant",
        "Onglet précédent",
        "Préférences",
        "Ouvrir le fichier de configuration",
        "Recharger la configuration",
        "Explorateur",
        "Actualiser l'explorateur",
        "Afficher Git",
        "Git : valider",
        "Git : tout indexer",
        "Git : voir les différences du fichier",
        "Git : annuler le changement sous le curseur",
        "Git : actualiser",
        "Afficher ou masquer le terminal",
        "Nouveau terminal",
        "Fermer le terminal",
        "Effacer le terminal",
        "Lancer la sélection dans le terminal",
        "Lancer une tâche…",
        "Lancer la compilation",
        "Lancer les tests",
        "Relancer la dernière tâche",
        "Afficher les suggestions",
        "Aller à la définition",
        "Trouver toutes les utilisations",
        "Renommer le symbole",
        "Mettre en forme le document",
        "Afficher l'aide du symbole",
        "Problème suivant",
        "Problème précédent",
        "Afficher les problèmes",
        "Serveur de langage : état et installation",
        "Redémarrer les serveurs de langage",
        "Mode concentration",
        "Faire une pause",
        "Ouvrir le guide",
        "Tous les raccourcis clavier",
        "À propos de VYRON",
    ],
    explorer: "Explorateur",
    search: "Recherche",
    git: "Git",
    extensions: "Extensions",
    projects: "Projets",
    ai: "IA",
    docs: "Documentation",
    inspector: "Inspecteur",
    tools: "Outils",
    terminal: "Terminal",
    problems: "Problèmes",
    debug: "Débogage",
    output: "Sortie",
    coming_in_phase: "Arrive avec la phase {} : {}.",
    phase_names: [
        "Fondations",
        "Éditeur",
        "Intelligence linguistique",
        "Terminal et projets",
        "Git",
        "Débogueur",
        "Extensions",
        "Intelligence artificielle",
        "Fonctionnalités exclusives",
        "Production",
    ],
    welcome_start: "Démarrer",
    welcome_recent: "Récents",
    welcome_no_recent: "Aucun dossier récent.",
    welcome_shortcuts: "Raccourcis",
    welcome_phase: "Phase 1 — Fondations : fenêtres, interface, configuration et fichiers.",
    no_folder: "Aucun dossier ouvert.",
    empty_folder: "Ce dossier est vide.",
    loading: "Chargement…",
    collapse_all: "Tout replier",
    untitled: "Sans titre",
    unsaved_text: "{} contient des modifications non enregistrées.",
    unsaved_title: "Modifications non enregistrées",
    unsaved_many: "{} documents contiennent des modifications non enregistrées.",
    save: "Enregistrer",
    dont_save: "Ne pas enregistrer",
    cancel: "Annuler",
    close: "Fermer",
    line_col: "Ln {}, Col {}",
    selected: "{} sélectionnés",
    spaces: "Espaces : {}",
    tab_size_status: "Tabulation : {}",
    no_branch: "Pas de dépôt Git",
    ready: "Prêt",
    file_too_large: "{} est trop volumineux ({} Mo, la limite est de {} Mo).",
    file_binary: "{} semble être un fichier binaire : VYRON ne l'ouvre pas comme du texte.",
    file_error: "Impossible de lire {} : {}",
    save_error: "Impossible d'enregistrer {} : {}",
    saved: "{} enregistré.",
    file_lossy: "Certains caractères de {} n'étaient pas valides : ils ont été remplacés.",
    settings_reloaded: "Configuration rechargée.",
    settings_problem: "La configuration a un problème : {}",
    settings_title: "Préférences",
    appearance: "Apparence",
    theme: "Thème",
    themes_all: "Tous",
    themes_dark: "Sombres",
    themes_light: "Clairs",
    welcome_guide: "Nouveau ici ? {} ouvre le guide : chaque fonction expliquée.",
    guide_title: "Guide de VYRON",
    guide_search: "Chercher une commande ou une touche…",
    guide_try: "Essayer",
    guide_no_key: "sans raccourci",
    guide_nothing: "Aucune commande ne correspond. Essayez un autre mot, ou une touche comme « F2 ».",
    guide_keys_note: "Chaque raccourci peut être changé dans le fichier de réglages, section [keybindings] : par exemple \"editor.rename\" = \"Mod+R\". Mod veut dire Ctrl, ou Cmd sur Mac.",
    guide_help_hint: "{} : aide",
    guide_open: "Ouvrir le guide",
    guide_more_tips: "Autres astuces",
    gt_start: "Premiers pas",
    gt_write: "Écrire du code",
    gt_carets: "Plusieurs curseurs",
    gt_search: "Chercher et naviguer",
    gt_lsp: "Comprendre le code",
    gt_git: "Git",
    gt_terminal: "Terminal",
    gt_comfort: "Confort",
    gt_all: "Tous les raccourcis",
    gi_start: "Ouvrez un dossier : c'est votre projet. L'explorateur, à gauche, montre ses fichiers ; un clic en ouvre un. Vous ne savez pas où trouver quelque chose ? La palette de commandes connaît tout ce que VYRON sait faire : tapez quelques lettres de ce que vous cherchez.",
    gi_write: "Les parenthèses et les guillemets se ferment seuls, l'indentation suit la ligne précédente. Un point devant le nom de l'onglet signale un fichier non enregistré ; rien n'est perdu si vous fermez par erreur, VYRON demande d'abord. Annuler remonte aussi loin que vous voulez.",
    gi_carets: "Plusieurs curseurs écrivent au même moment à plusieurs endroits : pour renommer une variable dans une fonction, ajouter un mot au bout de dix lignes… Placez le curseur sur un mot et ajoutez l'occurrence suivante, autant de fois que nécessaire. Échap revient à un seul curseur.

À la souris : Alt+clic ajoute ou retire un curseur ; Alt+Maj+glisser sélectionne une colonne.",
    gi_search: "Cherchez dans le fichier, ou dans tout le projet. Pour aller vite : « Aller au fichier » trouve un fichier avec quelques lettres de son nom, même dans le désordre ; « Aller à la ligne » saute à un numéro (ligne:colonne fonctionne aussi).",
    gi_lsp: "Un serveur de langage lit votre code comme le compilateur : il souligne les erreurs pendant que vous tapez, propose la suite, connaît chaque définition. Laissez la souris sur un nom pour lire son aide ; Ctrl+clic y mène. Si rien ne se passe, la barre d'état dit quel serveur installer.",
    gi_git: "Git garde l'historique de vos fichiers. Dans la marge, une barre verte marque les lignes ajoutées, bleue les lignes changées, un triangle rouge les lignes retirées : cliquez dessus pour voir l'avant et l'après, ou annuler. La vue Git rassemble les fichiers changés et la validation.",
    gi_terminal: "Le terminal ouvre le shell de votre ordinateur dans le dossier du projet, en bas de la fenêtre. Ctrl+clic sur fichier:ligne dans la sortie d'un compilateur ouvre l'endroit. Le bouton « ? » du terminal en dit plus.",
    gi_comfort: "VYRON est fait pour de longues journées : le mode concentration ne garde que le code, des pauses sont proposées pour les yeux, les thèmes clairs et sombres se changent d'une touche. Tout se règle dans les préférences, chaque réglage avec son explication.",
    tip_lsp: "Laissez la souris sur un nom : son aide s'affiche. Ctrl+clic mène à sa définition.",
    tip_rename: "F2 renomme une variable ou une fonction partout où elle sert, sans toucher aux autres.",
    tip_carets: "Ctrl+D sur un mot sélectionne le suivant identique : tapez, et tous changent ensemble.",
    tip_goto: "Ctrl+P puis quelques lettres ouvre n'importe quel fichier du projet.",
    tip_terminal: "Ctrl+` ouvre le terminal et y revient ; encore une fois, et vous êtes dans le code.",
    tip_git: "Cliquez sur une barre de couleur dans la marge pour voir ce qui a changé depuis la dernière validation.",
    tip_problems: "F8 va à l'erreur suivante du fichier, avec son explication.",
    tip_lines: "Alt+↑ et Alt+↓ déplacent la ligne ; Ctrl+/ la met en commentaire.",
    tip_guide: "F1 ouvre le guide : chaque fonction expliquée, et tous les raccourcis.",
    lsp_renamed_one: "Renommé : {} changements dans ce fichier. Ctrl+Z annule.",
    l_inline_problems: "Problèmes en fin de ligne",
    l_restore_session: "Reprendre là où vous en étiez",
    d_restore_session: "Au lancement, rouvre le dernier dossier et ses fichiers, avec le curseur là où il était. Chaque dossier récent retrouve aussi ses onglets.",
    d_inline_problems: "Les erreurs et avertissements du serveur de langage sont écrits à la fin de leur ligne, en plus de la vague sous le texte.",
    lsp_cannot_format: "{} ne sait pas mettre en forme ce fichier.",
    lsp_card_hint: "Échap pour fermer",
    lsp_copy: "Copier",
    lsp_counts: "Erreurs : {}, avertissements : {}",
    lsp_counts_help: "Erreurs et avertissements de tous les fichiers ouverts. Cliquez pour voir la liste ; F8 va au suivant.",
    lsp_definitions: "Définitions",
    lsp_failed: "Le serveur de langage s'est arrêté. Redémarrez-le ; si cela recommence, vérifiez qu'il est à jour.",
    lsp_formatted: "Document mis en forme.",
    lsp_formatted_nothing: "Le document était déjà bien mis en forme.",
    lsp_keys: "Ctrl+Espace : suggestions · F12 ou Ctrl+clic : définition · Maj+F12 : références · F2 : renommer · Maj+Alt+F : mettre en forme · Ctrl+I : aide du symbole · F8 : problème suivant. (Cmd au lieu de Ctrl sur Mac.)",
    lsp_loading: "Le serveur réfléchit…",
    lsp_menu_hint: "↑↓ choisir · Entrée ou Tab insérer · Échap fermer",
    lsp_missing_title: "Aucun serveur de langage pour {}",
    lsp_no_definition: "Aucune définition trouvée ici. Placez le curseur sur un nom.",
    lsp_no_problem_here: "Aucune erreur ni aucun avertissement dans ce fichier.",
    lsp_no_references: "Aucune utilisation trouvée.",
    lsp_page: "Page du projet",
    lsp_places_hint: "Cliquez sur une ligne pour y aller · Échap pour fermer",
    lsp_problems_help: "Les erreurs et avertissements apparaissent ici pendant que vous tapez, dès qu'un serveur de langage est installé pour le langage du fichier.",
    lsp_references_of: "Utilisations de « {} » ({})",
    lsp_rename_hint: "Entrée pour renommer partout · Échap pour annuler",
    lsp_rename_nothing: "Rien à renommer ici.",
    lsp_rename_title: "Nouveau nom",
    lsp_renamed: "Renommé : {} changements dans {} fichiers. Ctrl+Z annule dans les fichiers ouverts.",
    lsp_restart: "Redémarrer le serveur",
    lsp_restarted: "Serveurs de langage redémarrés.",
    lsp_retry: "Chercher à nouveau",
    lsp_root: "Projet : {}",
    lsp_run_in_terminal: "Lancer dans le terminal",
    lsp_see_page: "Suivez les instructions de la page du projet.",
    lsp_server_of: "{} — serveur de langage pour {}",
    lsp_starting: "{} démarre ; réessayez dans un instant.",
    lsp_status_busy: "Le serveur de langage analyse le projet. Cliquez pour en savoir plus.",
    lsp_status_missing: "Pas de serveur pour {}",
    lsp_status_missing_help: "Sans serveur de langage : pas de suggestions ni d'erreurs en direct. Cliquez pour voir comment l'installer.",
    lsp_status_ready: "Le serveur de langage est prêt : suggestions, erreurs en direct, définitions, renommage. Cliquez pour les raccourcis.",
    lsp_still_missing: "Toujours aucun serveur pour {}. Une fois installé, il doit être dans le PATH ; redémarrez VYRON si besoin.",
    lsp_unsupported: "VYRON ne connaît pas encore de serveur de langage pour {}.",
    lsp_what: "Un serveur de langage lit votre code comme le compilateur : il propose la suite pendant que vous tapez, souligne les erreurs, trouve les définitions et les utilisations, et renomme partout sans rien casser.",
    term_new: "Nouveau terminal (Ctrl+Maj+`)",
    term_kill: "Fermer ce terminal (arrête son shell)",
    term_clear: "Effacer l'écran et l'historique",
    term_help_button: "Comment utiliser le terminal",
    term_help_title: "Le terminal en bref",
    term_help: "C'est le shell de votre ordinateur, ouvert dans le dossier du projet.
Ctrl+` le montre ou le cache ; Ctrl+Maj+` en ouvre un autre, en onglet.
Ctrl+C copie le texte sélectionné ; sans sélection, il arrête le programme en cours. Ctrl+V colle.
Glisser sélectionne ; double clic : un mot ; triple clic : la ligne.
La molette, ou Maj+Page haut et Maj+Page bas, remontent l'historique ; taper revient en bas.
Ctrl+clic sur un chemin comme src/main.rs:12:5 l'ouvre dans l'éditeur, à la bonne ligne ; sur une adresse web, dans le navigateur.
Dans l'éditeur, « Lancer la sélection dans le terminal » envoie les lignes choisies.
Ctrl+Maj+B compile le projet ; « Lancer une tâche… » liste ce qu'il sait faire (Cargo, npm, Make, just, Go), chaque tâche dans son propre onglet.
Les raccourcis de VYRON (palette, fichiers, panneaux) marchent toujours ; les autres touches vont au shell.",
    term_starting: "Démarrage du shell…",
    term_failed: "Le shell n'a pas pu démarrer : {}",
    term_failed_help: "Vérifiez que le shell existe (la variable SHELL sous Linux et macOS), puis réessayez.",
    term_retry: "Réessayer",
    term_exited: "Le shell s'est terminé (code {}).",
    term_exited_plain: "Le shell s'est terminé.",
    term_restart_hint: "Entrée pour en relancer un, ou fermez l'onglet.",
    term_restart: "Relancer",
    term_copy: "Copier",
    term_paste_hint: "Coller : Ctrl+V",
    term_open_hint: "Ctrl+clic pour ouvrir",
    term_not_found: "Fichier introuvable : {}",
    term_bottom: "Revenir en bas ({} lignes plus haut)",
    term_none: "Aucun terminal ouvert.",
    term_none_help: "Un terminal lance le shell de votre ordinateur dans le dossier du projet : pour compiler, lancer les tests, utiliser Git…",
    term_open: "Ouvrir un terminal",
    tasks: "Tâches",
    tasks_hint: "Nom d'une tâche du projet…",
    tasks_yours: "projet",
    tasks_no_folder: "Ouvrez un dossier pour lancer ses tâches.",
    tasks_none: "Aucune tâche trouvée. VYRON lit Cargo.toml, package.json, Makefile, justfile et go.mod ; vous pouvez aussi écrire les vôtres dans .vyron/tasks.toml.",
    tasks_no_build: "Ce projet n'a pas de tâche de compilation : choisissez-en une dans la liste.",
    tasks_no_test: "Ce projet n'a pas de tâche de tests : choisissez-en une dans la liste.",
    tasks_file_problem: "{} n'a pas pu être lu : {}",
    term_nothing_to_run: "Ouvrez un fichier et sélectionnez des lignes à lancer.",
    git_status_help: "La branche Git, et le nombre de fichiers changés : cliquez pour ouvrir la vue Git (Ctrl+Maj+G).",
    git_no_folder: "Ouvrez un dossier pour voir son historique Git ici.",
    git_missing: "Git n'est pas installé sur cet ordinateur.",
    git_missing_help: "Installez-le depuis git-scm.com (ou avec le gestionnaire de paquets du système), puis rouvrez le dossier : VYRON utilise le Git de l'ordinateur, avec votre configuration.",
    git_reading: "Lecture du dépôt…",
    git_not_repo: "Ce dossier n'est pas un dépôt Git.",
    git_not_repo_help: "Un dépôt garde l'historique de vos fichiers : chaque version validée peut être retrouvée, comparée ou restaurée. Rien ne change dans vos fichiers en l'initialisant.",
    git_init: "Initialiser un dépôt",
    git_init_help: "Crée un dossier .git caché, où Git rangera l'historique.",
    git_initialized: "Dépôt Git initialisé.",
    git_upstream: "Suit {} : à envoyer {}, à recevoir {}",
    git_no_upstream: "Cette branche ne suit aucune branche distante.",
    git_refresh: "Actualiser",
    git_help_title: "Comment ça marche ?",
    git_help: "1. Modifiez vos fichiers : ils apparaissent dans « Changements ».
2. Choisissez ce qui part dans la prochaine validation avec « + » (indexer). Sans rien choisir, tout part.
3. Écrivez en une phrase ce que vous avez changé, puis « Valider » (Ctrl+Entrée).

Un clic sur un fichier montre ses différences ; un double clic l'ouvre. Dans l'éditeur, la marge montre les lignes ajoutées (vert), modifiées (bleu) et supprimées (rouge) : un clic dessus permet de les annuler.",
    git_message_hint: "Ce que vous avez changé (Ctrl+Entrée pour valider)",
    git_message_help: "Une phrase courte, au présent : « Corrige le calcul de la remise ». Elle restera dans l'historique.",
    git_commit: "Valider",
    git_commit_all: "Tout valider",
    git_commit_help: "Enregistre dans l'historique les changements indexés, avec votre message.",
    git_commit_all_help: "Rien n'est indexé : tous les changements seront indexés puis validés.",
    git_amend: "Modifier la dernière validation",
    git_amend_help: "Remplace la dernière validation au lieu d'en ajouter une : pour un oubli. À éviter si elle a déjà été envoyée.",
    git_amend_keep: "Sans message, celui de la dernière validation est gardé.",
    git_clean: "Rien à valider : tout est comme à la dernière validation.",
    git_message_empty: "Écrivez d'abord un message qui dit ce que vous avez changé.",
    git_done: "Git : {}",
    git_failed: "Git a refusé : {}",
    git_staged: "Indexés",
    git_staged_help: "Ce qui partira dans la prochaine validation.",
    git_changes: "Changements",
    git_changes_help: "Ce qui a changé depuis la dernière validation et n'est pas encore indexé.",
    git_stage: "Indexer : ajouter à la prochaine validation",
    git_stage_all: "Tout indexer",
    git_unstage: "Retirer de la prochaine validation (le fichier ne change pas)",
    git_unstage_all: "Tout retirer de la prochaine validation",
    git_discard: "Annuler les changements de ce fichier…",
    git_file_help: "Clic : voir les différences · Double clic : ouvrir",
    git_discard_question: "Annuler les changements de {} ?",
    git_discard_warning: "Le fichier reprendra son contenu de la dernière validation (un fichier nouveau sera supprimé). Les changements non indexés seront perdus pour de bon.",
    git_discard_yes: "Annuler les changements",
    change_modified: "Modifié",
    change_added: "Ajouté",
    change_deleted: "Supprimé",
    change_renamed: "Renommé",
    change_copied: "Copié",
    change_type: "Type changé",
    change_untracked: "Nouveau : pas encore suivi par Git",
    change_conflict: "En conflit : à résoudre, puis indexer",
    diff_title: "Différences : {}",
    diff_help: "En rouge ce qui a été retiré, en vert ce qui a été ajouté, depuis la dernière validation.",
    diff_none: "Aucune différence avec la dernière validation.",
    diff_open_file: "Ouvrir le fichier",
    diff_skipped: "··· lignes identiques : {}",
    hunk_added: "Lignes ajoutées : {}",
    hunk_modified: "Lignes modifiées : {}",
    hunk_deleted: "Lignes supprimées : {}",
    hunk_was: "Dans la dernière validation :",
    hunk_revert: "Annuler ce changement",
    hunk_revert_help: "Remet ces lignes comme à la dernière validation. Ctrl+Z le défait.",
    hunk_diff: "Toutes les différences du fichier",
    hunk_keys: "Alt+F5 / Alt+Maj+F5 : changement suivant / précédent",
    gutter_help: "Changé depuis la dernière validation : cliquez pour voir et annuler",
    menu_selection: "Sélection",
    carets_mouse_help: "Alt+clic : ajouter ou retirer un curseur
Alt+Maj+glisser : sélection en colonne
Échap : revenir à un seul curseur",
    carets: "{} curseurs",
    menu_go: "Aller",
    find_hint: "Rechercher",
    replace_hint: "Remplacer par",
    match_case: "Respecter la casse",
    whole_word: "Mot entier",
    previous_match: "Occurrence précédente (Maj+Entrée)",
    next_match: "Occurrence suivante (Entrée)",
    replace_one: "Remplacer",
    replace_all: "Tout remplacer",
    show_replace: "Afficher le remplacement",
    no_matches: "Aucun résultat",
    match_count: "{} sur {}",
    replaced: "{} remplacements",
    files_hint: "Nom d'un fichier du projet…",
    files_loading: "Lecture des fichiers du projet…",
    files_no_folder: "Ouvrez un dossier pour y chercher des fichiers.",
    line_hint: "Numéro de ligne (1 à {}), ou ligne:colonne",
    go_to_line: "Aller à la ligne {}",
    project_search_hint: "Rechercher dans le projet",
    search_results: "{} résultats dans {} fichiers",
    search_running: "Recherche en cours…",
    search_truncated: "Seuls les {} premiers résultats sont affichés.",
    search_empty: "Tapez un texte : chaque fichier du projet est lu, sauf les dossiers exclus.",
    interface_language: "Langue de l'interface",
    ui_scale: "Taille de l'interface",
    font_size: "Taille du texte de l'éditeur",
    editor_section: "Éditeur",
    tab_size: "Largeur des tabulations",
    insert_spaces: "Insérer des espaces",
    line_numbers: "Numéros de ligne",
    highlight_line: "Surligner la ligne courante",
    files_section: "Fichiers",
    excluded: "Exclus de l'explorateur",
    large_file_limit: "Taille maximale d'un fichier (Mo)",
    final_newline: "Saut de ligne final à l'enregistrement",
    trim_whitespace: "Retirer les espaces en fin de ligne",
    settings_file_hint: "Tous les réglages sont aussi dans un fichier TOML, modifiable dans VYRON.",
    path: "Chemin",
    size: "Taille",
    lines: "Lignes",
    encoding: "Encodage",
    line_ending: "Fins de ligne",
    language: "Langage",
    no_document: "Aucun document actif.",
    ai_privacy: "L'IA de VYRON sera hybride — modèles locaux ou fournisseurs externes, au choix — et jamais obligatoire. Aucun code ne sera envoyé sans votre autorisation.",
    docs_text: "La documentation contextuelle du symbole sous le curseur apparaîtra ici.",
    tools_text: "Les outils du projet (tâches, tests, Build Flow) apparaîtront ici.",
    palette_hint: "Tapez le nom d'une commande…",
    no_results: "Aucune commande ne correspond.",
    about_text: "L'environnement de développement de nouvelle génération, écrit exclusivement en Rust. Rapide, stable, extensible, et utilisable hors ligne.",
    clear: "Effacer",
    no_problems: "Aucun problème.",
    system_language: "Langue du système",
    open_settings_file: "Ouvrir le fichier",
    settings_search: "Rechercher un réglage",
    layout_section: "Disposition",
    cursor_blink: "Curseur clignotant",
    d_theme: "Les couleurs de l'interface et de l'éditeur.",
    d_locale: "La langue de l'interface ; celle du système par défaut.",
    d_ui_scale: "La taille de toute l'interface.",
    d_font_size: "La taille du texte de l'éditeur, en points.",
    d_tab_size: "La largeur d'une tabulation, en espaces.",
    d_insert_spaces: "Tab insère des espaces plutôt qu'une tabulation.",
    d_line_numbers: "Les numéros de ligne dans la marge.",
    d_highlight: "Met en valeur la ligne du curseur.",
    d_cursor_blink: "Le curseur de l'éditeur clignote.",
    open_editors: "Éditeurs ouverts",
    common_section: "Les plus utilisés",
    l_minimap: "Minimap",
    d_minimap: "Tout le fichier en petit, à droite, avec le nom de ses sections (// #region, // MARK:). Un clic y va.",
    l_guides: "Guides d'indentation",
    d_guides: "Des lignes verticales à chaque niveau d'indentation.",
    l_smooth_caret: "Curseur fluide",
    d_smooth_caret: "Le curseur glisse jusqu'à sa nouvelle place.",
    l_match_brackets: "Parenthèses assorties",
    d_match_brackets: "Un cadre autour de la parenthèse du curseur et de celle qui lui répond.",
    l_occurrences: "Occurrences du mot",
    d_occurrences: "Les autres endroits du mot sous le curseur sont éclairés.",
    l_auto_close: "Fermer les paires",
    d_auto_close: "Parenthèses, crochets, accolades et guillemets se ferment d'eux-mêmes ; une sélection est entourée.",
    welcome_tips: "Astuces",
    tip_palette: "Tout est dans la palette : tapez ce que vous cherchez.",
    tip_settings: "Chaque réglage a une description, et la recherche trouve tout.",
    comfort_section: "Confort",
    l_break_every: "Pause toutes les",
    d_break_every: "Minutes de travail avant que VYRON ne propose une pause ; 0 : jamais.",
    l_break_length: "Durée d'une pause",
    d_break_length: "En minutes.",
    l_eye_rest: "Repos des yeux",
    d_eye_rest: "Toutes les 20 minutes, un rappel discret : regarder au loin pendant 20 secondes.",
    break_title: "C'est l'heure d'une pause",
    break_text: "Vous codez depuis {} minutes. Levez-vous, bougez, regardez au loin : vous reviendrez l'esprit clair.",
    break_start: "Faire une pause",
    break_later: "Dans 10 minutes",
    break_resume: "Reprendre",
    break_running: "Pause : {} restantes",
    break_over: "La pause est finie. Bon retour !",
    eye_rest: "Regardez au loin 20 secondes",
    session_time: "{} min de travail depuis la dernière pause",
    focus_exit: "Quitter le mode concentration",
    tip_focus: "Le mode concentration cache tout sauf votre code.",
    minutes: "min",
    d_large_file: "Au-delà, un fichier n'est pas ouvert comme du texte.",
    d_final_newline: "Termine le fichier par un saut de ligne à l'enregistrement.",
    d_trim: "Retire les espaces en fin de ligne à l'enregistrement.",
    d_exclude: "Noms cachés dans l'explorateur, un par ligne ; * et ? sont des jokers.",
    l_nesting: "Imbrication des fichiers",
    d_nesting: "Range les fichiers liés sous leur parent : Cargo.lock sous Cargo.toml, main.js sous main.ts.",
    l_nesting_expand: "Déplier les fichiers imbriqués",
    d_nesting_expand: "Montre les fichiers imbriqués dès qu'un dossier s'ouvre.",
    l_patterns: "Règles d'imbrication",
    d_patterns: "Le parent (un * au plus) et ses enfants, séparés par des virgules, avec ${capture}, ${basename}, ${extname}, ${dirname}.",
    add_rule: "Ajouter une règle",
    reset: "Rétablir",
    d_shortcuts: "Mod est Cmd sur macOS, Ctrl ailleurs. Vide : aucun raccourci.",
    sources: "Fichiers lus",
    enable: "Activer",
    disable: "Désactiver",
};

/// The texts in English.
pub static EN: Strings = Strings {
    menu_file: "File",
    menu_edit: "Edit",
    menu_view: "View",
    menu_help: "Help",
    recent_menu: "Recent folders",
    commands: [
        "New File",
        "Open File…",
        "Open Folder…",
        "Save",
        "Save As…",
        "Save All",
        "Close Tab",
        "Close Folder",
        "Quit",
        "Undo",
        "Redo",
        "Select All",
        "Go to File…",
        "Go to Line…",
        "Go to Next Change",
        "Go to Previous Change",
        "Find",
        "Replace",
        "Find Next",
        "Find Previous",
        "Select Next Occurrence",
        "Select All Occurrences",
        "Add Caret Above",
        "Add Caret Below",
        "Keep One Caret",
        "Find in Project",
        "Toggle Comment",
        "Duplicate Line",
        "Move Line Up",
        "Move Line Down",
        "Delete Line",
        "Command Palette",
        "Left Sidebar",
        "Right Sidebar",
        "Bottom Panel",
        "Light / Dark Theme",
        "Zoom In",
        "Zoom Out",
        "Reset Zoom",
        "Next Tab",
        "Previous Tab",
        "Preferences",
        "Open Settings File",
        "Reload Settings",
        "Explorer",
        "Refresh Explorer",
        "Show Git",
        "Git: Commit",
        "Git: Stage All Changes",
        "Git: Show File Changes",
        "Git: Revert Change at Caret",
        "Git: Refresh",
        "Toggle Terminal",
        "New Terminal",
        "Close Terminal",
        "Clear Terminal",
        "Run Selection in Terminal",
        "Run Task…",
        "Run Build Task",
        "Run Test Task",
        "Rerun Last Task",
        "Show Suggestions",
        "Go to Definition",
        "Find All References",
        "Rename Symbol",
        "Format Document",
        "Show Symbol Help",
        "Next Problem",
        "Previous Problem",
        "Show Problems",
        "Language Server: State and Installation",
        "Restart Language Servers",
        "Focus Mode",
        "Take a Break",
        "Open Guide",
        "Every Keyboard Shortcut",
        "About VYRON",
    ],
    explorer: "Explorer",
    search: "Search",
    git: "Git",
    extensions: "Extensions",
    projects: "Projects",
    ai: "AI",
    docs: "Documentation",
    inspector: "Inspector",
    tools: "Tools",
    terminal: "Terminal",
    problems: "Problems",
    debug: "Debug",
    output: "Output",
    coming_in_phase: "Comes with phase {}: {}.",
    phase_names: [
        "Foundations",
        "Editor",
        "Language intelligence",
        "Terminal and projects",
        "Git",
        "Debugger",
        "Extensions",
        "Artificial intelligence",
        "Exclusive features",
        "Production",
    ],
    welcome_start: "Start",
    welcome_recent: "Recent",
    welcome_no_recent: "No recent folder.",
    welcome_shortcuts: "Shortcuts",
    welcome_phase: "Phase 1 — Foundations: windows, interface, settings and files.",
    no_folder: "No folder open.",
    empty_folder: "This folder is empty.",
    loading: "Loading…",
    collapse_all: "Collapse all",
    untitled: "Untitled",
    unsaved_text: "{} has changes that are not saved.",
    unsaved_title: "Unsaved changes",
    unsaved_many: "{} documents have changes that are not saved.",
    save: "Save",
    dont_save: "Don't Save",
    cancel: "Cancel",
    close: "Close",
    line_col: "Ln {}, Col {}",
    selected: "{} selected",
    spaces: "Spaces: {}",
    tab_size_status: "Tab size: {}",
    no_branch: "No Git repository",
    ready: "Ready",
    file_too_large: "{} is too large ({} MB, the limit is {} MB).",
    file_binary: "{} looks like a binary file: VYRON does not open it as text.",
    file_error: "Could not read {}: {}",
    save_error: "Could not save {}: {}",
    saved: "{} saved.",
    file_lossy: "Some characters of {} were not valid: they were replaced.",
    settings_reloaded: "Settings reloaded.",
    settings_problem: "The settings have a problem: {}",
    settings_title: "Preferences",
    appearance: "Appearance",
    theme: "Theme",
    themes_all: "All",
    themes_dark: "Dark",
    themes_light: "Light",
    welcome_guide: "New here? {} opens the guide: every feature explained.",
    guide_title: "VYRON guide",
    guide_search: "Look for a command or a key…",
    guide_try: "Try it",
    guide_no_key: "no shortcut",
    guide_nothing: "No command matches. Try another word, or a key like “F2”.",
    guide_keys_note: "Every shortcut can be changed in the settings file, section [keybindings]: for example \"editor.rename\" = \"Mod+R\". Mod means Ctrl, or Cmd on a Mac.",
    guide_help_hint: "{}: help",
    guide_open: "Open the guide",
    guide_more_tips: "More tips",
    gt_start: "First steps",
    gt_write: "Writing code",
    gt_carets: "Several carets",
    gt_search: "Find your way",
    gt_lsp: "Understanding the code",
    gt_git: "Git",
    gt_terminal: "Terminal",
    gt_comfort: "Comfort",
    gt_all: "Every shortcut",
    gi_start: "Open a folder: it is your project. The Explorer, on the left, shows its files; a click opens one. Not sure where something is? The command palette knows everything VYRON can do: type a few letters of what you are looking for.",
    gi_write: "Brackets and quotes close by themselves, indentation follows the line above. A dot on a tab means the file is not saved; nothing is lost if you close by mistake, VYRON asks first. Undo goes back as far as you want.",
    gi_carets: "Several carets type at the same time in several places: to rename a variable in a function, add a word at the end of ten lines… Put the caret on a word and add the next occurrence, as many times as needed. Escape goes back to one caret.

With the mouse: Alt+click adds or removes a caret; Alt+Shift+drag selects a column.",
    gi_search: "Search in the file, or in the whole project. To go fast: “Go to file” finds a file from a few letters of its name, even out of order; “Go to line” jumps to a number (line:column works too).",
    gi_lsp: "A language server reads your code like the compiler: it underlines errors as you type, suggests what comes next, knows every definition. Rest the mouse on a name to read its help; Ctrl+click goes there. If nothing happens, the status bar says which server to install.",
    gi_git: "Git keeps the history of your files. In the margin, a green bar marks added lines, blue changed lines, a red triangle removed lines: click it to see before and after, or undo. The Git view gathers the changed files and the commit.",
    gi_terminal: "The terminal opens the shell of your computer in the folder of the project, at the bottom of the window. Ctrl+click on file:line in the output of a compiler opens the place. The “?” button of the terminal tells more.",
    gi_comfort: "VYRON is made for long days: focus mode keeps only the code, breaks are offered for the eyes, light and dark themes change with one key. Everything is set in the preferences, each setting with its explanation.",
    tip_lsp: "Rest the mouse on a name: its help shows. Ctrl+click goes to its definition.",
    tip_rename: "F2 renames a variable or a function everywhere it is used, without touching the others.",
    tip_carets: "Ctrl+D on a word selects the next same one: type, and all change together.",
    tip_goto: "Ctrl+P then a few letters opens any file of the project.",
    tip_terminal: "Ctrl+` opens the terminal and goes back to it; once more, and you are in the code.",
    tip_git: "Click a colored bar in the margin to see what changed since the last commit.",
    tip_problems: "F8 goes to the next error of the file, with its explanation.",
    tip_lines: "Alt+↑ and Alt+↓ move the line; Ctrl+/ comments it out.",
    tip_guide: "F1 opens the guide: every feature explained, and every shortcut.",
    lsp_renamed_one: "Renamed: {} changes in this file. Ctrl+Z undoes.",
    l_inline_problems: "Problems at the end of the line",
    l_restore_session: "Pick up where you left off",
    d_restore_session: "At launch, opens the last folder and its files again, with the caret where it was. Each recent folder also finds its tabs again.",
    d_inline_problems: "The errors and warnings of the language server are written at the end of their line, besides the wave under the text.",
    lsp_cannot_format: "{} cannot format this file.",
    lsp_card_hint: "Escape to close",
    lsp_copy: "Copy",
    lsp_counts: "Errors: {}, warnings: {}",
    lsp_counts_help: "Errors and warnings of every open file. Click to see the list; F8 goes to the next one.",
    lsp_definitions: "Definitions",
    lsp_failed: "The language server stopped. Restart it; if it happens again, check that it is up to date.",
    lsp_formatted: "Document formatted.",
    lsp_formatted_nothing: "The document was already well formatted.",
    lsp_keys: "Ctrl+Space: suggestions · F12 or Ctrl+click: definition · Shift+F12: references · F2: rename · Shift+Alt+F: format · Ctrl+I: help on the symbol · F8: next problem. (Cmd instead of Ctrl on a Mac.)",
    lsp_loading: "The server is thinking…",
    lsp_menu_hint: "↑↓ choose · Enter or Tab insert · Escape close",
    lsp_missing_title: "No language server for {}",
    lsp_no_definition: "No definition found here. Put the caret on a name.",
    lsp_no_problem_here: "No error or warning in this file.",
    lsp_no_references: "No use found.",
    lsp_page: "Project page",
    lsp_places_hint: "Click a line to go there · Escape to close",
    lsp_problems_help: "Errors and warnings show here as you type, once a language server is installed for the language of the file.",
    lsp_references_of: "Uses of “{}” ({})",
    lsp_rename_hint: "Enter to rename everywhere · Escape to cancel",
    lsp_rename_nothing: "Nothing to rename here.",
    lsp_rename_title: "New name",
    lsp_renamed: "Renamed: {} changes in {} files. Ctrl+Z undoes in the open files.",
    lsp_restart: "Restart the server",
    lsp_restarted: "Language servers restarted.",
    lsp_retry: "Look again",
    lsp_root: "Project: {}",
    lsp_run_in_terminal: "Run in the terminal",
    lsp_see_page: "Follow the instructions on the project page.",
    lsp_server_of: "{} — language server for {}",
    lsp_starting: "{} is starting; try again in a moment.",
    lsp_status_busy: "The language server is reading the project. Click to know more.",
    lsp_status_missing: "No server for {}",
    lsp_status_missing_help: "Without a language server: no suggestions nor live errors. Click to see how to install one.",
    lsp_status_ready: "The language server is ready: suggestions, live errors, definitions, renaming. Click for the keys.",
    lsp_still_missing: "Still no server for {}. Once installed, it must be in the PATH; restart VYRON if needed.",
    lsp_unsupported: "VYRON knows no language server for {} yet.",
    lsp_what: "A language server reads your code like the compiler does: it suggests what comes as you type, underlines errors, finds definitions and uses, and renames everywhere without breaking anything.",
    term_new: "New terminal (Ctrl+Shift+`)",
    term_kill: "Close this terminal (stops its shell)",
    term_clear: "Clear the screen and the history",
    term_help_button: "How to use the terminal",
    term_help_title: "The terminal in short",
    term_help: "It is the shell of your computer, opened in the folder of the project.
Ctrl+` shows or hides it; Ctrl+Shift+` opens another one, in a tab.
Ctrl+C copies the selected text; with nothing selected, it stops the running program. Ctrl+V pastes.
Drag to select; double click: a word; triple click: the line.
The wheel, or Shift+Page Up and Shift+Page Down, go back in the history; typing comes back down.
Ctrl+click on a path such as src/main.rs:12:5 opens it in the editor, at the right line; on a web address, in the browser.
In the editor, “Run Selection in Terminal” sends the chosen lines.
Ctrl+Shift+B builds the project; “Run Task…” lists what it knows how to do (Cargo, npm, Make, just, Go), each task in a tab of its own.
The shortcuts of VYRON (palette, files, panels) still work; the other keys go to the shell.",
    term_starting: "Starting the shell…",
    term_failed: "The shell could not start: {}",
    term_failed_help: "Check that the shell exists (the SHELL variable on Linux and macOS), then try again.",
    term_retry: "Try again",
    term_exited: "The shell ended (code {}).",
    term_exited_plain: "The shell ended.",
    term_restart_hint: "Enter starts a new one, or close the tab.",
    term_restart: "Restart",
    term_copy: "Copy",
    term_paste_hint: "Paste: Ctrl+V",
    term_open_hint: "Ctrl+click to open",
    term_not_found: "File not found: {}",
    term_bottom: "Back to the bottom ({} lines up)",
    term_none: "No terminal is open.",
    term_none_help: "A terminal runs the shell of your computer in the folder of the project: to build, run the tests, use Git…",
    term_open: "Open a terminal",
    tasks: "Tasks",
    tasks_hint: "Name of a task of the project…",
    tasks_yours: "project",
    tasks_no_folder: "Open a folder to run its tasks.",
    tasks_none: "No task found. VYRON reads Cargo.toml, package.json, Makefile, justfile and go.mod; you can also write your own in .vyron/tasks.toml.",
    tasks_no_build: "This project has no build task: pick one in the list.",
    tasks_no_test: "This project has no test task: pick one in the list.",
    tasks_file_problem: "{} could not be read: {}",
    term_nothing_to_run: "Open a file and select lines to run.",
    git_status_help: "The Git branch, and how many files changed: click to open the Git view (Ctrl+Shift+G).",
    git_no_folder: "Open a folder to see its Git history here.",
    git_missing: "Git is not installed on this computer.",
    git_missing_help: "Install it from git-scm.com (or with the system's package manager), then open the folder again: VYRON uses the computer's Git, with your own configuration.",
    git_reading: "Reading the repository…",
    git_not_repo: "This folder is not a Git repository.",
    git_not_repo_help: "A repository keeps the history of your files: each committed version can be found, compared or restored. Initializing one changes nothing in your files.",
    git_init: "Initialize Repository",
    git_init_help: "Creates a hidden .git folder, where Git will keep the history.",
    git_initialized: "Git repository initialized.",
    git_upstream: "Tracks {}: to push {}, to pull {}",
    git_no_upstream: "This branch follows no remote branch.",
    git_refresh: "Refresh",
    git_help_title: "How does it work?",
    git_help: "1. Change your files: they appear under \"Changes\".
2. Choose what goes into the next commit with \"+\" (stage). If you choose nothing, everything goes.
3. Write in one sentence what you changed, then \"Commit\" (Ctrl+Enter).

A click on a file shows its differences; a double click opens it. In the editor, the margin shows added (green), modified (blue) and deleted (red) lines: click one to revert it.",
    git_message_hint: "What you changed (Ctrl+Enter to commit)",
    git_message_help: "A short sentence: \"Fix the discount computation\". It stays in the history.",
    git_commit: "Commit",
    git_commit_all: "Commit All",
    git_commit_help: "Saves the staged changes in the history, with your message.",
    git_commit_all_help: "Nothing is staged: every change will be staged, then committed.",
    git_amend: "Amend the last commit",
    git_amend_help: "Replaces the last commit instead of adding one: for something forgotten. Avoid it once it was pushed.",
    git_amend_keep: "Without a message, the last commit's message is kept.",
    git_clean: "Nothing to commit: everything is as in the last commit.",
    git_message_empty: "Write a message first, saying what you changed.",
    git_done: "Git: {}",
    git_failed: "Git refused: {}",
    git_staged: "Staged",
    git_staged_help: "What goes into the next commit.",
    git_changes: "Changes",
    git_changes_help: "What changed since the last commit and is not staged yet.",
    git_stage: "Stage: add to the next commit",
    git_stage_all: "Stage all",
    git_unstage: "Remove from the next commit (the file does not change)",
    git_unstage_all: "Unstage all",
    git_discard: "Discard the changes of this file…",
    git_file_help: "Click: see the differences · Double click: open",
    git_discard_question: "Discard the changes of {}?",
    git_discard_warning: "The file goes back to its content of the last commit (a new file is deleted). The changes not staged are lost for good.",
    git_discard_yes: "Discard Changes",
    change_modified: "Modified",
    change_added: "Added",
    change_deleted: "Deleted",
    change_renamed: "Renamed",
    change_copied: "Copied",
    change_type: "Type changed",
    change_untracked: "New: not tracked by Git yet",
    change_conflict: "In conflict: resolve it, then stage it",
    diff_title: "Changes: {}",
    diff_help: "In red what was removed, in green what was added, since the last commit.",
    diff_none: "No differences with the last commit.",
    diff_open_file: "Open File",
    diff_skipped: "··· unchanged lines: {}",
    hunk_added: "Lines added: {}",
    hunk_modified: "Lines modified: {}",
    hunk_deleted: "Lines deleted: {}",
    hunk_was: "In the last commit:",
    hunk_revert: "Revert This Change",
    hunk_revert_help: "Puts these lines back as in the last commit. Ctrl+Z undoes it.",
    hunk_diff: "All Changes in File",
    hunk_keys: "Alt+F5 / Alt+Shift+F5: next / previous change",
    gutter_help: "Changed since the last commit: click to see and revert",
    menu_selection: "Selection",
    carets_mouse_help: "Alt+click: add or remove a caret
Alt+Shift+drag: column selection
Escape: back to one caret",
    carets: "{} carets",
    menu_go: "Go",
    find_hint: "Find",
    replace_hint: "Replace with",
    match_case: "Match case",
    whole_word: "Whole word",
    previous_match: "Previous match (Shift+Enter)",
    next_match: "Next match (Enter)",
    replace_one: "Replace",
    replace_all: "Replace all",
    show_replace: "Show replace",
    no_matches: "No results",
    match_count: "{} of {}",
    replaced: "{} replaced",
    files_hint: "Name of a file of the project…",
    files_loading: "Reading the files of the project…",
    files_no_folder: "Open a folder to find its files.",
    line_hint: "Line number (1 to {}), or line:column",
    go_to_line: "Go to line {}",
    project_search_hint: "Search the project",
    search_results: "{} results in {} files",
    search_running: "Searching…",
    search_truncated: "Only the first {} results are shown.",
    search_empty: "Type some text: every file of the project is read, but the excluded folders.",
    interface_language: "Interface language",
    ui_scale: "Interface size",
    font_size: "Editor text size",
    editor_section: "Editor",
    tab_size: "Tab width",
    insert_spaces: "Insert spaces",
    line_numbers: "Line numbers",
    highlight_line: "Highlight the current line",
    files_section: "Files",
    excluded: "Hidden from the explorer",
    large_file_limit: "Largest file to open (MB)",
    final_newline: "Final newline on save",
    trim_whitespace: "Trim trailing whitespace",
    settings_file_hint: "Every setting is also in a TOML file, which VYRON can edit.",
    path: "Path",
    size: "Size",
    lines: "Lines",
    encoding: "Encoding",
    line_ending: "Line endings",
    language: "Language",
    no_document: "No active document.",
    ai_privacy: "VYRON's AI will be hybrid — local models or external providers, your choice — and never required. No code will be sent without your permission.",
    docs_text: "The documentation of the symbol under the cursor will appear here.",
    tools_text: "The tools of the project (tasks, tests, Build Flow) will appear here.",
    palette_hint: "Type the name of a command…",
    no_results: "No command matches.",
    about_text: "The next-generation development environment, written exclusively in Rust. Fast, stable, extensible, and usable offline.",
    clear: "Clear",
    no_problems: "No problems.",
    system_language: "System language",
    open_settings_file: "Open the file",
    settings_search: "Search settings",
    layout_section: "Layout",
    cursor_blink: "Blinking cursor",
    d_theme: "The colors of the interface and the editor.",
    d_locale: "The language of the interface; the system's by default.",
    d_ui_scale: "The size of the whole interface.",
    d_font_size: "The size of the text of the editor, in points.",
    d_tab_size: "The width of a tab stop, in spaces.",
    d_insert_spaces: "Tab inserts spaces instead of a tab character.",
    d_line_numbers: "Line numbers in the gutter.",
    d_highlight: "Highlights the line of the caret.",
    d_cursor_blink: "The caret of the editor blinks.",
    open_editors: "Open Editors",
    common_section: "Commonly Used",
    l_minimap: "Minimap",
    d_minimap: "The whole file in small, on the right, with the names of its sections (// #region, // MARK:). A click goes there.",
    l_guides: "Indentation guides",
    d_guides: "Vertical lines at each level of indentation.",
    l_smooth_caret: "Smooth caret",
    d_smooth_caret: "The caret glides to its new place.",
    l_match_brackets: "Matching Brackets",
    d_match_brackets: "A frame around the bracket at the caret and the one that matches it.",
    l_occurrences: "Word Occurrences",
    d_occurrences: "The other places of the word under the caret are lit.",
    l_auto_close: "Close Pairs",
    d_auto_close: "Brackets, braces and quotes close by themselves; a selection is wrapped.",
    welcome_tips: "Tips",
    tip_palette: "Everything is in the palette: type what you are looking for.",
    tip_settings: "Each setting has a description, and the search finds them all.",
    comfort_section: "Comfort",
    l_break_every: "Break every",
    d_break_every: "Minutes of work before VYRON suggests a break; 0: never.",
    l_break_length: "Break length",
    d_break_length: "In minutes.",
    l_eye_rest: "Eye rest",
    d_eye_rest: "Every 20 minutes, a quiet reminder to look far away for 20 seconds.",
    break_title: "Time for a break",
    break_text: "You have been coding for {} minutes. Stand up, move, look far away: you will come back with a clear mind.",
    break_start: "Take a break",
    break_later: "In 10 minutes",
    break_resume: "Resume",
    break_running: "Break: {} left",
    break_over: "The break is over. Welcome back!",
    eye_rest: "Look far away for 20 seconds",
    session_time: "{} min of work since the last break",
    focus_exit: "Leave focus mode",
    tip_focus: "Focus mode hides everything but your code.",
    minutes: "min",
    d_large_file: "Larger files are not opened as text.",
    d_final_newline: "Ends the file with a line break on save.",
    d_trim: "Removes the spaces at the end of lines on save.",
    d_exclude: "Names hidden from the explorer, one per line; * and ? are wildcards.",
    l_nesting: "File nesting",
    d_nesting: "Puts related files under their parent: Cargo.lock under Cargo.toml, main.js under main.ts.",
    l_nesting_expand: "Expand nested files",
    d_nesting_expand: "Shows nested files as soon as a folder opens.",
    l_patterns: "Nesting patterns",
    d_patterns: "The parent (one * at most) and its children, separated by commas, with ${capture}, ${basename}, ${extname}, ${dirname}.",
    add_rule: "Add a rule",
    reset: "Reset",
    d_shortcuts: "Mod is Cmd on macOS, Ctrl elsewhere. Empty: no shortcut.",
    sources: "Files read",
    enable: "Turn on",
    disable: "Turn off",
};

/// Los textos en español.
pub static ES: Strings = Strings {
    menu_file: "Archivo",
    menu_edit: "Edición",
    menu_view: "Ver",
    menu_help: "Ayuda",
    recent_menu: "Carpetas recientes",
    commands: [
        "Nuevo archivo",
        "Abrir archivo…",
        "Abrir carpeta…",
        "Guardar",
        "Guardar como…",
        "Guardar todo",
        "Cerrar pestaña",
        "Cerrar carpeta",
        "Salir",
        "Deshacer",
        "Rehacer",
        "Seleccionar todo",
        "Ir al archivo…",
        "Ir a la línea…",
        "Ir al cambio siguiente",
        "Ir al cambio anterior",
        "Buscar",
        "Reemplazar",
        "Buscar siguiente",
        "Buscar anterior",
        "Seleccionar la siguiente aparición",
        "Seleccionar todas las apariciones",
        "Añadir un cursor arriba",
        "Añadir un cursor abajo",
        "Dejar un solo cursor",
        "Buscar en el proyecto",
        "Comentar / descomentar",
        "Duplicar la línea",
        "Subir la línea",
        "Bajar la línea",
        "Eliminar la línea",
        "Paleta de comandos",
        "Barra lateral izquierda",
        "Barra lateral derecha",
        "Panel inferior",
        "Tema claro / oscuro",
        "Ampliar",
        "Reducir",
        "Tamaño normal",
        "Pestaña siguiente",
        "Pestaña anterior",
        "Preferencias",
        "Abrir el archivo de configuración",
        "Recargar la configuración",
        "Explorador",
        "Actualizar el explorador",
        "Mostrar Git",
        "Git: confirmar",
        "Git: preparar todos los cambios",
        "Git: ver las diferencias del archivo",
        "Git: deshacer el cambio bajo el cursor",
        "Git: actualizar",
        "Mostrar u ocultar el terminal",
        "Nuevo terminal",
        "Cerrar el terminal",
        "Borrar el terminal",
        "Ejecutar la selección en el terminal",
        "Ejecutar una tarea…",
        "Ejecutar la compilación",
        "Ejecutar las pruebas",
        "Repetir la última tarea",
        "Mostrar las sugerencias",
        "Ir a la definición",
        "Buscar todos los usos",
        "Renombrar el símbolo",
        "Formatear el documento",
        "Mostrar la ayuda del símbolo",
        "Problema siguiente",
        "Problema anterior",
        "Mostrar los problemas",
        "Servidor de lenguaje: estado e instalación",
        "Reiniciar los servidores de lenguaje",
        "Modo concentración",
        "Tomar una pausa",
        "Abrir la guía",
        "Todos los atajos de teclado",
        "Acerca de VYRON",
    ],
    explorer: "Explorador",
    search: "Búsqueda",
    git: "Git",
    extensions: "Extensiones",
    projects: "Proyectos",
    ai: "IA",
    docs: "Documentación",
    inspector: "Inspector",
    tools: "Herramientas",
    terminal: "Terminal",
    problems: "Problemas",
    debug: "Depuración",
    output: "Salida",
    coming_in_phase: "Llega con la fase {}: {}.",
    phase_names: [
        "Fundamentos",
        "Editor",
        "Inteligencia del lenguaje",
        "Terminal y proyectos",
        "Git",
        "Depurador",
        "Extensiones",
        "Inteligencia artificial",
        "Funciones exclusivas",
        "Producción",
    ],
    welcome_start: "Empezar",
    welcome_recent: "Recientes",
    welcome_no_recent: "Ninguna carpeta reciente.",
    welcome_shortcuts: "Atajos",
    welcome_phase: "Fase 1 — Fundamentos: ventanas, interfaz, configuración y archivos.",
    no_folder: "Ninguna carpeta abierta.",
    empty_folder: "Esta carpeta está vacía.",
    loading: "Cargando…",
    collapse_all: "Contraer todo",
    untitled: "Sin título",
    unsaved_text: "{} tiene cambios sin guardar.",
    unsaved_title: "Cambios sin guardar",
    unsaved_many: "{} documentos tienen cambios sin guardar.",
    save: "Guardar",
    dont_save: "No guardar",
    cancel: "Cancelar",
    close: "Cerrar",
    line_col: "Lín {}, Col {}",
    selected: "{} seleccionados",
    spaces: "Espacios: {}",
    tab_size_status: "Tabulación: {}",
    no_branch: "Sin repositorio Git",
    ready: "Listo",
    file_too_large: "{} es demasiado grande ({} MB, el límite es {} MB).",
    file_binary: "{} parece un archivo binario: VYRON no lo abre como texto.",
    file_error: "No se pudo leer {}: {}",
    save_error: "No se pudo guardar {}: {}",
    saved: "{} guardado.",
    file_lossy: "Algunos caracteres de {} no eran válidos: se reemplazaron.",
    settings_reloaded: "Configuración recargada.",
    settings_problem: "La configuración tiene un problema: {}",
    settings_title: "Preferencias",
    appearance: "Apariencia",
    theme: "Tema",
    themes_all: "Todos",
    themes_dark: "Oscuros",
    themes_light: "Claros",
    welcome_guide: "¿Nuevo aquí? {} abre la guía: cada función explicada.",
    guide_title: "Guía de VYRON",
    guide_search: "Buscar un comando o una tecla…",
    guide_try: "Probar",
    guide_no_key: "sin atajo",
    guide_nothing: "Ningún comando coincide. Prueba otra palabra, o una tecla como «F2».",
    guide_keys_note: "Cada atajo puede cambiarse en el archivo de ajustes, sección [keybindings]: por ejemplo \"editor.rename\" = \"Mod+R\". Mod significa Ctrl, o Cmd en Mac.",
    guide_help_hint: "{}: ayuda",
    guide_open: "Abrir la guía",
    guide_more_tips: "Más consejos",
    gt_start: "Primeros pasos",
    gt_write: "Escribir código",
    gt_carets: "Varios cursores",
    gt_search: "Buscar y navegar",
    gt_lsp: "Entender el código",
    gt_git: "Git",
    gt_terminal: "Terminal",
    gt_comfort: "Comodidad",
    gt_all: "Todos los atajos",
    gi_start: "Abre una carpeta: es tu proyecto. El explorador, a la izquierda, muestra sus archivos; un clic abre uno. ¿No sabes dónde está algo? La paleta de comandos conoce todo lo que VYRON sabe hacer: escribe unas letras de lo que buscas.",
    gi_write: "Los paréntesis y las comillas se cierran solos, la sangría sigue la línea anterior. Un punto en la pestaña indica un archivo sin guardar; nada se pierde si cierras por error, VYRON pregunta antes. Deshacer retrocede tanto como quieras.",
    gi_carets: "Varios cursores escriben a la vez en varios sitios: para renombrar una variable en una función, añadir una palabra al final de diez líneas… Pon el cursor en una palabra y añade la siguiente aparición, tantas veces como haga falta. Esc vuelve a un solo cursor.

Con el ratón: Alt+clic añade o quita un cursor; Alt+Mayús+arrastrar selecciona una columna.",
    gi_search: "Busca en el archivo o en todo el proyecto. Para ir rápido: «Ir al archivo» encuentra un archivo con unas letras de su nombre, aunque estén desordenadas; «Ir a la línea» salta a un número (línea:columna también funciona).",
    gi_lsp: "Un servidor de lenguaje lee tu código como el compilador: subraya los errores mientras escribes, sugiere lo que sigue, conoce cada definición. Deja el ratón sobre un nombre para leer su ayuda; Ctrl+clic lleva allí. Si no ocurre nada, la barra de estado indica qué servidor instalar.",
    gi_git: "Git guarda el historial de tus archivos. En el margen, una barra verde marca las líneas añadidas, azul las cambiadas, un triángulo rojo las eliminadas: haz clic para ver el antes y el después, o deshacer. La vista Git reúne los archivos cambiados y la confirmación.",
    gi_terminal: "El terminal abre el shell de tu ordenador en la carpeta del proyecto, en la parte inferior de la ventana. Ctrl+clic en archivo:línea en la salida de un compilador abre ese punto del archivo. El botón «?» del terminal explica más.",
    gi_comfort: "VYRON está hecho para jornadas largas: el modo concentración solo deja el código, se proponen pausas para los ojos, los temas claros y oscuros cambian con una tecla. Todo se ajusta en las preferencias, cada ajuste con su explicación.",
    tip_lsp: "Deja el ratón sobre un nombre: aparece su ayuda. Ctrl+clic lleva a su definición.",
    tip_rename: "F2 renombra una variable o una función en todas partes donde se usa, sin tocar las demás.",
    tip_carets: "Ctrl+D sobre una palabra selecciona la siguiente igual: escribe y todas cambian a la vez.",
    tip_goto: "Ctrl+P y unas letras abre cualquier archivo del proyecto.",
    tip_terminal: "Ctrl+` abre el terminal y vuelve a él; otra vez, y estás en el código.",
    tip_git: "Haz clic en una barra de color del margen para ver qué cambió desde la última confirmación.",
    tip_problems: "F8 va al siguiente error del archivo, con su explicación.",
    tip_lines: "Alt+↑ y Alt+↓ mueven la línea; Ctrl+/ la comenta.",
    tip_guide: "F1 abre la guía: cada función explicada, y todos los atajos.",
    lsp_renamed_one: "Renombrado: {} cambios en este archivo. Ctrl+Z deshace.",
    l_inline_problems: "Problemas al final de la línea",
    l_restore_session: "Continuar donde lo dejaste",
    d_restore_session: "Al iniciar, vuelve a abrir la última carpeta y sus archivos, con el cursor donde estaba. Cada carpeta reciente recupera también sus pestañas.",
    d_inline_problems: "Los errores y avisos del servidor de lenguaje se escriben al final de su línea, además de la onda bajo el texto.",
    lsp_cannot_format: "{} no sabe formatear este archivo.",
    lsp_card_hint: "Esc para cerrar",
    lsp_copy: "Copiar",
    lsp_counts: "Errores: {}, avisos: {}",
    lsp_counts_help: "Errores y avisos de todos los archivos abiertos. Haz clic para ver la lista; F8 va al siguiente.",
    lsp_definitions: "Definiciones",
    lsp_failed: "El servidor de lenguaje se detuvo. Reinícielo; si vuelve a ocurrir, compruebe que está actualizado.",
    lsp_formatted: "Documento formateado.",
    lsp_formatted_nothing: "El documento ya estaba bien formateado.",
    lsp_keys: "Ctrl+Espacio: sugerencias · F12 o Ctrl+clic: definición · Mayús+F12: referencias · F2: renombrar · Mayús+Alt+F: formatear · Ctrl+I: ayuda del símbolo · F8: siguiente problema. (Cmd en lugar de Ctrl en Mac.)",
    lsp_loading: "El servidor está pensando…",
    lsp_menu_hint: "↑↓ elegir · Intro o Tab insertar · Esc cerrar",
    lsp_missing_title: "Ningún servidor de lenguaje para {}",
    lsp_no_definition: "No se encontró ninguna definición aquí. Pon el cursor sobre un nombre.",
    lsp_no_problem_here: "Ningún error ni aviso en este archivo.",
    lsp_no_references: "No se encontró ningún uso.",
    lsp_page: "Página del proyecto",
    lsp_places_hint: "Haz clic en una línea para ir allí · Esc para cerrar",
    lsp_problems_help: "Los errores y avisos aparecen aquí mientras escribe, en cuanto haya un servidor de lenguaje instalado para el lenguaje del archivo.",
    lsp_references_of: "Usos de «{}» ({})",
    lsp_rename_hint: "Intro para renombrar en todas partes · Esc para cancelar",
    lsp_rename_nothing: "Nada que renombrar aquí.",
    lsp_rename_title: "Nuevo nombre",
    lsp_renamed: "Renombrado: {} cambios en {} archivos. Ctrl+Z deshace en los archivos abiertos.",
    lsp_restart: "Reiniciar el servidor",
    lsp_restarted: "Servidores de lenguaje reiniciados.",
    lsp_retry: "Buscar de nuevo",
    lsp_root: "Proyecto: {}",
    lsp_run_in_terminal: "Ejecutar en la terminal",
    lsp_see_page: "Siga las instrucciones de la página del proyecto.",
    lsp_server_of: "{} — servidor de lenguaje para {}",
    lsp_starting: "{} está arrancando; inténtelo de nuevo en un momento.",
    lsp_status_busy: "El servidor de lenguaje está analizando el proyecto. Haz clic para saber más.",
    lsp_status_missing: "Sin servidor para {}",
    lsp_status_missing_help: "Sin servidor de lenguaje: ni sugerencias ni errores en directo. Haz clic para ver cómo instalarlo.",
    lsp_status_ready: "El servidor de lenguaje está listo: sugerencias, errores en directo, definiciones, renombrado. Haz clic para ver los atajos.",
    lsp_still_missing: "Todavía ningún servidor para {}. Una vez instalado, debe estar en el PATH; reinicie VYRON si hace falta.",
    lsp_unsupported: "VYRON aún no conoce ningún servidor de lenguaje para {}.",
    lsp_what: "Un servidor de lenguaje lee tu código como el compilador: sugiere lo que sigue mientras escribes, subraya los errores, encuentra definiciones y usos, y renombra en todas partes sin romper nada.",
    term_new: "Nuevo terminal (Ctrl+Mayús+`)",
    term_kill: "Cerrar este terminal (detiene su shell)",
    term_clear: "Borrar la pantalla y el historial",
    term_help_button: "Cómo usar el terminal",
    term_help_title: "El terminal en breve",
    term_help: "Es el shell de tu ordenador, abierto en la carpeta del proyecto.
Ctrl+` lo muestra u oculta; Ctrl+Mayús+` abre otro, en una pestaña.
Ctrl+C copia el texto seleccionado; sin selección, detiene el programa en curso. Ctrl+V pega.
Arrastrar selecciona; doble clic: una palabra; triple clic: la línea.
La rueda, o Mayús+Re Pág y Mayús+Av Pág, suben por el historial; escribir vuelve abajo.
Ctrl+clic en una ruta como src/main.rs:12:5 la abre en el editor, en la línea correcta; en una dirección web, en el navegador.
En el editor, «Ejecutar la selección en el terminal» envía las líneas elegidas.
Ctrl+Mayús+B compila el proyecto; «Ejecutar una tarea…» lista lo que sabe hacer (Cargo, npm, Make, just, Go), cada tarea en su propia pestaña.
Los atajos de VYRON (paleta, archivos, paneles) siguen funcionando; las demás teclas van al shell.",
    term_starting: "Iniciando el shell…",
    term_failed: "El shell no pudo iniciarse: {}",
    term_failed_help: "Comprueba que el shell existe (la variable SHELL en Linux y macOS) y vuelve a intentarlo.",
    term_retry: "Reintentar",
    term_exited: "El shell terminó (código {}).",
    term_exited_plain: "El shell terminó.",
    term_restart_hint: "Intro inicia otro, o cierra la pestaña.",
    term_restart: "Reiniciar",
    term_copy: "Copiar",
    term_paste_hint: "Pegar: Ctrl+V",
    term_open_hint: "Ctrl+clic para abrir",
    term_not_found: "Archivo no encontrado: {}",
    term_bottom: "Volver abajo ({} líneas más arriba)",
    term_none: "No hay ningún terminal abierto.",
    term_none_help: "Un terminal ejecuta el shell de tu ordenador en la carpeta del proyecto: para compilar, lanzar las pruebas, usar Git…",
    term_open: "Abrir un terminal",
    tasks: "Tareas",
    tasks_hint: "Nombre de una tarea del proyecto…",
    tasks_yours: "proyecto",
    tasks_no_folder: "Abre una carpeta para ejecutar sus tareas.",
    tasks_none: "No se encontró ninguna tarea. VYRON lee Cargo.toml, package.json, Makefile, justfile y go.mod; también puedes escribir las tuyas en .vyron/tasks.toml.",
    tasks_no_build: "Este proyecto no tiene tarea de compilación: elige una en la lista.",
    tasks_no_test: "Este proyecto no tiene tarea de pruebas: elige una en la lista.",
    tasks_file_problem: "No se pudo leer {}: {}",
    term_nothing_to_run: "Abre un archivo y selecciona líneas para ejecutar.",
    git_status_help: "La rama Git y cuántos archivos cambiaron: haz clic para abrir la vista Git (Ctrl+Mayús+G).",
    git_no_folder: "Abre una carpeta para ver aquí su historial Git.",
    git_missing: "Git no está instalado en este ordenador.",
    git_missing_help: "Instálalo desde git-scm.com (o con el gestor de paquetes del sistema) y vuelve a abrir la carpeta: VYRON usa el Git del ordenador, con su propia configuración.",
    git_reading: "Leyendo el repositorio…",
    git_not_repo: "Esta carpeta no es un repositorio Git.",
    git_not_repo_help: "Un repositorio guarda el historial de tus archivos: cada versión confirmada se puede encontrar, comparar o restaurar. Inicializarlo no cambia nada en tus archivos.",
    git_init: "Inicializar un repositorio",
    git_init_help: "Crea una carpeta .git oculta, donde Git guardará el historial.",
    git_initialized: "Repositorio Git inicializado.",
    git_upstream: "Sigue a {}: por enviar {}, por recibir {}",
    git_no_upstream: "Esta rama no sigue ninguna rama remota.",
    git_refresh: "Actualizar",
    git_help_title: "¿Cómo funciona?",
    git_help: "1. Modifica tus archivos: aparecen en «Cambios».
2. Elige lo que va en la próxima confirmación con «+» (preparar). Si no eliges nada, va todo.
3. Escribe en una frase lo que cambió y luego «Confirmar» (Ctrl+Intro).

Un clic en un archivo muestra sus diferencias; un doble clic lo abre. En el editor, el margen muestra las líneas añadidas (verde), modificadas (azul) y eliminadas (rojo): un clic permite deshacerlas.",
    git_message_hint: "Lo que cambió (Ctrl+Intro para confirmar)",
    git_message_help: "Una frase corta: «Corrige el cálculo del descuento». Quedará en el historial.",
    git_commit: "Confirmar",
    git_commit_all: "Confirmar todo",
    git_commit_help: "Guarda en el historial los cambios preparados, con su mensaje.",
    git_commit_all_help: "No hay nada preparado: todos los cambios se prepararán y se confirmarán.",
    git_amend: "Modificar la última confirmación",
    git_amend_help: "Reemplaza la última confirmación en lugar de añadir una: para un olvido. Evítelo si ya se envió.",
    git_amend_keep: "Sin mensaje, se conserva el de la última confirmación.",
    git_clean: "Nada que confirmar: todo está como en la última confirmación.",
    git_message_empty: "Escribe primero un mensaje que diga lo que cambió.",
    git_done: "Git: {}",
    git_failed: "Git se negó: {}",
    git_staged: "Preparados",
    git_staged_help: "Lo que irá en la próxima confirmación.",
    git_changes: "Cambios",
    git_changes_help: "Lo que cambió desde la última confirmación y aún no está preparado.",
    git_stage: "Preparar: añadir a la próxima confirmación",
    git_stage_all: "Preparar todo",
    git_unstage: "Quitar de la próxima confirmación (el archivo no cambia)",
    git_unstage_all: "Quitar todo de la próxima confirmación",
    git_discard: "Descartar los cambios de este archivo…",
    git_file_help: "Clic: ver las diferencias · Doble clic: abrir",
    git_discard_question: "¿Descartar los cambios de {}?",
    git_discard_warning: "El archivo volverá a su contenido de la última confirmación (un archivo nuevo se eliminará). Los cambios no preparados se perderán para siempre.",
    git_discard_yes: "Descartar los cambios",
    change_modified: "Modificado",
    change_added: "Añadido",
    change_deleted: "Eliminado",
    change_renamed: "Renombrado",
    change_copied: "Copiado",
    change_type: "Tipo cambiado",
    change_untracked: "Nuevo: aún no seguido por Git",
    change_conflict: "En conflicto: resuélvalo y luego prepárelo",
    diff_title: "Diferencias: {}",
    diff_help: "En rojo lo que se quitó, en verde lo que se añadió, desde la última confirmación.",
    diff_none: "Ninguna diferencia con la última confirmación.",
    diff_open_file: "Abrir el archivo",
    diff_skipped: "··· líneas iguales: {}",
    hunk_added: "Líneas añadidas: {}",
    hunk_modified: "Líneas modificadas: {}",
    hunk_deleted: "Líneas eliminadas: {}",
    hunk_was: "En la última confirmación:",
    hunk_revert: "Deshacer este cambio",
    hunk_revert_help: "Vuelve a poner estas líneas como en la última confirmación. Ctrl+Z lo deshace.",
    hunk_diff: "Todas las diferencias del archivo",
    hunk_keys: "Alt+F5 / Alt+Mayús+F5: cambio siguiente / anterior",
    gutter_help: "Cambiado desde la última confirmación: haz clic para ver y deshacer",
    menu_selection: "Selección",
    carets_mouse_help: "Alt+clic: añadir o quitar un cursor
Alt+Mayús+arrastrar: selección en columna
Esc: volver a un solo cursor",
    carets: "{} cursores",
    menu_go: "Ir",
    find_hint: "Buscar",
    replace_hint: "Reemplazar por",
    match_case: "Distinguir mayúsculas",
    whole_word: "Palabra completa",
    previous_match: "Coincidencia anterior (Mayús+Intro)",
    next_match: "Siguiente coincidencia (Intro)",
    replace_one: "Reemplazar",
    replace_all: "Reemplazar todo",
    show_replace: "Mostrar reemplazo",
    no_matches: "Sin resultados",
    match_count: "{} de {}",
    replaced: "{} reemplazos",
    files_hint: "Nombre de un archivo del proyecto…",
    files_loading: "Leyendo los archivos del proyecto…",
    files_no_folder: "Abre una carpeta para buscar sus archivos.",
    line_hint: "Número de línea (1 a {}), o línea:columna",
    go_to_line: "Ir a la línea {}",
    project_search_hint: "Buscar en el proyecto",
    search_results: "{} resultados en {} archivos",
    search_running: "Buscando…",
    search_truncated: "Solo se muestran los {} primeros resultados.",
    search_empty: "Escribe un texto: se lee cada archivo del proyecto, salvo las carpetas excluidas.",
    interface_language: "Idioma de la interfaz",
    ui_scale: "Tamaño de la interfaz",
    font_size: "Tamaño del texto del editor",
    editor_section: "Editor",
    tab_size: "Ancho de tabulación",
    insert_spaces: "Insertar espacios",
    line_numbers: "Números de línea",
    highlight_line: "Resaltar la línea actual",
    files_section: "Archivos",
    excluded: "Ocultos en el explorador",
    large_file_limit: "Tamaño máximo de un archivo (MB)",
    final_newline: "Salto de línea final al guardar",
    trim_whitespace: "Quitar los espacios al final de línea",
    settings_file_hint: "Todos los ajustes están también en un archivo TOML, editable en VYRON.",
    path: "Ruta",
    size: "Tamaño",
    lines: "Líneas",
    encoding: "Codificación",
    line_ending: "Fin de línea",
    language: "Lenguaje",
    no_document: "Ningún documento activo.",
    ai_privacy: "La IA de VYRON será híbrida — modelos locales o proveedores externos, a elección — y nunca obligatoria. Ningún código se enviará sin tu permiso.",
    docs_text: "Aquí aparecerá la documentación del símbolo bajo el cursor.",
    tools_text: "Aquí aparecerán las herramientas del proyecto (tareas, pruebas, Build Flow).",
    palette_hint: "Escribe el nombre de un comando…",
    no_results: "Ningún comando coincide.",
    about_text: "El entorno de desarrollo de nueva generación, escrito exclusivamente en Rust. Rápido, estable, extensible y utilizable sin conexión.",
    clear: "Borrar",
    no_problems: "Ningún problema.",
    system_language: "Idioma del sistema",
    open_settings_file: "Abrir el archivo",
    settings_search: "Buscar un ajuste",
    layout_section: "Disposición",
    cursor_blink: "Cursor parpadeante",
    d_theme: "Los colores de la interfaz y del editor.",
    d_locale: "El idioma de la interfaz; el del sistema por defecto.",
    d_ui_scale: "El tamaño de toda la interfaz.",
    d_font_size: "El tamaño del texto del editor, en puntos.",
    d_tab_size: "El ancho de una tabulación, en espacios.",
    d_insert_spaces: "Tab inserta espacios en lugar de una tabulación.",
    d_line_numbers: "Los números de línea en el margen.",
    d_highlight: "Resalta la línea del cursor.",
    d_cursor_blink: "El cursor del editor parpadea.",
    open_editors: "Editores abiertos",
    common_section: "Más usados",
    l_minimap: "Minimapa",
    d_minimap: "Todo el archivo en pequeño, a la derecha, con el nombre de sus secciones (// #region, // MARK:). Un clic lleva allí.",
    l_guides: "Guías de sangría",
    d_guides: "Líneas verticales en cada nivel de sangría.",
    l_smooth_caret: "Cursor fluido",
    d_smooth_caret: "El cursor se desliza hasta su nuevo lugar.",
    l_match_brackets: "Paréntesis emparejados",
    d_match_brackets: "Un marco alrededor del paréntesis del cursor y del que le corresponde.",
    l_occurrences: "Apariciones de la palabra",
    d_occurrences: "Los demás lugares de la palabra bajo el cursor se iluminan.",
    l_auto_close: "Cerrar los pares",
    d_auto_close: "Paréntesis, corchetes, llaves y comillas se cierran solos; una selección queda envuelta.",
    welcome_tips: "Consejos",
    tip_palette: "Todo está en la paleta: escribe lo que buscas.",
    tip_settings: "Cada ajuste tiene una descripción, y la búsqueda los encuentra todos.",
    comfort_section: "Comodidad",
    l_break_every: "Pausa cada",
    d_break_every: "Minutos de trabajo antes de que VYRON proponga una pausa; 0: nunca.",
    l_break_length: "Duración de la pausa",
    d_break_length: "En minutos.",
    l_eye_rest: "Descanso visual",
    d_eye_rest: "Cada 20 minutos, un aviso discreto: mirar a lo lejos durante 20 segundos.",
    break_title: "Hora de una pausa",
    break_text: "Llevas {} minutos programando. Levántate, muévete, mira a lo lejos: volverás con la mente despejada.",
    break_start: "Tomar una pausa",
    break_later: "En 10 minutos",
    break_resume: "Reanudar",
    break_running: "Pausa: quedan {}",
    break_over: "La pausa ha terminado. ¡Bienvenido de nuevo!",
    eye_rest: "Mira a lo lejos 20 segundos",
    session_time: "{} min de trabajo desde la última pausa",
    focus_exit: "Salir del modo concentración",
    tip_focus: "El modo concentración oculta todo salvo tu código.",
    minutes: "min",
    d_large_file: "Por encima, un archivo no se abre como texto.",
    d_final_newline: "Termina el archivo con un salto de línea al guardar.",
    d_trim: "Quita los espacios al final de las líneas al guardar.",
    d_exclude: "Nombres ocultos en el explorador, uno por línea; * y ? son comodines.",
    l_nesting: "Anidamiento de archivos",
    d_nesting: "Coloca los archivos relacionados bajo su padre: Cargo.lock bajo Cargo.toml, main.js bajo main.ts.",
    l_nesting_expand: "Desplegar los archivos anidados",
    d_nesting_expand: "Muestra los archivos anidados en cuanto se abre una carpeta.",
    l_patterns: "Reglas de anidamiento",
    d_patterns: "El padre (un * como máximo) y sus hijos, separados por comas, con ${capture}, ${basename}, ${extname}, ${dirname}.",
    add_rule: "Añadir una regla",
    reset: "Restablecer",
    d_shortcuts: "Mod es Cmd en macOS y Ctrl en los demás. Vacío: sin atajo.",
    sources: "Archivos leídos",
    enable: "Activar",
    disable: "Desactivar",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_holes_in_order() {
        assert_eq!(fill("Ln {}, Col {}", &[&3, &14]), "Ln 3, Col 14");
        assert_eq!(fill("{} and {}", &[&"a"]), "a and {}");
        assert_eq!(fill("none", &[&1]), "none");
    }

    #[test]
    fn reads_locale_tags() {
        assert_eq!(Locale::from_tag("fr_FR.UTF-8"), Locale::Fr);
        assert_eq!(Locale::from_tag("es-ES"), Locale::Es);
        assert_eq!(Locale::from_tag("de_DE"), Locale::En);
        assert_eq!(Locale::from_tag(""), Locale::En);
    }

    #[test]
    fn every_language_names_every_command_and_phase() {
        for locale in Locale::ALL {
            let s = locale.strings();
            assert!(s.commands.iter().all(|c| !c.is_empty()));
            assert!(s.coming(4).contains('4'));
            assert_eq!(s.line_col.matches("{}").count(), 2);
            assert_eq!(s.file_too_large.matches("{}").count(), 3);
        }
        assert_eq!(FR.command(CommandId::Save), "Enregistrer");
        assert_eq!(ES.command(CommandId::About), "Acerca de VYRON");
    }
}
