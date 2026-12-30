//! The languages of the interface: French, English and Spanish.
//!
//! Every text of the interface lives here, once per language. A text with
//! holes takes its values in order: `fill("Ln {}, Col {}", &[3, 14])`, and a
//! word after a count has its forms: `{} file{|s}`.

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

    /// The language of the system: the one of its settings on macOS and
    /// Windows, that of `LANG` and the like elsewhere. (An application
    /// opened from the Finder or the Start menu has no `LANG`.)
    pub fn of_system() -> Locale {
        static SYSTEM: std::sync::OnceLock<Locale> = std::sync::OnceLock::new();
        *SYSTEM.get_or_init(|| Locale::preferred(sys_locale::get_locales()))
    }

    /// The first language VYRON speaks among those preferred, such as
    /// `fr-FR`; English when it speaks none.
    fn preferred(tags: impl IntoIterator<Item = String>) -> Locale {
        tags.into_iter()
            .find_map(|tag| Locale::from_tag(&tag))
            .unwrap_or_default()
    }

    /// The language of a tag such as `fr_FR.UTF-8` or `es-ES`, if VYRON
    /// speaks it.
    pub fn from_tag(tag: &str) -> Option<Locale> {
        match tag
            .split(['-', '_', '.'])
            .next()?
            .to_ascii_lowercase()
            .as_str()
        {
            "fr" => Some(Locale::Fr),
            "es" => Some(Locale::Es),
            "en" => Some(Locale::En),
            _ => None,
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

/// Puts the values in the holes (`{}`) of a text, in order, and gives the
/// words that follow a count the form it asks for: `{} file{|s}`, one then
/// several. In French nothing goes as one does (`0 fichier`): build.rs writes
/// the form of nothing before the two others.
pub fn fill(template: &str, values: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut values = values.iter();
    let mut last = String::new();
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let inside = rest.find('}').map(|end| &rest[..end]);
        match inside {
            Some("") => match values.next() {
                Some(v) => {
                    last = v.to_string();
                    out.push_str(&last);
                }
                None => out.push_str("{}"),
            },
            Some(forms) if is_forms(forms) => out.push_str(form(forms, &last)),
            _ => {
                out.push('{');
                continue;
            }
        }
        rest = &rest[inside.map_or(0, str::len) + 1..];
    }
    out.push_str(rest);
    out
}

/// Whether what is between two braces is the forms of a word.
fn is_forms(inside: &str) -> bool {
    inside.contains('|')
        && inside
            .chars()
            .all(|c| c == '|' || c == ' ' || c == '\'' || c.is_alphabetic())
}

/// The form of a word for this count: its forms are for one and for several,
/// or for nothing, for one and for several.
fn form<'a>(forms: &'a str, count: &str) -> &'a str {
    let mut all = forms.rsplit('|');
    let several = all.next().unwrap_or_default();
    let one = all.next().unwrap_or(several);
    match count {
        "0" => all.next().unwrap_or(several),
        "1" => one,
        _ => several,
    }
}

impl Strings {
    /// A number with one figure after the point, as this language writes it.
    pub fn tenths(&self, n: f64) -> String {
        format!("{n:.1}").replace('.', self.decimal)
    }

    /// A count, for a person: from ten thousand on, its figures go by three,
    /// as this language writes them.
    pub fn count(&self, n: usize) -> String {
        let mut out = n.to_string();
        if n >= 10_000 {
            let mut at = out.len();
            while at > 3 {
                at -= 3;
                out.insert_str(at, self.thousands);
            }
        }
        out
    }
}

/// Every text of the interface, in one language.
#[derive(Debug)]
#[allow(missing_docs)]
pub struct Strings {
    /// Between the whole part of a number and the rest: `4.2`, `4,2`.
    pub decimal: &'static str,
    /// Between the thousands of a count: `15,369`, `15 369`.
    pub thousands: &'static str,
    // Menus.
    pub menu_file: &'static str,
    pub menu_edit: &'static str,
    pub menu_view: &'static str,
    pub menu_help: &'static str,
    /// All the menus in one, when the window is too narrow for them side by side.
    pub menu_all: &'static str,
    pub recent_menu: &'static str,
    /// The title of each command, in the order of [`CommandId::ALL`].
    pub commands: [&'static str; 415],

    // The places of the window.
    pub explorer: &'static str,
    pub search: &'static str,
    pub git: &'static str,
    pub extensions: &'static str,
    pub projects: &'static str,
    pub ai: &'static str,
    pub docs: &'static str,
    pub inspector: &'static str,
    /// The outline of the document, in the right sidebar.
    pub outline: &'static str,
    /// The outline cannot be had: no language server ready.
    pub outline_unavailable: &'static str,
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
    /// Explorer menu: a new file.
    pub ex_new_file: &'static str,
    /// Explorer menu: a new folder.
    pub ex_new_folder: &'static str,
    /// Explorer menu: rename.
    pub ex_rename: &'static str,
    /// Explorer menu, and the button: move to the trash.
    pub ex_trash: &'static str,
    /// Explorer menu: copy the full path.
    pub ex_copy_path: &'static str,
    /// Explorer menu: copy the path from the project.
    pub ex_copy_relative: &'static str,
    /// Explorer menu: cut a file or a folder to move it.
    pub ex_cut: &'static str,
    /// Explorer menu: copy a file or a folder to paste it elsewhere.
    pub ex_copy: &'static str,
    /// Explorer menu: paste here what was copied or cut; {} is its name.
    pub ex_paste_named: &'static str,
    /// Explorer menu: a copy next to it, then its name asked.
    pub ex_duplicate: &'static str,
    /// When what was copied or cut cannot go to that folder; {} is its name.
    pub ex_paste_cannot: &'static str,
    /// When a file to rename, move or delete is being saved; {} is its name.
    pub ex_being_saved: &'static str,
    /// When a file going to the trash is saved; {} is its name.
    pub ex_being_trashed: &'static str,
    /// Said when there is no earlier place where the text was changed to go to.
    pub no_edit_location: &'static str,
    /// The menu of a tab: close the tabs after it.
    pub tab_close_right: &'static str,
    /// The menu of a tab: pin it.
    pub tab_pin: &'static str,
    /// The menu of a tab: unpin it; the tip of its pin.
    pub tab_unpin: &'static str,
    /// Explorer menu: show in the file manager of the system.
    pub ex_reveal: &'static str,
    /// The menu of the explorer: search the files of this folder only.
    pub ex_search_in: &'static str,
    /// Explorer menu: a terminal in this folder.
    pub ex_terminal: &'static str,
    /// Title: new file in {} (a folder).
    pub ex_new_file_in: &'static str,
    /// Title: new folder in {}.
    pub ex_new_folder_in: &'static str,
    /// Title: rename {}.
    pub ex_rename_title: &'static str,
    /// The field of a new name.
    pub ex_name_hint: &'static str,
    /// Button: create.
    pub ex_create: &'static str,
    /// Button: rename.
    pub ex_rename_button: &'static str,
    /// No name typed.
    pub ex_name_empty: &'static str,
    /// A separator in a rename.
    pub ex_name_separator: &'static str,
    /// `.`, `..`.
    pub ex_name_outside: &'static str,
    /// A refused character {}.
    pub ex_name_character: &'static str,
    /// {} is already there.
    pub ex_name_exists: &'static str,
    /// An operation failed: {} the path, {} why.
    pub ex_failed: &'static str,
    /// Move {} to the trash?
    pub ex_trash_question: &'static str,
    /// What the trash does, for a file.
    pub ex_trash_file: &'static str,
    /// What the trash does, for a folder.
    pub ex_trash_folder: &'static str,
    /// {} was moved to the trash.
    pub ex_trashed: &'static str,
    /// A file or a folder being copied by the explorer: its name, the files copied.
    pub ex_copying: &'static str,
    /// A file or a folder going to the trash: its name.
    pub ex_trashing: &'static str,
    /// Explorer: the trash did not take it: the question, with its name.
    pub ex_for_good_question: &'static str,
    /// Explorer: Why the trash did not take it, as the system says.
    pub ex_for_good_why: &'static str,
    /// Explorer: What that does, for a file.
    pub ex_for_good_file: &'static str,
    /// Explorer: What that does, for a folder.
    pub ex_for_good_folder: &'static str,
    /// Explorer: The button that does it.
    pub ex_for_good: &'static str,
    /// Explorer: A file or a folder being deleted for good.
    pub ex_deleting: &'static str,
    /// Explorer: It was deleted for good.
    pub ex_deleted: &'static str,
    /// A copy stopped before its end: its name.
    pub ex_copy_stopped: &'static str,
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
    /// In place of [`Strings::no_branch`]: the folder is in a repository,
    /// where Git does not run before the person trusts it.
    pub git_waits: &'static str,
    /// Why Git waits, and how to trust the folder.
    pub git_waits_help: &'static str,
    pub ready: &'static str,

    // Messages.
    /// "{} is too large to open ({}, the limit is {} MB)."
    pub file_too_large: &'static str,
    /// "{} looks like a binary file: VYRON does not open it as text."
    pub file_binary: &'static str,
    /// "Could not read {}: {}"
    pub file_error: &'static str,
    /// "Could not save {}: {}"
    pub save_error: &'static str,
    /// "{} saved."
    pub saved: &'static str,
    /// "{} was deleted on the disk…"
    pub disk_deleted: &'static str,
    /// "{} changed on the disk, and has unsaved changes…"
    pub disk_changed_dirty: &'static str,
    /// "{} changed on the disk: read again."
    pub disk_reloaded: &'static str,
    /// "{} read again from the disk…" (the command).
    pub disk_reverted: &'static str,
    /// Setting: save without being asked.
    pub l_auto_save: &'static str,
    /// What it does.
    pub d_auto_save: &'static str,
    /// The choices of the setting: off, after a delay, on focus change.
    pub auto_save_modes: [&'static str; 3],
    /// Setting: the delay.
    pub l_auto_save_delay: &'static str,
    /// What it does.
    pub d_auto_save_delay: &'static str,
    /// "Auto save on: {} after the last change." ({} is the delay).
    pub auto_save_on: &'static str,
    /// Auto save turned off.
    pub auto_save_off: &'static str,
    /// The suggestions of the assistant as you type are on.
    pub inline_on: &'static str,
    /// They are off.
    pub inline_off: &'static str,
    /// Setting: the suggestions of the assistant as you type.
    pub l_ai_inline: &'static str,
    /// Help of that setting.
    pub d_ai_inline: &'static str,
    /// Under a suggestion: how to take it.
    pub inline_take: &'static str,
    /// How many line ends lost their spaces ({}).
    pub trimmed_lines: &'static str,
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
    /// Guide: the title of the Code Timeline.
    pub gt_timeline: &'static str,
    /// Guide: the Code Timeline.
    pub gi_timeline: &'static str,
    /// The guide: Dependency Guardian.
    pub gi_guardian: &'static str,
    /// The guide: what extensions are.
    pub gi_extensions: &'static str,
    /// The guide: what the Neovim mode is.
    pub gi_neovim: &'static str,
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
    /// The setting of the author of the line at its end.
    pub l_inline_blame: &'static str,
    /// The setting of the lines the tests run, in the margin.
    pub l_tried_lines: &'static str,
    pub l_sticky_scroll: &'static str,
    /// Setting: open again the folder and the files of last time.
    pub l_restore_session: &'static str,
    /// Setting: format before saving.
    pub l_format_on_save: &'static str,
    /// What it does.
    pub d_format_on_save: &'static str,
    /// What it does.
    pub d_restore_session: &'static str,
    /// Name of the setting: quitting keeps the unsaved changes.
    pub l_hot_exit: &'static str,
    /// Description of the setting: quitting keeps the unsaved changes.
    pub d_hot_exit: &'static str,
    /// Said at launch; {} is how many documents with unsaved changes came back.
    pub hot_exit_restored: &'static str,
    /// Said at launch when the last session stopped on an internal error;
    /// the report is open next to it.
    pub crash_reported: &'static str,
    /// Its description.
    pub d_inline_problems: &'static str,
    /// Settings: completion from the words of the open files.
    pub l_word_suggestions: &'static str,
    /// Settings: what completion from words does.
    pub d_word_suggestions: &'static str,
    /// What the author of the line at its end does.
    pub d_inline_blame: &'static str,
    /// What showing the lines the tests run does.
    pub d_tried_lines: &'static str,
    pub d_sticky_scroll: &'static str,
    /// A line not committed yet, at its end.
    pub blame_uncommitted: &'static str,
    /// How long ago: now, {} minutes, {} hours, yesterday, {} days, a month,
    /// {} months, a year, {} years.
    pub ago: [&'static str; 9],
    /// {} server cannot format.
    pub lsp_cannot_format: &'static str,
    /// The server of Python cannot format, and ruff is not installed.
    pub ruff_missing: &'static str,
    /// ruff could not format: {} why.
    pub ruff_failed: &'static str,
    /// ShellCheck or shfmt is not installed: which, and what installs them.
    pub shell_tools_missing: &'static str,
    /// shfmt is not installed: what installs it.
    pub shfmt_missing: &'static str,
    /// shfmt could not format: {} why.
    pub shfmt_failed: &'static str,
    /// "{} cannot list the symbols of this file."
    pub lsp_cannot_list_symbols: &'static str,
    /// The field of Go to Symbol.
    pub symbols_hint: &'static str,
    /// While the server reads the symbols.
    pub symbols_loading: &'static str,
    /// The file has no symbol.
    pub symbols_none: &'static str,
    /// Hint of the palette of the symbols of the project.
    pub project_symbols_hint: &'static str,
    /// No symbol of that name in the project.
    pub project_symbols_none: &'static str,
    /// Shown before anything is typed.
    pub project_symbols_type: &'static str,
    /// The server cannot search the symbols of the project (its name).
    pub lsp_cannot_search_symbols: &'static str,
    /// The server offers no code actions ({} its name).
    pub lsp_cannot_act: &'static str,
    /// The field of the palette, listing the code actions.
    pub actions_hint: &'static str,
    /// While the server looks for actions.
    pub actions_loading: &'static str,
    /// No action at the caret.
    pub actions_none: &'static str,
    /// The kinds of actions: a fix, a refactoring, the whole file, other.
    pub action_kinds: [&'static str; 4],
    /// An action was done ({} its title).
    pub action_done: &'static str,
    /// The names of the kinds of symbols, from 1 (file) to 26 (type parameter).
    pub symbol_kinds: [&'static str; 26],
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
    /// A work in the background stopped before its end (`{}`: what it was).
    pub task_lost: &'static str,
    /// Something said of a project that is not the one open: its name, and
    /// what is said.
    pub in_project: &'static str,
    /// What VYRON stopped because the person left its project (`{}`: the
    /// commands, or the tools).
    pub stopped_with_project: &'static str,
    /// What goes on in a project left (`{}`: the commands).
    pub goes_on: &'static str,
    /// A command was stopped, its project left for too long: which, minutes.
    pub stopped_away: &'static str,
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
    /// The keys of the list of words of the open files.
    pub words_menu_hint: &'static str,
    /// The hint under the list of the files of a folder, while a path is typed.
    pub paths_menu_hint: &'static str,
    /// Beside a file dragged from the explorer: what Shift does when it is let go in the text.
    pub drop_shift_hint: &'static str,
    /// Title: no server for {}.
    pub lsp_missing_title: &'static str,
    /// Message.
    pub lsp_no_definition: &'static str,
    /// Message.
    pub lsp_no_problem_here: &'static str,
    /// Message.
    pub lsp_no_references: &'static str,
    /// No type definition found.
    pub lsp_no_type_definition: &'static str,
    /// No implementation found.
    pub lsp_no_implementation: &'static str,
    /// Title of the list of implementations.
    pub lsp_implementations: &'static str,
    /// The server cannot answer this question (its name).
    pub lsp_cannot_go: &'static str,
    /// No link at the caret.
    pub no_link: &'static str,
    /// Message once the indentation is converted. {} is the number of lines changed.
    pub indent_converted: &'static str,
    /// The server cannot show calls, `{}` its name.
    pub lsp_cannot_call: &'static str,
    /// No function at the caret, for the calls.
    pub lsp_no_function: &'static str,
    /// No call of the function, `{}` its name.
    pub lsp_no_incoming: &'static str,
    /// The function calls nothing, `{}` its name.
    pub lsp_no_outgoing: &'static str,
    /// The title of the calls of a function: its name, how many.
    pub lsp_incoming_of: &'static str,
    /// The title of what a function calls: its name, how many.
    pub lsp_outgoing_of: &'static str,
    /// A server that has no type hierarchy.
    pub lsp_cannot_types: &'static str,
    /// No type at the caret.
    pub lsp_no_type: &'static str,
    /// A type without supertypes.
    pub lsp_no_supertypes: &'static str,
    /// A type without subtypes.
    pub lsp_no_subtypes: &'static str,
    /// The title of the supertypes.
    pub lsp_supertypes_of: &'static str,
    /// The title of the subtypes.
    pub lsp_subtypes_of: &'static str,
    /// The server cannot format part of a file (its name).
    pub lsp_cannot_format_range: &'static str,
    /// Nothing to organize in the imports.
    pub lsp_no_organize: &'static str,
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
    /// A language server stopped and starts again: its name, why, how many
    /// times, and the most times.
    pub lsp_stopped_restarting: &'static str,
    /// A language server stopped too often: its name, why, the most times.
    pub lsp_stopped_given_up: &'static str,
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
    /// Status: no server starts for the file, a folder is not trusted yet.
    pub lsp_status_held: &'static str,
    /// Tooltip.
    pub lsp_status_ready: &'static str,
    /// Tooltip, after what the server does: it runs in the container of the project.
    pub lsp_there: &'static str,
    /// Tooltip, after what the server does: the container of the project has none.
    pub lsp_not_there: &'static str,
    /// Message.
    pub lsp_still_missing: &'static str,
    /// Banner: the language has no server; the first {} is the language, the second the server offered.
    pub lsp_offer: &'static str,
    /// Button: install the server offered, in the terminal.
    pub lsp_install: &'static str,
    /// Button: the window that explains how to install the server.
    pub lsp_how: &'static str,
    /// Button: put the offer off for this session.
    pub lsp_later: &'static str,
    /// The install command needs a program that the computer does not have; {} is that program.
    pub lsp_needs_tool: &'static str,
    /// Link to the page of the program an install needs; {} is that program.
    pub lsp_get_tool: &'static str,
    /// Banner while a server installs in the terminal; {} is the server.
    pub lsp_installing: &'static str,
    /// A server just installed; {} is the server.
    pub lsp_installed: &'static str,
    /// Message.
    pub lsp_unsupported: &'static str,
    /// What a language server is.
    pub lsp_what: &'static str,
    /// Button: another terminal.
    pub term_new: &'static str,
    /// Button: closes the terminal shown.
    pub term_kill: &'static str,
    /// The button of the terminal that searches its text.
    pub term_find: &'static str,
    /// The field of the search bar of the terminal.
    pub term_find_hint: &'static str,
    /// Placeholder of the field naming a terminal.
    pub term_rename_hint: &'static str,
    /// Tip of a terminal tab.
    pub term_tab_hint: &'static str,
    /// Menu of a terminal tab: close all the others.
    pub term_close_others: &'static str,
    /// Menu of the terminal: paste.
    pub term_paste: &'static str,
    /// Menu of the terminal: select all its text.
    pub term_select_all: &'static str,
    /// Tip of the button listing the shells, beside the one opening a terminal.
    pub term_new_with: &'static str,
    /// In the menu of the shells, when none was found.
    pub term_no_shells: &'static str,
    /// The shell of the system, in the choice of the default shell.
    pub term_system_shell: &'static str,
    /// Setting: the shell of new terminals.
    pub l_term_shell: &'static str,
    /// Description of the default shell.
    pub d_term_shell: &'static str,
    /// Setting: the arguments of the shell.
    pub l_term_args: &'static str,
    /// Description of the arguments of the shell.
    pub d_term_args: &'static str,
    /// The themes of the terminal, title of their gallery and setting.
    pub tt_title: &'static str,
    /// Under that title: what choosing one changes.
    pub tt_intro: &'static str,
    /// Description of the setting.
    pub tt_setting: &'static str,
    /// The first choice: the colors of the theme of VYRON.
    pub tt_as_vyron: &'static str,
    /// The palettes known from other terminals.
    pub tt_palettes: &'static str,
    /// The themes of VYRON, those of the person and of extensions included.
    pub tt_of_vyron: &'static str,
    /// Setting: whether programs of the terminal may write to the clipboard.
    pub l_term_clipboard: &'static str,
    /// Its description.
    pub d_term_clipboard: &'static str,
    /// Its choices: ask, always, never.
    pub term_clipboard_modes: [&'static str; 3],
    /// A program asks to copy: the terminal, the length, the start of the text.
    pub term_clipboard_ask: &'static str,
    /// Button: copies this once.
    pub term_clipboard_allow: &'static str,
    /// Button: copies, and does not ask again.
    pub term_clipboard_always: &'static str,
    /// Button: does not copy.
    pub term_clipboard_deny: &'static str,
    /// Button: empties the screen.
    pub term_clear: &'static str,
    /// Button: shows the help of the terminal.
    pub term_help_button: &'static str,
    /// The button that holds the others when the panel is narrow.
    pub term_more: &'static str,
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
    /// A task succeeded, in one word, in its tab.
    pub tend_ok: &'static str,
    /// A task failed, in one word.
    pub tend_failed: &'static str,
    /// The person stopped a task, in one word.
    pub tend_stopped: &'static str,
    /// A task is over, nobody knows how, in one word.
    pub tend_over: &'static str,
    /// A task succeeded; {} is how long it ran.
    pub tend_ok_in: &'static str,
    /// A task failed: {} its code, then how long it ran.
    pub tend_failed_code: &'static str,
    /// A task failed without a code; {} is how long it ran.
    pub tend_failed_after: &'static str,
    /// The person stopped a task; {} is how long it ran.
    pub tend_stopped_after: &'static str,
    /// A task is over, and VYRON did not see how.
    pub tend_unknown_end: &'static str,
    /// The status bar: the task {} is over, nobody knows how.
    pub tend_lost: &'static str,
    /// What to do once a task is over.
    pub tend_hint: &'static str,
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
    /// Several projects of the folder have such a task.
    pub tasks_several: &'static str,
    /// "{} could not be read: {}": the file of the tasks, the problem.
    pub tasks_file_problem: &'static str,
    /// Title of the question before a task: a version the project asks for is not there.
    pub kit_title: &'static str,
    /// "{}: this project asks for {} ({}).": the language, the version, the file.
    pub kit_asks: &'static str,
    /// "This computer has {}.": the version found.
    pub kit_has: &'static str,
    /// The version chosen is not installed.
    pub kit_not_here: &'static str,
    /// Nothing of the language was found.
    pub kit_absent: &'static str,
    /// "If the task runs, {} will download it.": the tool that does it by itself.
    pub kit_alone: &'static str,
    /// Before the command that installs the version.
    pub kit_command: &'static str,
    /// Button: run the task all the same.
    pub kit_run: &'static str,
    /// "Download page of {}": the language.
    pub kit_page: &'static str,
    /// While the versions are looked at.
    pub kit_checking: &'static str,
    /// Title of the list of the tools of the project.
    pub kit_tools: &'static str,
    /// What the list says.
    pub kit_intro: &'static str,
    /// The project uses none of the languages looked at.
    pub kit_none: &'static str,
    /// "asked for: {} ({})": the version, the file.
    pub kit_asked: &'static str,
    /// The project asks for no version.
    pub kit_nothing_asked: &'static str,
    /// "here: {}": the version found.
    pub kit_here: &'static str,
    /// Nothing was found.
    pub kit_here_none: &'static str,
    /// The version asked for is not one of those installed.
    pub kit_here_refused: &'static str,
    /// The program did not say its version.
    pub kit_here_unknown: &'static str,
    /// Title of the choice between Debug and Release.
    pub kit_profile: &'static str,
    /// The usual profile.
    pub kit_debug: &'static str,
    /// The optimised profile.
    pub kit_release: &'static str,
    /// What the choice changes.
    pub kit_profile_help: &'static str,
    /// Said when Release is chosen.
    pub kit_now_release: &'static str,
    /// Said when Debug is chosen again.
    pub kit_now_debug: &'static str,
    /// No tool of the project has the choice.
    pub kit_no_profile: &'static str,
    /// Run selection without a document.
    pub term_nothing_to_run: &'static str,
    /// A command of several lines was not put in a terminal: it would have
    /// run its first lines.
    pub term_runs_each_line: &'static str,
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
    /// In place of [`Strings::git_not_repo`], for a folder trusted alone: {}
    /// the repository it is in, which is not trusted.
    pub git_repo_held: &'static str,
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
    /// The field of the palette, listing the branches.
    pub branches_hint: &'static str,
    /// The kinds of branches: here, on a remote.
    pub branch_kinds: [&'static str; 2],
    /// Beside the branch checked out.
    pub branch_current: &'static str,
    /// The field of the palette, naming a new branch.
    pub branch_new_hint: &'static str,
    /// The line that makes a branch ({} its name).
    pub branch_create_named: &'static str,
    /// The title of the list of the changes put aside.
    pub git_stashes: &'static str,
    /// What the list of the changes put aside is.
    pub git_stashes_help: &'static str,
    /// The button that applies a stash and keeps it.
    pub git_stash_apply: &'static str,
    /// The button that applies a stash and takes it off the list.
    pub git_stash_pop: &'static str,
    /// The button that deletes a stash.
    pub git_stash_drop: &'static str,
    /// The button that confirms the deletion of a stash.
    pub git_stash_drop_confirm: &'static str,
    /// Why a stash deleted is lost.
    pub git_stash_drop_help: &'static str,
    /// Changes were put aside. {} is the name given.
    pub git_stash_saved: &'static str,
    /// There was nothing to put aside.
    pub git_stash_nothing: &'static str,
    /// A stash was applied and kept. {} is its name.
    pub git_stash_applied: &'static str,
    /// A stash was applied and taken off the list. {} is its name.
    pub git_stash_popped: &'static str,
    /// A stash was deleted. {} is its name.
    pub git_stash_dropped: &'static str,
    /// A stash changes files that have changes here too. {} lists them.
    pub git_stash_busy: &'static str,
    /// Files must be saved before a stash. {} lists them.
    pub git_stash_unsaved: &'static str,
    /// The hint of the palette that names a stash.
    pub git_stash_hint: &'static str,
    /// Put the changes aside under a name. {} is the name.
    pub git_stash_named: &'static str,
    /// Put the changes aside with no name.
    pub git_stash_unnamed: &'static str,
    /// With the new files too.
    pub git_stash_all: &'static str,
    /// Without the new files.
    pub git_stash_tracked: &'static str,
    /// The hint of the palette that lists the stashes.
    pub git_stashes_hint: &'static str,
    /// There is no stash.
    pub git_stashes_none: &'static str,
    /// The files a stash changes, in its tip.
    pub git_stash_files: &'static str,
    /// Title of the Git history window.
    pub gh_title: &'static str,
    /// Commits and branches shown in the history.
    pub gh_summary: &'static str,
    /// Hint of the history search field.
    pub gh_find_hint: &'static str,
    /// Checkbox showing every branch in the history.
    pub gh_all: &'static str,
    /// Help of the all branches checkbox.
    pub gh_all_help: &'static str,
    /// While the history is read.
    pub gh_reading: &'static str,
    /// The history shows only the latest commits.
    pub gh_limit: &'static str,
    /// The repository has no commit.
    pub gh_empty: &'static str,
    /// No commit matches the search.
    pub gh_none_found: &'static str,
    /// Shown before a commit is picked.
    pub gh_pick: &'static str,
    /// Button copying the commit hash.
    pub gh_copy_hash: &'static str,
    /// After the hash is copied.
    pub gh_copied: &'static str,
    /// Label before the parent commits.
    pub gh_parents: &'static str,
    /// Hint of the new branch field.
    pub gh_branch_hint: &'static str,
    /// Button creating a branch at the commit.
    pub gh_branch_create: &'static str,
    /// After a branch is created at a commit.
    pub gh_branch_created: &'static str,
    /// Button reverting a commit.
    pub gh_revert: &'static str,
    /// Help of the revert button.
    pub gh_revert_help: &'static str,
    /// After a commit is reverted.
    pub gh_reverted: &'static str,
    /// Button applying a commit to the current branch.
    pub gh_cherry: &'static str,
    /// Help of the cherry-pick button.
    pub gh_cherry_help: &'static str,
    /// After a commit is cherry-picked.
    pub gh_picked: &'static str,
    /// Asks a second click to confirm.
    pub gh_confirm: &'static str,
    /// Number of files changed by the commit.
    pub gh_files: &'static str,
    /// Hover help of a file of the commit.
    pub gh_open_file: &'static str,
    /// Revert or cherry-pick refused while files are changed.
    pub gh_dirty: &'static str,
    /// A merge waits for its conflicts.
    pub op_merge: &'static str,
    /// A rebase stopped at a step.
    pub op_rebase: &'static str,
    /// A cherry-pick stopped.
    pub op_cherry: &'static str,
    /// A revert stopped.
    pub op_revert: &'static str,
    /// Files still in conflict.
    pub op_conflicts: &'static str,
    /// No conflict left.
    pub op_ready: &'static str,
    /// Button going on with the operation.
    pub op_continue: &'static str,
    /// Help of continue.
    pub op_continue_help: &'static str,
    /// Button skipping the commit.
    pub op_skip: &'static str,
    /// Help of skip.
    pub op_skip_help: &'static str,
    /// Button giving up the operation.
    pub op_abort: &'static str,
    /// Second click to give up.
    pub op_abort_confirm: &'static str,
    /// Help of abort.
    pub op_abort_help: &'static str,
    /// Unsaved files before continuing.
    pub op_unsaved: &'static str,
    /// A file still has conflict markers.
    pub op_markers: &'static str,
    /// Git stopped again on a conflict.
    pub op_stopped: &'static str,
    /// The operation is over.
    pub op_finished: &'static str,
    /// The operation was given up.
    pub op_aborted: &'static str,
    /// Button preparing an interactive rebase.
    pub rb_start: &'static str,
    /// Help of the rebase button.
    pub rb_start_help: &'static str,
    /// The commit is not on the line of the current branch.
    pub rb_not_here: &'static str,
    /// Title of the rebase editor.
    pub rb_title: &'static str,
    /// Help of the rebase editor.
    pub rb_help: &'static str,
    /// Moves a commit earlier.
    pub rb_up: &'static str,
    /// Moves a commit later.
    pub rb_down: &'static str,
    /// Keep the commit.
    pub rb_pick: &'static str,
    /// Help of pick.
    pub rb_pick_help: &'static str,
    /// Keep with a new message.
    pub rb_reword: &'static str,
    /// Help of reword.
    pub rb_reword_help: &'static str,
    /// Melt into the one above.
    pub rb_squash: &'static str,
    /// Help of squash.
    pub rb_squash_help: &'static str,
    /// Melt and drop the message.
    pub rb_fixup: &'static str,
    /// Help of fixup.
    pub rb_fixup_help: &'static str,
    /// Leave the commit out.
    pub rb_drop: &'static str,
    /// Help of drop.
    pub rb_drop_help: &'static str,
    /// Hint of the new message.
    pub rb_message_hint: &'static str,
    /// Every commit dropped.
    pub rb_empty: &'static str,
    /// The first commit cannot be melted.
    pub rb_melts_first: &'static str,
    /// A new message is empty.
    pub rb_no_message: &'static str,
    /// Button running the rebase.
    pub rb_run: &'static str,
    /// Help of the run button.
    pub rb_run_help: &'static str,
    /// Closes the rebase editor.
    pub rb_cancel: &'static str,
    /// Another operation is in progress.
    pub rb_busy: &'static str,
    /// The rebase is over.
    pub rb_done: &'static str,
    /// One file still in conflict.
    pub op_conflict_one: &'static str,
    /// Commits on a single branch.
    pub gh_summary_one: &'static str,
    /// Name of the menu of a commit in the rebase.
    pub rb_what: &'static str,
    /// The title of the Compare window.
    pub cmp_title: &'static str,
    /// Under the title of Compare.
    pub cmp_help: &'static str,
    /// Swaps the two sides of Compare.
    pub cmp_swap: &'static str,
    /// Help of the swap button.
    pub cmp_swap_help: &'static str,
    /// When the two sides are the same.
    pub cmp_same: &'static str,
    /// When nothing is open to compare.
    pub cmp_no_document: &'static str,
    /// When the document was never saved.
    pub cmp_never_saved: &'static str,
    /// A file that cannot be compared.
    pub cmp_unreadable: &'static str,
    /// The saved side of a file.
    pub cmp_saved: &'static str,
    /// The edited side of a file.
    pub cmp_edited: &'static str,
    /// When nothing was copied.
    pub cmp_no_copy: &'static str,
    /// The copied side.
    pub cmp_copy: &'static str,
    /// The selected text of a file.
    pub cmp_selection: &'static str,
    /// A file kept to be compared.
    pub cmp_picked: &'static str,
    /// Explorer menu: keep a file to compare.
    pub cmp_pick: &'static str,
    /// Explorer menu: compare with the file kept.
    pub cmp_with_picked: &'static str,
    /// Explorer menu: compare the document being edited with this file.
    pub cmp_with_active: &'static str,
    /// The hint of the palette to compare with a file.
    pub cmp_file_hint: &'static str,
    /// The title of the image viewer.
    pub img_title: &'static str,
    /// While a picture is read.
    pub img_loading: &'static str,
    /// A picture that cannot be read.
    pub img_unreadable: &'static str,
    /// Under the picture, when the pointer is elsewhere.
    pub img_help: &'static str,
    /// A color copied from a picture.
    pub img_copied: &'static str,
    /// Fit the picture in the window.
    pub img_fit: &'static str,
    /// Help of Fit.
    pub img_fit_help: &'static str,
    /// Help of 1:1.
    pub img_actual: &'static str,
    /// Zoom in.
    pub img_zoom_in: &'static str,
    /// Zoom out.
    pub img_zoom_out: &'static str,
    /// A checkerboard behind the picture.
    pub img_checker: &'static str,
    /// A dark background behind the picture.
    pub img_dark: &'static str,
    /// A light background behind the picture.
    pub img_light: &'static str,
    /// The picture before in the folder.
    pub img_previous: &'static str,
    /// The next picture in the folder.
    pub img_next: &'static str,
    /// The title of the hex viewer.
    pub hex_title: &'static str,
    /// A size in bytes.
    pub hex_bytes: &'static str,
    /// Before the offset field.
    pub hex_goto: &'static str,
    /// Before the search field.
    pub hex_find: &'static str,
    /// The hint of the search field.
    pub hex_find_hint: &'static str,
    /// Find the next one.
    pub hex_find_next: &'static str,
    /// While searching.
    pub hex_searching: &'static str,
    /// Where it was found.
    pub hex_found: &'static str,
    /// Nothing found.
    pub hex_not_found: &'static str,
    /// The title of the data inspector.
    pub hex_inspector: &'static str,
    /// Before a byte is chosen.
    pub hex_inspector_help: &'static str,
    /// The offset of the byte chosen.
    pub hex_offset: &'static str,
    /// A byte in binary.
    pub hex_binary: &'static str,
    /// A Markdown tool outside Markdown.
    pub md_not_markdown: &'static str,
    /// The title of a new column.
    pub md_column: &'static str,
    /// The preview button of the Markdown bar.
    pub md_preview: &'static str,
    /// The setting of the Markdown bar.
    pub md_toolbar: &'static str,
    /// Help of the Markdown bar setting.
    pub d_md_toolbar: &'static str,
    /// The palette, asking what to do with the encoding.
    pub enc_action_hint: &'static str,
    /// The palette, listing the encodings.
    pub enc_hint: &'static str,
    /// The palette, listing the line endings.
    pub eol_hint: &'static str,
    /// Beside the encoding or line ending in use.
    pub enc_current: &'static str,
    /// Beside the encoding the bytes look written in.
    pub enc_guessed: &'static str,
    /// An encoding of Unicode.
    pub enc_unicode: &'static str,
    /// Region of an encoding.
    pub enc_western: &'static str,
    /// Region of an encoding.
    pub enc_central: &'static str,
    /// Region of an encoding.
    pub enc_cyrillic: &'static str,
    /// Region of an encoding.
    pub enc_greek: &'static str,
    /// Region of an encoding.
    pub enc_turkish: &'static str,
    /// Region of an encoding.
    pub enc_baltic: &'static str,
    /// Region of an encoding.
    pub enc_hebrew: &'static str,
    /// Region of an encoding.
    pub enc_arabic: &'static str,
    /// Region of an encoding.
    pub enc_vietnamese: &'static str,
    /// Region of an encoding.
    pub enc_thai: &'static str,
    /// Region of an encoding.
    pub enc_japanese: &'static str,
    /// Region of an encoding.
    pub enc_chinese_simplified: &'static str,
    /// Region of an encoding.
    pub enc_chinese_traditional: &'static str,
    /// Region of an encoding.
    pub enc_korean: &'static str,
    /// A file read again in another encoding: file, encoding.
    pub enc_reopened: &'static str,
    /// Reopening would lose changes: file.
    pub enc_dirty: &'static str,
    /// A character the encoding cannot write: file, encoding, character.
    pub enc_unwritable: &'static str,
    /// Line endings changed: the new ones.
    pub eol_set: &'static str,
    /// Hover on the encoding in the status bar.
    pub enc_tip: &'static str,
    /// Hover on the line endings in the status bar.
    pub eol_tip: &'static str,
    /// A pasted picture saved: its path.
    pub md_image_saved: &'static str,
    /// A picture pasted in a document without a file.
    pub md_image_untitled: &'static str,
    /// A picture that could not be saved: why.
    pub md_image_error: &'static str,
    /// The hint of the palette of the copies.
    pub clipboard_hint: &'static str,
    /// Hint of the palette of recent folders.
    pub recent_hint: &'static str,
    /// The palette of the tabs closed: its hint, and when there is none.
    pub closed_hint: &'static str,
    /// No tab closed to open again.
    pub no_closed: &'static str,
    /// The button of the tabs closed, at the end of the row: how many.
    pub tabs_closed: &'static str,
    /// The title of the closed tabs on the welcome screen.
    pub welcome_closed: &'static str,
    /// The submenu of the tab menu that sorts the tabs.
    pub tab_sort: &'static str,
    /// The button that forgets the closed tabs.
    pub closed_forget: &'static str,
    /// The palette of the copies, with nothing copied yet.
    pub clipboard_empty: &'static str,
    /// How many lines a copy has.
    pub clipboard_lines: &'static str,
    /// Forget every copy of the history.
    pub clipboard_clear: &'static str,
    /// A macro is being recorded; {} is the shortcut that stops it.
    pub macro_recording: &'static str,
    /// A macro was recorded: how many keys, and the shortcut that plays it.
    pub macro_saved: &'static str,
    /// No macro to play; {} is the shortcut that records one.
    pub macro_none: &'static str,
    /// The status bar, while a macro is being recorded.
    pub macro_status: &'static str,
    /// What a name of branch cannot hold.
    pub branch_bad_name: &'static str,
    /// After checking a branch out ({} its name).
    pub branch_switched: &'static str,
    /// After making a branch ({} its name).
    pub branch_created: &'static str,
    /// Branches: The field of the palette that merges one: the name of the one checked out.
    pub br_merge_hint: &'static str,
    /// Branches: No other one to merge.
    pub br_merge_none: &'static str,
    /// Branches: The one checked out has everything already: its name, the other.
    pub br_merge_nothing: &'static str,
    /// Branches: One commit was brought: from, into.
    pub br_merged_one: &'static str,
    /// Branches: Several commits were: from, into, how many.
    pub br_merged_many: &'static str,
    /// Branches: Documents are to be saved before merging: which.
    pub br_unsaved: &'static str,
    /// Branches: Git is in the middle of something.
    pub br_busy: &'static str,
    /// Branches: The field of the palette that deletes one.
    pub br_delete_hint: &'static str,
    /// Branches: No other one to delete.
    pub br_delete_none: &'static str,
    /// Branches: The question before one is deleted: its name.
    pub br_delete_question: &'static str,
    /// Branches: Its commits are in others.
    pub br_delete_safe: &'static str,
    /// Branches: One commit is nowhere else.
    pub br_delete_lone_one: &'static str,
    /// Branches: Several commits are nowhere else: how many.
    pub br_delete_lone_many: &'static str,
    /// Branches: The commits not listed: how many.
    pub br_delete_more: &'static str,
    /// Branches: The one it follows on a remote stays: its name.
    pub br_delete_remote: &'static str,
    /// Branches: The button that deletes it.
    pub br_delete_yes: &'static str,
    /// Branches: It is deleted: its name, its last commit.
    pub br_deleted: &'static str,
    /// Branches: It has other commits since the question: its name.
    pub br_moved: &'static str,
    /// Branches: It is checked out in another folder: its name, the folder.
    pub br_held: &'static str,
    /// While reading the remotes.
    pub git_fetching: &'static str,
    /// While pulling.
    pub git_pulling: &'static str,
    /// While pushing.
    pub git_pushing: &'static str,
    /// The repository has no remote to push to.
    pub git_no_remote: &'static str,
    /// The title of the preview of Markdown.
    pub preview: &'static str,
    /// The preview of a document with nothing to show.
    pub preview_empty: &'static str,
    /// The preview asked for a file that is not Markdown.
    pub preview_markdown_only: &'static str,
    /// The help of the preview.
    pub preview_help: &'static str,
    /// A link of the preview that leads nowhere.
    pub preview_no_link: &'static str,
    /// The titles of the notes of GitHub: note, tip, important, warning, caution.
    pub callouts: [&'static str; 5],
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
    /// In place of the differences, while the folder is not trusted: Git does not run in it.
    pub diff_untrusted: &'static str,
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
    /// The button of the card that stages this change only.
    pub hunk_stage: &'static str,
    /// What staging one change does.
    pub hunk_stage_help: &'static str,
    /// Said once one change is staged.
    pub hunk_staged: &'static str,
    /// Why one change cannot be staged alone: Git keeps the file otherwise.
    pub hunk_whole_file: &'static str,
    /// How many other definitions the card leaves out.
    pub peek_others: &'static str,
    /// The button of the card that opens the file at the definition.
    pub peek_open: &'static str,
    /// What the open button does.
    pub peek_open_help: &'static str,
    /// The keys of the card.
    pub peek_keys: &'static str,
    /// Runs every cell of code of the notebook.
    pub nb_run_all: &'static str,
    /// Stops the Python of the notebook.
    pub nb_stop: &'static str,
    /// What stopping does.
    pub nb_stop_help: &'static str,
    /// Clears the outputs of every cell.
    pub nb_clear: &'static str,
    /// Adds a cell of code after the selected one.
    pub nb_add_code: &'static str,
    /// Adds a cell of text after the selected one.
    pub nb_add_text: &'static str,
    /// Shows the JSON of the notebook.
    pub nb_json: &'static str,
    /// What the JSON button shows.
    pub nb_json_help: &'static str,
    /// Over the JSON of a notebook.
    pub nb_json_shown: &'static str,
    /// Shows the cells of a notebook again.
    pub nb_cells: &'static str,
    /// The Python of the notebook waits.
    pub nb_ready: &'static str,
    /// The Python of the notebook runs a cell.
    pub nb_busy: &'static str,
    /// Before the first run.
    pub nb_not_started: &'static str,
    /// No Python found.
    pub nb_no_python: &'static str,
    /// A notebook in another language.
    pub nb_other_language: &'static str,
    /// A notebook that does not read.
    pub nb_unreadable: &'static str,
    /// The label of a cell of text.
    pub nb_text: &'static str,
    /// The label of a raw cell.
    pub nb_raw: &'static str,
    /// An empty cell of text.
    pub nb_empty_text: &'static str,
    /// Runs one cell.
    pub nb_run: &'static str,
    /// Moves a cell up.
    pub nb_up: &'static str,
    /// Moves a cell down.
    pub nb_down: &'static str,
    /// Deletes a cell.
    pub nb_delete: &'static str,
    /// Turns a cell into code.
    pub nb_to_code: &'static str,
    /// Turns a cell into text.
    pub nb_to_text: &'static str,
    /// The keys of a notebook.
    pub nb_keys: &'static str,
    /// The Python stopped by itself.
    pub nb_stopped: &'static str,
    /// The Python was stopped.
    pub nb_restarted: &'static str,
    /// While cells run.
    pub nb_wait: &'static str,
    /// Hint (and accessible name) of an empty code cell of a notebook.
    pub nb_code_hint: &'static str,
    /// Hint (and accessible name) of a text cell of a notebook being written.
    pub nb_text_hint: &'static str,
    /// Said when the Live Preview opens a page: its address.
    pub live_started: &'static str,
    /// Said when the Live Preview stops.
    pub live_stopped: &'static str,
    /// The Live Preview could not start; the reason.
    pub live_failed: &'static str,
    /// The Live Preview needs a folder or a saved file.
    pub live_no_folder: &'static str,
    /// Stop asked while no Live Preview runs.
    pub live_not_running: &'static str,
    /// Live Preview: The page shown in the browser for a file that is only online; {} is its path.
    pub live_online: &'static str,
    /// Live Preview: Files the pages asked for, that are only online; {} is their paths.
    pub live_missing: &'static str,
    /// The status bar item of the Live Preview: its port.
    pub live_status: &'static str,
    /// Hover text of the status bar item: folder, address, pages listening.
    pub live_status_help: &'static str,
    /// Said while the language servers say what refers to a file being renamed.
    pub lsp_file_rename_asking: &'static str,
    /// A file renamed, and the places that referred to it changed: name, changes, files.
    pub lsp_file_renamed: &'static str,
    /// A file renamed, and the places in one file that referred to it changed: name, changes.
    pub lsp_file_renamed_one: &'static str,
    /// See the file's diff.
    pub hunk_diff: &'static str,
    /// Keys of the changes.
    pub hunk_keys: &'static str,
    /// The tip of the margin markers.
    pub gutter_help: &'static str,
    /// The Selection menu.
    pub menu_selection: &'static str,
    /// Submenu of the Tools menu: the AI assistant.
    pub menu_ai: &'static str,
    /// The Edit submenu that sorts, joins and changes the case of text.
    pub menu_transform: &'static str,
    /// The submenu of folding.
    pub folding: &'static str,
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
    /// The button of the search bar: search only in the selection.
    pub find_in_selection: &'static str,
    /// The button of the replacement: keep the case of what is replaced.
    pub preserve_case: &'static str,
    /// The option: a and A differ.
    pub match_case: &'static str,
    /// The option: whole words only.
    pub whole_word: &'static str,
    /// The option: a regular expression.
    pub use_regex: &'static str,
    /// The regular expression cannot be read; its fault follows on hover.
    pub bad_regex: &'static str,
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
    /// The button that shows the fields of the files to include and to exclude.
    pub search_filters: &'static str,
    /// How the patterns of the files are written.
    pub search_filters_tip: &'static str,
    /// Label of the field of the files searched.
    pub files_to_include: &'static str,
    /// Label of the field of the files not searched.
    pub files_to_exclude: &'static str,
    /// The button that shows the field of the replacement.
    pub replace_toggle: &'static str,
    /// The button that replaces in one file of the results.
    pub replace_in_file: &'static str,
    /// The question before replacing in the project: matches, files, replacement.
    pub replace_confirm: &'static str,
    /// What happens to the files, under the question.
    pub replace_confirm_note: &'static str,
    /// While the files are written.
    pub replace_running: &'static str,
    /// After the replacement: matches, files.
    pub replaced_in_files: &'static str,
    /// A file that was left as it was: its path, why.
    pub replace_failed: &'static str,
    /// Replace all is refused when the results were cut.
    pub replace_too_many: &'static str,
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
    /// No file of the project matches what was typed.
    pub files_no_match: &'static str,

    // About.
    pub about_text: &'static str,
    /// The commit VYRON was built from: its short hash, its date.
    pub about_commit: &'static str,
    /// The same, for a program built on the computer of someone.
    pub about_commit_local: &'static str,
    /// When the commit is not known.
    pub about_commit_unknown: &'static str,
    /// Button: copy the version and the commit.
    pub about_copy: &'static str,
    /// Said once they are copied.
    pub about_copied: &'static str,
    pub clear: &'static str,
    pub no_problems: &'static str,
    /// The interface language follows the system.
    pub system_language: &'static str,
    pub open_settings_file: &'static str,

    // Settings and welcome.
    pub settings_search: &'static str,
    /// No setting has the words written.
    pub settings_none: &'static str,
    pub layout_section: &'static str,
    pub cursor_blink: &'static str,
    pub d_theme: &'static str,
    /// Look: The interface is dark or light as the system is.
    pub lk_follow: &'static str,
    /// Look: The same, explained.
    pub lk_follow_help: &'static str,
    /// Look: The theme for a dark system.
    pub lk_dark: &'static str,
    /// Look: The same, explained.
    pub lk_dark_help: &'static str,
    /// Look: The theme for a light system.
    pub lk_light: &'static str,
    /// Look: The same, explained.
    pub lk_light_help: &'static str,
    /// Look: What moves goes to its place at once.
    pub lk_still: &'static str,
    /// Look: The same, explained.
    pub lk_still_help: &'static str,
    pub d_locale: &'static str,
    pub d_ui_scale: &'static str,
    pub d_font_size: &'static str,
    /// Settings: the font of the editor.
    pub l_editor_font: &'static str,
    /// Settings: what the font of the editor is.
    pub d_editor_font: &'static str,
    /// Log: the font of the editor is not installed; {0} is its name.
    pub font_missing: &'static str,
    pub d_tab_size: &'static str,
    pub d_insert_spaces: &'static str,
    /// Settings: whether each file keeps its own indentation.
    pub detect_indentation: &'static str,
    /// Settings: what detecting the indentation does.
    pub d_detect_indentation: &'static str,
    /// The model that helps; {} is the provider.
    pub wl_ai: &'static str,
    /// Hover of the AI chip.
    pub wl_ai_hint: &'static str,
    /// The same, when an external agent answers.
    pub wl_agent_hint: &'static str,
    /// A word added to one's own dictionary; {} is the word.
    pub sp_added: &'static str,
    /// The spell checker turned on.
    pub sp_on: &'static str,
    /// The spell checker turned off.
    pub sp_off: &'static str,
    /// A typo fixed while typing; {} the word typed, {} what it became.
    pub sp_corrected: &'static str,
    /// Menu item: add a word to one's own dictionary; {} is the word.
    pub sp_add: &'static str,
    /// No suggestion for a word spelled wrong.
    pub sp_no_suggestion: &'static str,
    /// The AI instruction to proofread.
    pub ax_proofread: &'static str,
    /// Setting label.
    pub l_spell_check: &'static str,
    /// Setting description.
    pub d_spell_check: &'static str,
    /// Setting label.
    pub l_spell_languages: &'static str,
    /// Setting description.
    pub d_spell_languages: &'static str,
    /// Setting label.
    pub l_autocorrect: &'static str,
    /// Window title.
    pub tk_title: &'static str,
    /// Window subtitle.
    pub tk_subtitle: &'static str,
    /// Tab.
    pub tk_tab_ports: &'static str,
    /// Tab.
    pub tk_tab_tls: &'static str,
    /// Tab.
    pub tk_tab_dns: &'static str,
    /// Tab.
    pub tk_tab_subdomains: &'static str,
    /// Tab.
    pub tk_tab_passwords: &'static str,
    /// Tab.
    pub tk_tab_hashes: &'static str,
    /// Intro of the ports tab.
    pub tk_ports_intro: &'static str,
    /// Hint of the host field.
    pub tk_host_hint: &'static str,
    /// Label.
    pub tk_ports: &'static str,
    /// Hover of the ports field.
    pub tk_ports_hint: &'static str,
    /// The ports cannot be read.
    pub tk_bad_ports: &'static str,
    /// Button.
    pub tk_scan: &'static str,
    /// Progress; {} tried, {} in all.
    pub tk_scanning: &'static str,
    /// Summary; {} open, {} tried.
    pub tk_open_ports: &'static str,
    /// No open port.
    pub tk_no_open: &'static str,
    /// {} is a host that has no address.
    pub tk_unknown_host: &'static str,
    /// The host typed is not one.
    pub tk_invalid_target: &'static str,
    /// The host typed is an address, where a domain is needed.
    pub tk_needs_domain: &'static str,
    /// A check failed; the placeholder is why.
    pub tk_failed: &'static str,
    /// The server answered without agreeing to TLS; the placeholder is the
    /// technical reason.
    pub tk_tls_not_agreed: &'static str,
    /// Level.
    pub tk_bad: &'static str,
    /// Level.
    pub tk_warn: &'static str,
    /// Level.
    pub tk_good: &'static str,
    /// Button.
    pub tk_ai: &'static str,
    /// AI instruction.
    pub tk_ai_system: &'static str,
    /// Finding.
    pub tk_p_telnet: &'static str,
    /// Advice.
    pub tk_pa_telnet: &'static str,
    /// Finding.
    pub tk_p_ftp: &'static str,
    /// Advice.
    pub tk_pa_ftp: &'static str,
    /// Finding.
    pub tk_p_smb: &'static str,
    /// Advice.
    pub tk_pa_smb: &'static str,
    /// Finding.
    pub tk_p_vnc: &'static str,
    /// Advice.
    pub tk_pa_vnc: &'static str,
    /// Finding.
    pub tk_p_docker: &'static str,
    /// Advice.
    pub tk_pa_docker: &'static str,
    /// Finding.
    pub tk_p_database: &'static str,
    /// Advice.
    pub tk_pa_database: &'static str,
    /// Finding.
    pub tk_p_remote_desktop: &'static str,
    /// Advice.
    pub tk_pa_remote_desktop: &'static str,
    /// Finding.
    pub tk_p_cluster: &'static str,
    /// Advice.
    pub tk_pa_cluster: &'static str,
    /// Finding.
    pub tk_p_internal: &'static str,
    /// Advice.
    pub tk_pa_internal: &'static str,
    /// Finding.
    pub tk_p_mail_clear: &'static str,
    /// Advice.
    pub tk_pa_mail_clear: &'static str,
    /// Finding.
    pub tk_p_http: &'static str,
    /// Advice.
    pub tk_pa_http: &'static str,
    /// Finding.
    pub tk_p_ssh: &'static str,
    /// Advice.
    pub tk_pa_ssh: &'static str,
    /// Finding.
    pub tk_p_dev: &'static str,
    /// Advice.
    pub tk_pa_dev: &'static str,
    /// Intro of the TLS tab.
    pub tk_tls_intro: &'static str,
    /// Hint.
    pub tk_server_hint: &'static str,
    /// Button.
    pub tk_check: &'static str,
    /// Label.
    pub tk_protocol: &'static str,
    /// A version is accepted.
    pub tk_accepted: &'static str,
    /// A version is refused.
    pub tk_refused: &'static str,
    /// Label.
    pub tk_chain: &'static str,
    /// {} is the issuer.
    pub tk_issued_by: &'static str,
    /// Label.
    pub tk_valid_until: &'static str,
    /// Finding.
    pub tk_tls_untrusted: &'static str,
    /// Advice.
    pub tk_tlsa_untrusted: &'static str,
    /// Finding.
    pub tk_tls_trusted: &'static str,
    /// Finding.
    pub tk_tls_expired: &'static str,
    /// Advice.
    pub tk_tlsa_expired: &'static str,
    /// Finding.
    pub tk_tls_expiring: &'static str,
    /// Finding.
    pub tk_tls_valid: &'static str,
    /// Finding.
    pub tk_tls_not_yet: &'static str,
    /// Advice.
    pub tk_tlsa_not_yet: &'static str,
    /// Finding.
    pub tk_tls_weak_key: &'static str,
    /// Advice.
    pub tk_tlsa_weak_key: &'static str,
    /// Finding.
    pub tk_tls_weak_signature: &'static str,
    /// Advice.
    pub tk_tlsa_weak_signature: &'static str,
    /// Finding.
    pub tk_tls_self_signed: &'static str,
    /// Advice.
    pub tk_tlsa_self_signed: &'static str,
    /// Finding.
    pub tk_tls_old_versions: &'static str,
    /// Advice.
    pub tk_tlsa_old_versions: &'static str,
    /// Finding.
    pub tk_tls_no_13: &'static str,
    /// Advice.
    pub tk_tlsa_no_13: &'static str,
    /// Intro of the DNS tab.
    pub tk_dns_intro: &'static str,
    /// Hint.
    pub tk_domain_hint: &'static str,
    /// Finding.
    pub tk_dns_no_mx: &'static str,
    /// Advice.
    pub tk_dnsa_no_mx: &'static str,
    /// Finding.
    pub tk_spf_missing: &'static str,
    /// Advice.
    pub tk_spfa_missing: &'static str,
    /// Finding.
    pub tk_spf_ok: &'static str,
    /// Finding.
    pub tk_spf_soft: &'static str,
    /// Advice.
    pub tk_spfa_soft: &'static str,
    /// Finding.
    pub tk_spf_open: &'static str,
    /// Advice.
    pub tk_spfa_open: &'static str,
    /// Finding.
    pub tk_spf_lookups: &'static str,
    /// Advice.
    pub tk_spfa_lookups: &'static str,
    /// Finding.
    pub tk_spf_many: &'static str,
    /// Advice.
    pub tk_spfa_many: &'static str,
    /// Finding.
    pub tk_dmarc_missing: &'static str,
    /// Advice.
    pub tk_dmarca_missing: &'static str,
    /// Finding.
    pub tk_dmarc_ok: &'static str,
    /// Finding.
    pub tk_dmarc_none: &'static str,
    /// Advice.
    pub tk_dmarca_none: &'static str,
    /// Finding.
    pub tk_dmarc_no_reports: &'static str,
    /// Advice.
    pub tk_dmarca_no_reports: &'static str,
    /// Finding.
    pub tk_dkim_unknown: &'static str,
    /// Advice.
    pub tk_dkima_unknown: &'static str,
    /// Finding.
    pub tk_dkim_ok: &'static str,
    /// Finding.
    pub tk_mta_sts_missing: &'static str,
    /// Advice.
    pub tk_mta_stsa_missing: &'static str,
    /// Finding.
    pub tk_caa_missing: &'static str,
    /// Advice.
    pub tk_caaa_missing: &'static str,
    /// Finding.
    pub tk_caa_ok: &'static str,
    /// Finding.
    pub tk_dnssec_ok: &'static str,
    /// Finding.
    pub tk_dnssec_off: &'static str,
    /// Advice.
    pub tk_dnsseca_off: &'static str,
    /// Intro of the subdomains tab.
    pub tk_names_intro: &'static str,
    /// Button.
    pub tk_find: &'static str,
    /// Progress.
    pub tk_searching: &'static str,
    /// {} names, {} still answering.
    pub tk_found_names: &'static str,
    /// Chip.
    pub tk_live: &'static str,
    /// Chip.
    pub tk_gone: &'static str,
    /// Intro of the passwords tab.
    pub tk_pw_intro: &'static str,
    /// Hint.
    pub tk_pw_hint: &'static str,
    /// Checkbox.
    pub tk_show: &'static str,
    /// Button.
    pub tk_pwned_check: &'static str,
    /// Hover.
    pub tk_pwned_privacy: &'static str,
    /// {} is how many times.
    pub tk_pwned: &'static str,
    /// Not leaked.
    pub tk_not_pwned: &'static str,
    /// Score.
    pub tk_score_0: &'static str,
    /// Score.
    pub tk_score_1: &'static str,
    /// Score.
    pub tk_score_2: &'static str,
    /// Score.
    pub tk_score_3: &'static str,
    /// Score.
    pub tk_score_4: &'static str,
    /// {} bits of entropy.
    pub tk_bits: &'static str,
    /// {} is a duration.
    pub tk_offline: &'static str,
    /// {} is a duration.
    pub tk_online: &'static str,
    /// Duration.
    pub tk_instant: &'static str,
    /// {} seconds.
    pub tk_seconds: &'static str,
    /// {} minutes.
    pub tk_minutes: &'static str,
    /// {} hours.
    pub tk_hours: &'static str,
    /// {} days.
    pub tk_days: &'static str,
    /// {} years.
    pub tk_years: &'static str,
    /// Duration.
    pub tk_centuries: &'static str,
    /// Warning.
    pub tk_pw_short: &'static str,
    /// Warning.
    pub tk_pw_common: &'static str,
    /// Warning.
    pub tk_pw_word_digits: &'static str,
    /// Warning.
    pub tk_pw_sequence: &'static str,
    /// Warning.
    pub tk_pw_repeat: &'static str,
    /// Warning.
    pub tk_pw_date: &'static str,
    /// Warning.
    pub tk_pw_one_kind: &'static str,
    /// Title.
    pub tk_generate_title: &'static str,
    /// Label.
    pub tk_length: &'static str,
    /// Checkbox.
    pub tk_symbols: &'static str,
    /// Button.
    pub tk_generate: &'static str,
    /// Button.
    pub tk_passphrase: &'static str,
    /// Hover.
    pub tk_copy: &'static str,
    /// Button.
    pub tk_measure: &'static str,
    /// Intro of the hashes tab.
    pub tk_hash_intro: &'static str,
    /// Hint.
    pub tk_hash_hint: &'static str,
    /// Not recognised.
    pub tk_hash_unknown: &'static str,
    /// Advice.
    pub tk_hash_strong: &'static str,
    /// Advice.
    pub tk_hash_weak: &'static str,
    /// Advice.
    pub tk_hash_salted: &'static str,
    /// Advice.
    pub tk_hash_jwt: &'static str,
    /// Tab.
    pub tk_tab_mail: &'static str,
    /// Tab.
    pub tk_tab_keys: &'static str,
    /// Intro of the mail tab.
    pub tk_mail_intro: &'static str,
    /// Hint of the headers field.
    pub tk_mail_hint: &'static str,
    /// No sender in the text pasted.
    pub tk_mail_none: &'static str,
    /// Label.
    pub tk_mail_from: &'static str,
    /// Label.
    pub tk_mail_reply: &'static str,
    /// Label.
    pub tk_mail_bounce: &'static str,
    /// Label.
    pub tk_mail_subject: &'static str,
    /// Label: the DKIM domains.
    pub tk_mail_signed: &'static str,
    /// Title of the list of servers.
    pub tk_mail_route: &'static str,
    /// Finding.
    pub tk_mail_spf_fail: &'static str,
    /// Advice.
    pub tk_maila_spf_fail: &'static str,
    /// Finding.
    pub tk_mail_dkim_fail: &'static str,
    /// Advice.
    pub tk_maila_dkim_fail: &'static str,
    /// Finding.
    pub tk_mail_dmarc_fail: &'static str,
    /// Advice.
    pub tk_maila_dmarc_fail: &'static str,
    /// Finding.
    pub tk_mail_auth_missing: &'static str,
    /// Advice.
    pub tk_maila_auth_missing: &'static str,
    /// Finding.
    pub tk_mail_auth_ok: &'static str,
    /// Finding.
    pub tk_mail_dkim_other: &'static str,
    /// Advice.
    pub tk_maila_dkim_other: &'static str,
    /// Finding.
    pub tk_mail_reply_to: &'static str,
    /// Advice.
    pub tk_maila_reply_to: &'static str,
    /// Finding.
    pub tk_mail_return_path: &'static str,
    /// Advice.
    pub tk_maila_return_path: &'static str,
    /// Finding.
    pub tk_mail_display_name: &'static str,
    /// Advice.
    pub tk_maila_display_name: &'static str,
    /// Finding.
    pub tk_mail_lookalike: &'static str,
    /// Advice.
    pub tk_maila_lookalike: &'static str,
    /// Finding.
    pub tk_mail_delay: &'static str,
    /// Advice.
    pub tk_maila_delay: &'static str,
    /// Intro of the keys tab.
    pub tk_keys_intro: &'static str,
    /// Hint of the keys field.
    pub tk_keys_hint: &'static str,
    /// Nothing recognised.
    pub tk_keys_none: &'static str,
    /// Kind of block.
    pub tk_keys_certificate: &'static str,
    /// Kind of block.
    pub tk_keys_request: &'static str,
    /// Kind of block.
    pub tk_keys_public: &'static str,
    /// Kind of block.
    pub tk_keys_private: &'static str,
    /// Kind of block.
    pub tk_keys_ssh: &'static str,
    /// Kind of block.
    pub tk_keys_other: &'static str,
    /// Validity of a certificate: {} is a date.
    pub tk_keys_until: &'static str,
    /// Label: the names of a certificate.
    pub tk_keys_names: &'static str,
    /// Finding.
    pub tk_key_private: &'static str,
    /// Advice.
    pub tk_keya_private: &'static str,
    /// Finding.
    pub tk_key_private_protected: &'static str,
    /// Advice.
    pub tk_keya_private_protected: &'static str,
    /// Finding.
    pub tk_key_weak: &'static str,
    /// Advice.
    pub tk_keya_weak: &'static str,
    /// Tab.
    pub tk_tab_traces: &'static str,
    /// Intro of the traces tab.
    pub tk_traces_intro: &'static str,
    /// Hint of the log field.
    pub tk_traces_hint: &'static str,
    /// Button.
    pub tk_traces_open: &'static str,
    /// While a big log is read.
    pub tk_traces_reading: &'static str,
    /// Nothing understood.
    pub tk_traces_none: &'static str,
    /// What a report calls a log that was pasted, not opened.
    pub tk_traces_pasted: &'static str,
    /// Summary: {} lines read, {} login lines, {} web requests.
    pub tk_traces_read: &'static str,
    /// Title of the list of addresses.
    pub tk_traces_sources: &'static str,
    /// Column.
    pub tk_traces_ip: &'static str,
    /// Column.
    pub tk_traces_failures: &'static str,
    /// Column.
    pub tk_traces_users: &'static str,
    /// Column.
    pub tk_traces_probes: &'static str,
    /// Column.
    pub tk_traces_attacks: &'static str,
    /// Column.
    pub tk_traces_last: &'static str,
    /// Title.
    pub tk_traces_rules: &'static str,
    /// Explanation of the rules.
    pub tk_traces_rules_hint: &'static str,
    /// Button.
    pub tk_traces_copy: &'static str,
    /// Button.
    pub tk_traces_to_editor: &'static str,
    /// Finding.
    pub tk_trace_bruteforce: &'static str,
    /// Advice.
    pub tk_tracea_bruteforce: &'static str,
    /// Finding.
    pub tk_trace_breach: &'static str,
    /// Advice.
    pub tk_tracea_breach: &'static str,
    /// Finding.
    pub tk_trace_root_login: &'static str,
    /// Advice.
    pub tk_tracea_root_login: &'static str,
    /// Finding.
    pub tk_trace_password_login: &'static str,
    /// Advice.
    pub tk_tracea_password_login: &'static str,
    /// Finding.
    pub tk_trace_exposed: &'static str,
    /// Advice.
    pub tk_tracea_exposed: &'static str,
    /// Finding.
    pub tk_trace_probes: &'static str,
    /// Advice.
    pub tk_tracea_probes: &'static str,
    /// Finding.
    pub tk_trace_injection: &'static str,
    /// Advice.
    pub tk_tracea_injection: &'static str,
    /// Finding.
    pub tk_trace_scanners: &'static str,
    /// Advice.
    pub tk_tracea_scanners: &'static str,
    /// Finding.
    pub tk_trace_ok: &'static str,
    /// Title.
    pub tk_sums_title: &'static str,
    /// Button.
    pub tk_choose_file: &'static str,
    /// Hint.
    pub tk_sum_text_hint: &'static str,
    /// Hint.
    pub tk_expected_hint: &'static str,
    /// {} is the algorithm.
    pub tk_match: &'static str,
    /// No match.
    pub tk_no_match: &'static str,
    /// {} is the file, then how much of it was read, and its size.
    pub tk_dl_reading: &'static str,
    /// {} is who the file is of.
    pub tk_dl_proved: &'static str,
    /// {} is a list of prints.
    pub tk_dl_same: &'static str,
    /// {} is a list of prints, then the name of the file there.
    pub tk_dl_under: &'static str,
    /// {} is a list of prints.
    pub tk_dl_other: &'static str,
    /// {} is what was signed, then by whom, then the key.
    pub tk_dl_known: &'static str,
    /// {} is what was signed, then the key.
    pub tk_dl_stranger: &'static str,
    /// {} is the name a key gives itself.
    pub tk_dl_claims: &'static str,
    /// {} is what was signed, then the key.
    pub tk_dl_refused: &'static str,
    /// {} is what was signed, then the key.
    pub tk_dl_no_key: &'static str,
    /// {} is what was signed.
    pub tk_dl_broken: &'static str,
    /// {} is what was signed, then why its signature was not read.
    pub tk_dl_failed: &'static str,
    /// {} is what was signed, then the program that is missing.
    pub tk_dl_no_program: &'static str,
    /// The list is not signed.
    pub tk_dl_unsigned: &'static str,
    /// Security Toolkit, a file downloaded: the commit it was made from, its
    /// project, and the commands.
    pub tk_dl_made: &'static str,
    /// Security Toolkit, a file downloaded: the commands that made it, at a
    /// commit nobody knows.
    pub tk_dl_made_unknown: &'static str,
    /// Security Toolkit, a file downloaded: in place of the commands, when
    /// they are not told.
    pub tk_dl_made_nothing: &'static str,
    /// Security Toolkit, a file downloaded: how many files were not in the
    /// commit.
    pub tk_dl_made_more: &'static str,
    /// Security Toolkit, a file downloaded: this file says how it was made,
    /// and nobody signed it.
    pub tk_dl_made_nobody: &'static str,
    /// Security Toolkit, a file downloaded: the file that says how it was made
    /// is not the one of the list.
    pub tk_dl_made_changed: &'static str,
    /// Nothing was found beside the file.
    pub tk_dl_none: &'static str,
    /// Guide.
    pub gi_security_toolkit: &'static str,
    /// Setting description.
    pub d_autocorrect: &'static str,
    /// Guide: Model Studio.
    pub gi_model_studio: &'static str,
    /// Model Studio title.
    pub ms_title: &'static str,
    /// Model Studio subtitle.
    pub ms_subtitle: &'static str,
    /// Tab: a model file.
    pub ms_tab_model: &'static str,
    /// Tab: memory calculator.
    pub ms_tab_memory: &'static str,
    /// Tab: dataset.
    pub ms_tab_data: &'static str,
    /// Tab: training runs.
    pub ms_tab_runs: &'static str,
    /// Tab: new project.
    pub ms_tab_new: &'static str,
    /// Hint of the path field.
    pub ms_path_hint: &'static str,
    /// Button: choose a file.
    pub ms_choose: &'static str,
    /// Button: use the file open in the editor.
    pub ms_active_file: &'static str,
    /// Label before the files found in the project.
    pub ms_found: &'static str,
    /// Button: read a model file.
    pub ms_inspect: &'static str,
    /// A model is being read.
    pub ms_reading: &'static str,
    /// A file could not be read: {} the error.
    pub ms_failed: &'static str,
    /// Model Studio: another file was typed since; {} the file read, {} the
    /// button that reads the one typed.
    pub ms_other_file: &'static str,
    /// Safety: only data.
    pub ms_safe_data: &'static str,
    /// Safety: pickle with usual globals.
    pub ms_safe_usual: &'static str,
    /// Safety: unknown globals {}.
    pub ms_safe_unknown: &'static str,
    /// Safety: dangerous globals {}.
    pub ms_safe_dangerous: &'static str,
    /// Safety: pickle not read entirely.
    pub ms_safe_unread: &'static str,
    /// Safety: a Keras model with the code {}.
    pub ms_safe_keras_code: &'static str,
    /// Safety: a Keras model whose layers are not read.
    pub ms_safe_keras_unread: &'static str,
    /// Advice about pickle files.
    pub ms_pickle_advice: &'static str,
    /// Stat: format.
    pub ms_format: &'static str,
    /// Stat: file size.
    pub ms_size: &'static str,
    /// Stat: parameters.
    pub ms_parameters: &'static str,
    /// Stat: tensors.
    pub ms_tensors: &'static str,
    /// Stat: layers.
    pub ms_layers: &'static str,
    /// Stat: architecture.
    pub ms_architecture: &'static str,
    /// Button: compute the memory for this model.
    pub ms_to_memory: &'static str,
    /// Heading: what the pickle calls.
    pub ms_globals: &'static str,
    /// Heading: number types.
    pub ms_dtypes: &'static str,
    /// Heading: blocks ({} count).
    pub ms_blocks: &'static str,
    /// {} tensors.
    pub ms_n_tensors: &'static str,
    /// Heading: metadata.
    pub ms_metadata: &'static str,
    /// Button: AI writes the model card.
    pub ms_ai_card: &'static str,
    /// System prompt: model card.
    pub ms_ai_card_system: &'static str,
    /// Button: AI explains the dataset.
    pub ms_ai_data: &'static str,
    /// System prompt: dataset.
    pub ms_ai_data_system: &'static str,
    /// Button: AI explains the curves.
    pub ms_ai_runs: &'static str,
    /// System prompt: training run.
    pub ms_ai_runs_system: &'static str,
    /// Button: open the answer in the editor.
    pub ms_to_editor: &'static str,
    /// Intro of the memory tab.
    pub ms_memory_intro: &'static str,
    /// Label: hidden size.
    pub ms_hidden: &'static str,
    /// Label: KV heads ratio.
    pub ms_kv_ratio: &'static str,
    /// Hint of the KV ratio.
    pub ms_kv_ratio_hint: &'static str,
    /// Label: context length.
    pub ms_context: &'static str,
    /// Heading: precision.
    pub ms_precision: &'static str,
    /// Heading: memory to answer.
    pub ms_to_answer: &'static str,
    /// Stat: weights.
    pub ms_weights: &'static str,
    /// Stat: KV cache.
    pub ms_kv_cache: &'static str,
    /// Stat: total.
    pub ms_total: &'static str,
    /// This computer's memory {}.
    pub ms_this_computer: &'static str,
    /// Heading: memory to train.
    pub ms_to_train: &'static str,
    /// Label: tokens per batch.
    pub ms_batch_tokens: &'static str,
    /// Training: full.
    pub ms_train_full: &'static str,
    /// Training: LoRA.
    pub ms_train_lora: &'static str,
    /// Training: QLoRA.
    pub ms_train_qlora: &'static str,
    /// Note on the estimates.
    pub ms_memory_note: &'static str,
    /// Intro of the data tab.
    pub ms_data_intro: &'static str,
    /// Button: check a dataset.
    pub ms_check: &'static str,
    /// Label: the model's context.
    pub ms_data_context: &'static str,
    /// Stat: dataset shape.
    pub ms_shape: &'static str,
    /// Stat: examples.
    pub ms_examples: &'static str,
    /// Stat: tokens.
    pub ms_tokens: &'static str,
    /// Stat: mean tokens.
    pub ms_mean: &'static str,
    /// Stat: longest.
    pub ms_longest: &'static str,
    /// Stat: faulty lines.
    pub ms_faulty: &'static str,
    /// Heading: example lengths.
    pub ms_sizes: &'static str,
    /// No fault found.
    pub ms_data_clean: &'static str,
    /// Heading: faults.
    pub ms_faults: &'static str,
    /// Heading: personal data.
    pub ms_personal: &'static str,
    /// Hint about personal data.
    pub ms_personal_hint: &'static str,
    /// Heading: examples shared with the other split.
    pub ms_shared: &'static str,
    /// No example shared with {} the other file.
    pub ms_shared_none: &'static str,
    /// Examples also in {} the other file.
    pub ms_shared_some: &'static str,
    /// Heading: labels.
    pub ms_labels: &'static str,
    /// The labels are unbalanced.
    pub ms_unbalanced: &'static str,
    /// Fault: invalid line.
    pub ms_f_invalid: &'static str,
    /// Fault: another shape.
    pub ms_f_other_shape: &'static str,
    /// Fault: empty.
    pub ms_f_empty: &'static str,
    /// Fault: duplicate.
    pub ms_f_duplicate: &'static str,
    /// Fault: unknown role.
    pub ms_f_bad_role: &'static str,
    /// Fault: no answer.
    pub ms_f_no_answer: &'static str,
    /// Fault: wrong turn order.
    pub ms_f_order: &'static str,
    /// Fault: longer than the context.
    pub ms_f_too_long: &'static str,
    /// Fault: no label.
    pub ms_f_no_label: &'static str,
    /// Personal: email.
    pub ms_p_email: &'static str,
    /// Personal: phone.
    pub ms_p_phone: &'static str,
    /// Personal: card.
    pub ms_p_card: &'static str,
    /// Personal: IBAN.
    pub ms_p_iban: &'static str,
    /// Personal: secrets.
    pub ms_p_secret: &'static str,
    /// Intro of the runs tab.
    pub ms_runs_intro: &'static str,
    /// Button: read a run.
    pub ms_read: &'static str,
    /// Finding: NaN in {} at step {}.
    pub ms_r_nan: &'static str,
    /// Finding: infinite in {} at step {}.
    pub ms_r_infinite: &'static str,
    /// Finding: overfitting, best at step {} ({}), now {}.
    pub ms_r_overfitting: &'static str,
    /// Finding: loss diverges from {} to {}.
    pub ms_r_diverging: &'static str,
    /// Finding: plateau at {}.
    pub ms_r_plateau: &'static str,
    /// Finding: learning from {} to {}.
    pub ms_r_learning: &'static str,
    /// Intro of the model tab.
    pub ms_model_intro: &'static str,
    /// Intro of the new project tab.
    pub ms_new_intro: &'static str,
    /// Kit: Ollama.
    pub ms_kit_ollama: &'static str,
    /// Kit: LoRA.
    pub ms_kit_lora: &'static str,
    /// Kit: PyTorch.
    pub ms_kit_pytorch: &'static str,
    /// Kit: scikit-learn.
    pub ms_kit_sklearn: &'static str,
    /// Label: project name.
    pub ms_name: &'static str,
    /// Button: create the project.
    pub ms_create: &'static str,
    /// Button: build the Ollama model.
    pub ms_ollama_create: &'static str,
    /// Hint of ollama create.
    pub ms_ollama_hint: &'static str,
    /// Where the project goes: {} folder.
    pub ms_new_where: &'static str,
    /// Created {} name, {} kit, in {} folder.
    pub ms_created: &'static str,
    /// Could not create {} folder: {} error.
    pub ms_create_failed: &'static str,
    /// Guide: Security Lab.
    pub gi_security_lab: &'static str,
    /// Security Lab title.
    pub sl_title: &'static str,
    /// Security Lab subtitle.
    pub sl_subtitle: &'static str,
    /// Summary: {} high, {} medium, {} low, {} requests.
    pub sl_summary: &'static str,
    /// Intro of the Security Lab.
    pub sl_intro: &'static str,
    /// Hint of the address field.
    pub sl_url_hint: &'static str,
    /// Label: most pages.
    pub sl_pages: &'static str,
    /// Checkbox: ask for sensitive files.
    pub sl_probes: &'static str,
    /// Hint of the probes checkbox.
    pub sl_probes_hint: &'static str,
    /// Visit in progress: {} requests.
    pub sl_running: &'static str,
    /// Button: stop.
    pub sl_stop: &'static str,
    /// Button: start.
    pub sl_start: &'static str,
    /// Consent for a site that is not local.
    pub sl_allowed: &'static str,
    /// Button: report.
    pub sl_report: &'static str,
    /// Report title.
    pub sl_report_title: &'static str,
    /// {} requests.
    pub sl_requests: &'static str,
    /// Seen in {} places.
    pub sl_seen: &'static str,
    /// Tab: issues.
    pub sl_tab_issues: &'static str,
    /// Tab: site map.
    pub sl_tab_map: &'static str,
    /// Tab: history.
    pub sl_tab_history: &'static str,
    /// Tab: compare.
    pub sl_tab_compare: &'static str,
    /// Tab: tokens.
    pub sl_tab_tokens: &'static str,
    /// Visit under way.
    pub sl_looking: &'static str,
    /// No issue.
    pub sl_none: &'static str,
    /// Severity: high.
    pub sl_high: &'static str,
    /// Severity: medium.
    pub sl_medium: &'static str,
    /// Severity: low.
    pub sl_low: &'static str,
    /// Severity: info.
    pub sl_info: &'static str,
    /// Button: AI explains the fixes.
    pub sl_ai: &'static str,
    /// System prompt: defensive explanation of the issues.
    pub sl_ai_system: &'static str,
    /// Hint: filter the history.
    pub sl_filter: &'static str,
    /// Pick a request.
    pub sl_pick: &'static str,
    /// Pick an answer to compare.
    pub sl_pick_one: &'static str,
    /// Button: send again.
    pub sl_resend: &'static str,
    /// Hint of send again.
    pub sl_resend_hint: &'static str,
    /// Button: compare as A.
    pub sl_compare_a: &'static str,
    /// Button: compare with B.
    pub sl_compare_b: &'static str,
    /// Button: copy the answer.
    pub sl_copy_answer: &'static str,
    /// How to compare.
    pub sl_compare_hint: &'static str,
    /// The two answers are the same.
    pub sl_same: &'static str,
    /// {} differences.
    pub sl_differences: &'static str,
    /// Intro of the tokens tab.
    pub sl_tokens_intro: &'static str,
    /// Label: cookie.
    pub sl_cookie: &'static str,
    /// No cookie chosen.
    pub sl_no_cookie: &'static str,
    /// Label: samples.
    pub sl_samples: &'static str,
    /// Button: collect.
    pub sl_collect: &'static str,
    /// Paste tokens.
    pub sl_paste: &'static str,
    /// Button: measure.
    pub sl_measure: &'static str,
    /// Verdict: strong.
    pub sl_strong: &'static str,
    /// Verdict: weak.
    pub sl_weak: &'static str,
    /// Verdict: guessable.
    pub sl_guessable: &'static str,
    /// Verdict: too few samples.
    pub sl_too_few: &'static str,
    /// {} tokens, {} unique, length {}, alphabet {}, {} bits measured of {} possible, {} fixed characters.
    pub sl_token_stats: &'static str,
    /// Tokens are sequential.
    pub sl_sequential: &'static str,
    /// {} tokens repeated.
    pub sl_repeated: &'static str,
    /// Security tools are off.
    pub sl_disabled: &'static str,
    /// Issue title: exposed_git.
    pub sl_i_exposed_git: &'static str,
    /// Issue advice: exposed_git.
    pub sl_a_exposed_git: &'static str,
    /// Issue title: exposed_env.
    pub sl_i_exposed_env: &'static str,
    /// Issue advice: exposed_env.
    pub sl_a_exposed_env: &'static str,
    /// Issue title: exposed_dump.
    pub sl_i_exposed_dump: &'static str,
    /// Issue advice: exposed_dump.
    pub sl_a_exposed_dump: &'static str,
    /// Issue title: exposed_config.
    pub sl_i_exposed_config: &'static str,
    /// Issue advice: exposed_config.
    pub sl_a_exposed_config: &'static str,
    /// Issue title: secret.
    pub sl_i_secret: &'static str,
    /// Issue advice: secret.
    pub sl_a_secret: &'static str,
    /// Issue title: password_http.
    pub sl_i_password_http: &'static str,
    /// Issue advice: password_http.
    pub sl_a_password_http: &'static str,
    /// Issue title: exposed_status.
    pub sl_i_exposed_status: &'static str,
    /// Issue advice: exposed_status.
    pub sl_a_exposed_status: &'static str,
    /// Issue title: exposed_listing.
    pub sl_i_exposed_listing: &'static str,
    /// Issue advice: exposed_listing.
    pub sl_a_exposed_listing: &'static str,
    /// Issue title: directory_listing.
    pub sl_i_directory_listing: &'static str,
    /// Issue advice: directory_listing.
    pub sl_a_directory_listing: &'static str,
    /// Issue title: debug_error.
    pub sl_i_debug_error: &'static str,
    /// Issue advice: debug_error.
    pub sl_a_debug_error: &'static str,
    /// Issue title: cors.
    pub sl_i_cors: &'static str,
    /// Issue advice: cors.
    pub sl_a_cors: &'static str,
    /// Issue title: mixed_content.
    pub sl_i_mixed_content: &'static str,
    /// Issue advice: mixed_content.
    pub sl_a_mixed_content: &'static str,
    /// Issue title: insecure_form.
    pub sl_i_insecure_form: &'static str,
    /// Issue advice: insecure_form.
    pub sl_a_insecure_form: &'static str,
    /// Issue title: password_get.
    pub sl_i_password_get: &'static str,
    /// Issue advice: password_get.
    pub sl_a_password_get: &'static str,
    /// Issue title: cookie.
    pub sl_i_cookie: &'static str,
    /// Issue advice: cookie.
    pub sl_a_cookie: &'static str,
    /// Issue title: missing_csp.
    pub sl_i_missing_csp: &'static str,
    /// Issue advice: missing_csp.
    pub sl_a_missing_csp: &'static str,
    /// Issue title: clickjacking.
    pub sl_i_clickjacking: &'static str,
    /// Issue advice: clickjacking.
    pub sl_a_clickjacking: &'static str,
    /// Issue title: missing_hsts.
    pub sl_i_missing_hsts: &'static str,
    /// Issue advice: missing_hsts.
    pub sl_a_missing_hsts: &'static str,
    /// Issue title: csrf.
    pub sl_i_csrf: &'static str,
    /// Issue advice: csrf.
    pub sl_a_csrf: &'static str,
    /// Issue title: no_sri.
    pub sl_i_no_sri: &'static str,
    /// Issue advice: no_sri.
    pub sl_a_no_sri: &'static str,
    /// Issue title: nosniff.
    pub sl_i_nosniff: &'static str,
    /// Issue advice: nosniff.
    pub sl_a_nosniff: &'static str,
    /// Issue title: version.
    pub sl_i_version: &'static str,
    /// Issue advice: version.
    pub sl_a_version: &'static str,
    /// Issue title: source_map.
    pub sl_i_source_map: &'static str,
    /// Issue advice: source_map.
    pub sl_a_source_map: &'static str,
    /// Issue title: internal_ip.
    pub sl_i_internal_ip: &'static str,
    /// Issue advice: internal_ip.
    pub sl_a_internal_ip: &'static str,
    /// Issue title: server_error.
    pub sl_i_server_error: &'static str,
    /// Issue advice: server_error.
    pub sl_a_server_error: &'static str,
    /// Issue title: email.
    pub sl_i_email: &'static str,
    /// Issue advice: email.
    pub sl_a_email: &'static str,
    /// Issue title: comment.
    pub sl_i_comment: &'static str,
    /// Issue advice: comment.
    pub sl_a_comment: &'static str,
    /// Issue title: security_txt.
    pub sl_i_security_txt: &'static str,
    /// Issue advice: security_txt.
    pub sl_a_security_txt: &'static str,
    /// Setting: security tools shown.
    pub l_security_tools: &'static str,
    /// Description of the security tools setting.
    pub d_security_tools: &'static str,
    /// Setting: the time of the frames shown.
    pub l_frame_times: &'static str,
    /// Description of the frame times setting.
    pub d_frame_times: &'static str,
    /// Status bar: frames in the last second, and their time (p50, p95).
    pub frame_times: &'static str,
    /// Hover of the frame times in the status bar.
    pub frame_times_help: &'static str,
    /// JSON: the text ends before the value does.
    pub json_f_end: &'static str,
    /// JSON: a character that cannot be there; {} is it.
    pub json_f_unexpected: &'static str,
    /// JSON: a string not closed.
    pub json_f_unclosed_string: &'static str,
    /// JSON: an escape that JSON does not have.
    pub json_f_bad_escape: &'static str,
    /// JSON: a tab or a new line inside a string.
    pub json_f_control: &'static str,
    /// JSON: not a number of JSON; {} is it.
    pub json_f_bad_number: &'static str,
    /// JSON: a word that is not true, false or null; {} is it.
    pub json_f_bad_word: &'static str,
    /// JSON: a string in single quotes.
    pub json_f_single_quotes: &'static str,
    /// JSON: a key that is not a string.
    pub json_f_key_not_string: &'static str,
    /// JSON: no colon after a key.
    pub json_f_no_colon: &'static str,
    /// JSON: no comma between two values.
    pub json_f_no_comma: &'static str,
    /// JSON: a comma before a closing bracket.
    pub json_f_trailing_comma: &'static str,
    /// JSON: a comment, which plain JSON does not take.
    pub json_f_comment: &'static str,
    /// JSON: a comment that does not end.
    pub json_f_unclosed_comment: &'static str,
    /// JSON: more after the value.
    pub json_f_after_end: &'static str,
    /// JSON: the same key twice; {} is it.
    pub json_f_duplicate: &'static str,
    /// JSON: where the error is; line, then message.
    pub json_error_at: &'static str,
    /// JSON: already formatted.
    pub json_already: &'static str,
    /// JSON: the command needs a JSON file.
    pub json_not_json: &'static str,
    /// JSON: the path copied; {} is it.
    pub json_path_copied: &'static str,
    /// JSON: the path of the whole document.
    pub json_path_top: &'static str,
    /// JSON: the hover of the path in the breadcrumbs.
    pub json_path_hint: &'static str,
    /// JSON: the status bar when JSON is checked by VYRON itself.
    pub json_status: &'static str,
    /// JSON: hover of the status item.
    pub json_status_help: &'static str,
    /// JSON: the banner over a file on one line; the number of characters.
    pub json_crammed: &'static str,
    /// JSON: the button that formats the file.
    pub json_crammed_format: &'static str,
    /// JSON: the button that opens it as a table.
    pub json_crammed_table: &'static str,
    /// JSON: hide the banner.
    pub json_crammed_dismiss: &'static str,
    pub d_line_numbers: &'static str,
    /// Label of the setting of the relative line numbers.
    pub l_relative_numbers: &'static str,
    /// What the relative line numbers do.
    pub d_relative_numbers: &'static str,
    /// Settings: the height of a line.
    pub l_line_height: &'static str,
    /// Settings: what the height of a line is.
    pub d_line_height: &'static str,
    pub d_highlight: &'static str,
    pub d_cursor_blink: &'static str,
    /// Settings: the shape of the caret.
    pub l_cursor_style: &'static str,
    /// Settings: what the shape of the caret is.
    pub d_cursor_style: &'static str,
    /// The caret as a line.
    pub cursor_line: &'static str,
    /// The caret as a block.
    pub cursor_block: &'static str,
    /// The caret as a line under the character.
    pub cursor_underline: &'static str,
    pub open_editors: &'static str,
    pub common_section: &'static str,
    pub l_minimap: &'static str,
    pub d_minimap: &'static str,
    pub l_guides: &'static str,
    pub d_guides: &'static str,
    /// Label of the setting of the rulers.
    pub l_rulers: &'static str,
    /// What the rulers do.
    pub d_rulers: &'static str,
    pub l_smooth_caret: &'static str,
    pub d_smooth_caret: &'static str,
    pub l_match_brackets: &'static str,
    pub d_match_brackets: &'static str,
    pub l_occurrences: &'static str,
    pub d_occurrences: &'static str,
    pub l_auto_close: &'static str,
    pub d_auto_close: &'static str,
    /// Label of the setting that reindents pasted lines.
    pub l_indent_on_paste: &'static str,
    /// Description of the setting that reindents pasted lines.
    pub d_indent_on_paste: &'static str,
    /// Name of the setting: lines kept in view around the caret.
    pub l_surrounding_lines: &'static str,
    /// Description of the setting: lines kept in view around the caret.
    pub d_surrounding_lines: &'static str,
    /// Label of the Emmet setting.
    pub l_emmet: &'static str,
    /// Description of the Emmet setting.
    pub d_emmet: &'static str,
    /// Label of the snippets setting.
    pub l_snippets: &'static str,
    /// Description of the snippets setting.
    pub d_snippets: &'static str,
    /// Label of the inlay hints setting.
    pub l_inlay_hints: &'static str,
    /// Description of the inlay hints setting.
    pub d_inlay_hints: &'static str,
    /// The label of the setting of the code lenses.
    pub l_code_lens: &'static str,
    /// What the setting of the code lenses does.
    pub d_code_lens: &'static str,
    /// A code lens counted nothing. {} is its title.
    pub lens_nothing: &'static str,
    /// VYRON cannot do what a code lens says. {} is its title.
    pub lens_unsupported: &'static str,
    /// A code lens of VYRON itself: starts the program of the file.
    pub lens_run: &'static str,
    /// A code lens: runs one test.
    pub lens_run_test: &'static str,
    /// A code lens: runs the tests of a class.
    pub lens_run_tests: &'static str,
    /// A code lens: runs one benchmark.
    pub lens_run_benchmark: &'static str,
    /// A script whose program is missing: its name.
    pub script_needs: &'static str,
    /// The same, on Windows.
    pub script_needs_windows: &'static str,
    /// The setting of semantic coloring.
    pub l_semantic: &'static str,
    /// What semantic coloring does.
    pub d_semantic: &'static str,
    /// The setting of word wrap.
    pub l_word_wrap: &'static str,
    /// What word wrap does.
    pub d_word_wrap: &'static str,
    /// The setting that draws the spaces.
    pub l_render_whitespace: &'static str,
    /// What drawing the spaces does.
    pub d_render_whitespace: &'static str,
    /// The setting of the squares of colour in the code.
    pub l_color_swatches: &'static str,
    /// What the squares of colour do.
    pub d_color_swatches: &'static str,
    /// Label of the setting that closes the tags.
    pub l_close_tags: &'static str,
    /// Description of the setting that closes the tags.
    pub d_close_tags: &'static str,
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
    /// Calling the person back when they are in another window.
    pub nt_call: &'static str,
    /// What it does.
    pub nt_call_help: &'static str,
    /// A program they started is over.
    pub nt_done: &'static str,
    /// It is over, and failed.
    pub nt_failed: &'static str,
    /// An agent is over.
    pub nt_agent_over: &'static str,
    /// An agent waits for them.
    pub nt_agent_asks: &'static str,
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
    /// Label of the setting that follows the .editorconfig files.
    pub l_editorconfig: &'static str,
    /// Description of the setting that follows the .editorconfig files.
    pub d_editorconfig: &'static str,
    /// Hover text of the indentation in the status bar, when a .editorconfig file sets it.
    pub indent_editorconfig: &'static str,
    pub d_exclude: &'static str,
    pub l_nesting: &'static str,
    pub d_nesting: &'static str,
    /// Label of the setting of preview tabs.
    pub l_preview_tabs: &'static str,
    /// The most tabs open at once.
    pub l_tab_limit: &'static str,
    /// What the limit of tabs does.
    pub d_tab_limit: &'static str,
    /// Description of the setting of preview tabs.
    pub d_preview_tabs: &'static str,
    /// Label of the compact folders setting.
    pub l_compact_folders: &'static str,
    /// Help of the compact folders setting.
    pub d_compact_folders: &'static str,
    /// Title of the Ctrl+Tab list.
    pub switcher_title: &'static str,
    /// Under the Ctrl+Tab list.
    pub switcher_hint: &'static str,
    /// Hover text of a preview tab.
    pub tab_preview: &'static str,
    /// Hover text of a part of the breadcrumbs.
    pub crumb_hint: &'static str,
    /// Hover text of the line that goes up a folder in the breadcrumbs list.
    pub crumb_up: &'static str,
    /// When the folder listed from the breadcrumbs is empty.
    pub crumb_empty: &'static str,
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
    /// Assistant.
    pub ai_you: &'static str,
    /// Assistant.
    pub ai_assistant: &'static str,
    /// Assistant.
    pub ai_placeholder: &'static str,
    /// Assistant.
    pub ai_send: &'static str,
    /// Assistant.
    pub ai_stop: &'static str,
    /// Assistant.
    pub ai_new: &'static str,
    /// Assistant.
    pub ai_context: &'static str,
    /// The word that names the selection after @ (no space, no accent problems: typed by the person).
    pub ai_at_selection: &'static str,
    /// The word that names the problems after @.
    pub ai_at_problems: &'static str,
    /// The word that names the changes not committed after @.
    pub ai_at_diff: &'static str,
    /// The word that names the end of the terminal after @.
    pub ai_at_terminal: &'static str,
    /// What @selection brings.
    pub ai_at_selection_doc: &'static str,
    /// What @problems brings.
    pub ai_at_problems_doc: &'static str,
    /// What @diff brings.
    pub ai_at_diff_doc: &'static str,
    /// What @terminal brings.
    pub ai_at_terminal_doc: &'static str,
    /// What @ followed by a file brings.
    pub ai_at_file_doc: &'static str,
    /// Said to the model when a file named with @ cannot be read.
    pub ai_at_unreadable: &'static str,
    /// Said to the model when @selection is used with nothing selected.
    pub ai_at_no_selection: &'static str,
    /// Said to the model when @terminal is used with no terminal.
    pub ai_at_no_terminal: &'static str,
    /// The word of the hot spots of the project.
    pub ai_at_hotspots: &'static str,
    /// The word of who knows the code.
    pub ai_at_experts: &'static str,
    /// The word of what uses what.
    pub ai_at_graph: &'static str,
    /// The word of the tests.
    pub ai_at_tests: &'static str,
    /// The word of the dependencies.
    pub ai_at_dependencies: &'static str,
    /// The word of the history.
    pub ai_at_history: &'static str,
    /// What `@` + the word of hotspots brings.
    pub ai_at_hotspots_doc: &'static str,
    /// What `@` + the word of experts brings.
    pub ai_at_experts_doc: &'static str,
    /// What `@` + the word of graph brings.
    pub ai_at_graph_doc: &'static str,
    /// What `@` + the word of tests brings.
    pub ai_at_tests_doc: &'static str,
    /// What `@` + the word of dependencies brings.
    pub ai_at_dependencies_doc: &'static str,
    /// What `@` + the word of history brings.
    pub ai_at_history_doc: &'static str,
    /// The tools of the project are asked, before the question goes: the
    /// mentions.
    pub ai_gathering: &'static str,
    /// Under the question: the files of rules of the project that go with each question. {} is their list.
    pub ai_rules: &'static str,
    /// Hover of the rules line.
    pub ai_rules_hint: &'static str,
    /// The bar of the conflicts of a merge: which one, of how many.
    pub mc_count: &'static str,
    /// Hover of the count of conflicts.
    pub mc_help: &'static str,
    /// Hover: the conflict before.
    pub mc_previous: &'static str,
    /// Hover: the conflict after.
    pub mc_next: &'static str,
    /// Button: keep the current side. {} is its branch.
    pub mc_current: &'static str,
    /// Hover of the current side button.
    pub mc_current_hint: &'static str,
    /// Button: keep the incoming side. {} is its branch.
    pub mc_incoming: &'static str,
    /// Hover of the incoming side button.
    pub mc_incoming_hint: &'static str,
    /// Button: keep both sides.
    pub mc_both: &'static str,
    /// Hover of the both button.
    pub mc_both_hint: &'static str,
    /// Button: keep the base (diff3).
    pub mc_base: &'static str,
    /// Hover of the base button.
    pub mc_base_hint: &'static str,
    /// Button: merge the two sides with the assistant.
    pub mc_ai: &'static str,
    /// Hover of the AI merge button.
    pub mc_ai_hint: &'static str,
    /// Instruction given to the model to resolve a merge conflict. {} current branch, {} incoming branch. Written to the model.
    pub mc_ai_instruction: &'static str,
    /// Assistant.
    pub ai_lines: &'static str,
    /// Assistant.
    pub ai_insert: &'static str,
    /// Assistant.
    pub ai_copy: &'static str,
    /// Assistant.
    pub ai_model: &'static str,
    /// Assistant.
    pub ai_no_model: &'static str,
    /// Assistant.
    pub ai_writing: &'static str,
    /// Assistant.
    pub ai_empty: &'static str,
    /// Assistant.
    pub ai_settings: &'static str,
    /// Assistant.
    pub ai_retry: &'static str,
    /// Assistant.
    pub ai_refresh: &'static str,
    /// Assistant.
    pub ai_system: &'static str,
    /// The heading of the provider of the assistant.
    pub ai_provider: &'static str,
    /// The name of a server of the user that speaks the protocol of OpenAI.
    pub ai_custom: &'static str,
    /// The badge of a free model or provider.
    pub ai_free: &'static str,
    /// The badge of a provider on this machine.
    pub ai_local: &'static str,
    /// Where the key is read: the variable.
    pub ai_key_from: &'static str,
    /// A key is needed: the provider, the variable.
    pub ai_key_missing: &'static str,
    /// The link to make a key.
    pub ai_get_key: &'static str,
    /// The button that opens the settings to add a key.
    pub ai_add_key: &'static str,
    /// Saves the key and tries the provider.
    pub ai_key_save_test: &'static str,
    /// Tries a provider that needs no key.
    pub ai_test: &'static str,
    /// The hint of the field of a key saved.
    pub ai_key_saved: &'static str,
    /// The hint of the field of a key.
    pub ai_key_paste: &'static str,
    /// Forgets the key saved.
    pub ai_key_forget: &'static str,
    /// While the provider is tried.
    pub ai_key_testing: &'static str,
    /// The provider answered: the number of its models.
    pub ai_key_ok: &'static str,
    /// The hint of the instruction to rewrite lines.
    pub ai_edit_hint: &'static str,
    /// The hint of the instruction to write code at the caret.
    pub ai_edit_write_hint: &'static str,
    /// Said to the model: the lines to rewrite, from, to.
    pub ai_edit_lines: &'static str,
    /// Said to the model: where to write code.
    pub ai_edit_insert: &'static str,
    /// Said to the model: before the instruction of the person.
    pub ai_edit_instruction: &'static str,
    /// What is asked to fix a problem: its message.
    pub ai_fix_instruction: &'static str,
    /// No problem at the caret: the change is to describe.
    pub ai_fix_none: &'static str,
    /// The question: send the text of a private file?
    pub ai_private_title: &'static str,
    /// Said under it: the file, where its text would go.
    pub ai_private_text: &'static str,
    /// What is hidden of it, and what is not.
    pub ai_private_known: &'static str,
    /// Lets the file be sent.
    pub ai_private_send: &'static str,
    /// Keeps the file here.
    pub ai_private_keep: &'static str,
    /// The person kept the file: its name.
    pub ai_private_refused: &'static str,
    /// No suggestion in a private file: its name.
    pub ai_inline_private: &'static str,
    /// The answer lost a secret hidden from the model: it is not used.
    pub ai_secret_lost: &'static str,
    /// A secret of the lines is not in the change any more.
    pub ai_secret_gone: &'static str,
    /// Code with dots in place of a secret is not inserted.
    pub ai_insert_hidden: &'static str,
    /// An answer to run or to save has dots in place of a secret.
    pub ai_answer_hidden: &'static str,
    /// Extensions: Installs an extension from a folder.
    pub ext_install_folder: &'static str,
    /// Extensions: The extensions installed: their number.
    pub ext_installed: &'static str,
    /// Extensions: The catalog that comes with VYRON.
    pub ext_catalog: &'static str,
    /// Extensions: No extension installed yet.
    pub ext_none: &'static str,
    /// Extensions: Every extension of the catalog is installed.
    pub ext_all_installed: &'static str,
    /// The modules of the catalog being checked.
    pub ext_catalog_reading: &'static str,
    /// An extension of a folder being checked before it is offered.
    pub ext_checking: &'static str,
    /// What an extension logged, in its card: how many lines.
    pub ext_log: &'static str,
    /// Empties the log of an extension.
    pub ext_log_clear: &'static str,
    /// Extensions: Installs an extension.
    pub ext_install: &'static str,
    /// Extensions: Updates an extension: the version.
    pub ext_update: &'static str,
    /// Extensions: Removes an extension.
    pub ext_uninstall: &'static str,
    /// Extensions: The switch that turns an extension on.
    pub ext_enabled: &'static str,
    /// Extensions: Its commands, in the palette: their number.
    pub ext_commands: &'static str,
    /// Extensions: its one command, in the palette.
    pub ext_command_one: &'static str,
    /// Extensions: A command refused: its files changed.
    pub ext_modified: &'static str,
    /// Extensions: On its card: its files changed.
    pub ext_modified_card: &'static str,
    /// Extensions: Installs it again.
    pub ext_reinstall: &'static str,
    /// Neovim: it was not found.
    pub nvim_not_found: &'static str,
    /// Neovim: it started; its version.
    pub nvim_started: &'static str,
    /// Neovim: it exited.
    pub nvim_exited: &'static str,
    /// Neovim: it does not cover documents with changes not saved.
    pub nvim_unsaved: &'static str,
    /// Neovim: a problem.
    pub nvim_error: &'static str,
    /// Preferences: the title of the Neovim section.
    pub nvim_section: &'static str,
    /// Preferences: edit with Neovim.
    pub l_nvim_enabled: &'static str,
    /// Preferences: what editing with Neovim means.
    pub d_nvim_enabled: &'static str,
    /// Preferences: the program.
    pub l_nvim_path: &'static str,
    /// Preferences: where the program is looked for.
    pub d_nvim_path: &'static str,
    /// Preferences: arguments.
    pub l_nvim_args: &'static str,
    /// Preferences: what the arguments are.
    pub d_nvim_args: &'static str,
    /// Preferences: Neovide compatible.
    pub l_neovide: &'static str,
    /// Preferences: what it does.
    pub d_neovide: &'static str,
    /// Preferences: NVIM_APPNAME.
    pub l_nvim_appname: &'static str,
    /// Preferences: what it does.
    pub d_nvim_appname: &'static str,
    /// Title of the timeline: {} is the file.
    pub tl_title: &'static str,
    /// The versions are read.
    pub tl_loading: &'static str,
    /// No version yet.
    pub tl_empty: &'static str,
    /// No file to show.
    pub tl_no_file: &'static str,
    /// The text now.
    pub tl_now: &'static str,
    /// A local save.
    pub tl_saved: &'static str,
    /// A version written by a model.
    pub tl_agent: &'static str,
    /// A version written by a tool of VYRON.
    pub tl_tool: &'static str,
    /// What a file held before one of them wrote it.
    pub tl_before: &'static str,
    /// A commit.
    pub tl_commit: &'static str,
    /// Compare with the text now.
    pub tl_compare_now: &'static str,
    /// Compare with the previous version.
    pub tl_compare_previous: &'static str,
    /// Put this version back.
    pub tl_restore: &'static str,
    /// Restored: {} is the version.
    pub tl_restored: &'static str,
    /// How to move.
    pub tl_help: &'static str,
    /// Lines of a version: {}.
    pub tl_lines: &'static str,
    /// Title of the window.
    pub dg_title: &'static str,
    /// {} dependencies in {} manifests.
    pub dg_summary: &'static str,
    /// No dependency found.
    pub dg_none: &'static str,
    /// No project open.
    pub dg_no_project: &'static str,
    /// Check online.
    pub dg_check: &'static str,
    /// Checking.
    pub dg_checking: &'static str,
    /// Stop checking.
    pub dg_stop: &'static str,
    /// What the check sends.
    pub dg_privacy: &'static str,
    /// {} vulnerable · {} to update · {} up to date.
    pub dg_result: &'static str,
    /// {} checks failed: {}.
    pub dg_errors: &'static str,
    /// Filter: all.
    pub dg_all: &'static str,
    /// Filter, and state: vulnerable.
    pub dg_vulnerable: &'static str,
    /// One dependency with a known vulnerability.
    pub dg_flawed: &'static str,
    /// Filter: to update.
    pub dg_outdated: &'static str,
    /// State: up to date.
    pub dg_up_to_date: &'static str,
    /// A newer major version.
    pub dg_breaking: &'static str,
    /// A compatible update.
    pub dg_update: &'static str,
    /// Version not locked.
    pub dg_unresolved: &'static str,
    /// Beside a package that nothing online can tell about.
    pub dg_not_checked: &'static str,
    /// Why.
    pub dg_not_checked_hint: &'static str,
    /// Fixed in {}.
    pub dg_fixed_in: &'static str,
    /// Read the manifests again.
    pub dg_reload: &'static str,
    /// Checked {} (ago).
    pub dg_checked: &'static str,
    /// Dependency Guardian: the last check is old, or was about other versions.
    pub dg_again: &'static str,
    /// Open the manifest at the line.
    pub dg_open: &'static str,
    /// The list of the licences.
    pub dg_licences: &'static str,
    /// How many packages the project is made of, and how many it names.
    pub dg_whole: &'static str,
    /// Where the licences come from.
    pub dg_licences_hint: &'static str,
    /// The manifests whose packages bring others that are not known.
    pub dg_short: &'static str,
    /// Licences like the AGPL.
    pub dg_asks_network: &'static str,
    /// Licences like the GPL.
    pub dg_asks_whole: &'static str,
    /// Licences VYRON does not sort.
    pub dg_asks_reading: &'static str,
    /// Packages whose licence was not found.
    pub dg_no_licence: &'static str,
    /// Licences like the MPL.
    pub dg_asks_files: &'static str,
    /// Licences like MIT.
    pub dg_asks_notice: &'static str,
    /// The packages without a licence.
    pub dg_unnamed: &'static str,
    /// Which dependencies bring a package.
    pub dg_brought: &'static str,
    /// The packages no manifest names.
    pub dg_others: &'static str,
    /// A package nobody maintains any more.
    pub dg_unmaintained: &'static str,
    /// Code Radar: its title.
    pub rd_title: &'static str,
    /// Code Radar: while it reads.
    pub rd_scanning: &'static str,
    /// Code Radar: what was read.
    pub rd_summary: &'static str,
    /// Code Radar: the project was too big.
    pub rd_cut: &'static str,
    /// Code Radar: the tab of the notes.
    pub rd_notes: &'static str,
    /// Code Radar: the tab of the secrets.
    pub rd_secrets: &'static str,
    /// Code Radar: no notes.
    pub rd_no_notes: &'static str,
    /// Code Radar: no secrets.
    pub rd_no_secrets: &'static str,
    /// Code Radar: notes grouped by file.
    pub rd_by_file: &'static str,
    /// Code Radar: oldest notes first.
    pub rd_oldest: &'static str,
    /// Code Radar: a note not committed yet.
    pub rd_not_committed: &'static str,
    /// Code Radar: what the secrets tab is.
    pub rd_secrets_help: &'static str,
    /// Code Radar: a secret in a file in Git.
    pub rd_in_git: &'static str,
    /// Code Radar: why a secret in Git is serious.
    pub rd_in_git_help: &'static str,
    /// Code Radar: a secret in a file out of Git.
    pub rd_local: &'static str,
    /// Code Radar: a secret in a test.
    pub rd_in_test: &'static str,
    /// Code Radar: what a secret in a test means, and how to mark an example.
    pub rd_in_test_help: &'static str,
    /// Code Radar: a value that may be a secret.
    pub rd_maybe: &'static str,
    /// Code Radar: the key of a service.
    pub rd_key: &'static str,
    /// Code Radar: a token of a service.
    pub rd_token: &'static str,
    /// Code Radar: the address of a webhook.
    pub rd_webhook: &'static str,
    /// Code Radar: a private key.
    pub rd_private_key: &'static str,
    /// Code Radar: a password in an address.
    pub rd_password_url: &'static str,
    /// Code Radar: a password in clear.
    pub rd_password_clear: &'static str,
    /// Code Radar: a JSON Web Token.
    pub rd_jwt: &'static str,
    /// Hotspots: its title.
    pub hs_title: &'static str,
    /// Hotspots: what was read.
    pub hs_summary: &'static str,
    /// Hotspots: a period in days.
    pub hs_days: &'static str,
    /// Hotspots: a period of a year.
    pub hs_year: &'static str,
    /// Hotspots: how to read the map.
    pub hs_help: &'static str,
    /// Hotspots: a project out of Git.
    pub hs_no_git: &'static str,
    /// Hotspots: the list of the hottest files.
    pub hs_top: &'static str,
    /// Hotspots: nothing changed in the period.
    pub hs_quiet: &'static str,
    /// Hotspots: the lines and commits of a file.
    pub hs_tip: &'static str,
    /// Hotspots: the cold end of the legend.
    pub hs_cold: &'static str,
    /// Hotspots: the hot end of the legend.
    pub hs_hot: &'static str,
    /// The guide: Hotspots.
    pub gi_hotspots: &'static str,
    /// Project Graph: its title.
    pub pg_title: &'static str,
    /// Project Graph: the size of the graph.
    pub pg_summary: &'static str,
    /// Project Graph: the size of the graph by folder.
    pub pg_summary_folders: &'static str,
    /// Project Graph: how many files of a project too big were read, and how
    /// many it has.
    pub pg_cut: &'static str,
    /// Project Graph: there are too many links to draw those of all.
    pub pg_too_many: &'static str,
    /// Project Graph: the lines of a file.
    pub pg_lines: &'static str,
    /// Project Graph: a node for each file.
    pub pg_files: &'static str,
    /// Project Graph: a node for each folder.
    pub pg_folders: &'static str,
    /// Project Graph: the search field.
    pub pg_search: &'static str,
    /// Project Graph: how to use the canvas.
    pub pg_help: &'static str,
    /// Project Graph: what the chosen file uses.
    pub pg_uses: &'static str,
    /// Project Graph: what uses the chosen file.
    pub pg_used_by: &'static str,
    /// Project Graph: the circles of files.
    pub pg_cycles: &'static str,
    /// Project Graph: what a cycle is.
    pub pg_cycles_help: &'static str,
    /// Project Graph: no cycle.
    pub pg_no_cycles: &'static str,
    /// Project Graph: no code read.
    pub pg_empty: &'static str,
    /// Project Graph: when nothing is chosen.
    pub pg_pick: &'static str,
    /// Project Graph: the button that centres the graph.
    pub pg_fit: &'static str,
    /// Project Graph: open the chosen file.
    pub pg_open: &'static str,
    /// Project Graph: the functions and types of the chosen file.
    pub pg_code: &'static str,
    /// Project Graph: the functions whose name answers the search.
    pub pg_found: &'static str,
    /// Project Graph: the tests that try the chosen function.
    pub pg_tests: &'static str,
    /// Project Graph: no test tries the chosen function.
    pub pg_no_tests: &'static str,
    /// Project Graph: a test, and how many functions lead from it.
    pub pg_steps: &'static str,
    /// Project Graph: what the question mark after a name means.
    pub pg_doubt: &'static str,
    /// Project Graph: while the functions are read.
    pub pg_reading: &'static str,
    /// Project Graph: how many are not listed.
    pub pg_more: &'static str,
    /// Project Graph: a file that uses it outside of any function.
    pub pg_outside: &'static str,
    /// Project Graph: from a function back to its file.
    pub pg_back: &'static str,
    /// Project Graph: the title of what changing a function may break.
    pub pg_if_changed: &'static str,
    /// Project Graph: how many tests go through it.
    pub pg_watched: &'static str,
    /// Project Graph: only tests that may be about another one.
    pub pg_perhaps_watched: &'static str,
    /// Project Graph: no test goes through it.
    pub pg_not_watched: &'static str,
    /// Project Graph: nothing uses the function.
    pub pg_alone: &'static str,
    /// Project Graph: how much depends on it, in how many files.
    pub pg_depend: &'static str,
    /// Project Graph: how much may depend on it.
    pub pg_may_depend: &'static str,
    /// Project Graph: the tests that fail already.
    pub pg_failing: &'static str,
    /// Project Graph: the tests that pass or fail by chance.
    pub pg_unstable: &'static str,
    /// Project Graph: a function not written on the disk yet.
    pub pg_not_saved: &'static str,
    /// Project Graph: the caret is in no function.
    pub pg_no_function: &'static str,
    /// Project Graph: the title of the commits that changed an element.
    pub pg_past: &'static str,
    /// Project Graph: no file and no function has the name looked for.
    pub pg_none_found: &'static str,
    /// Project Graph: nothing of the element is in a commit yet.
    pub pg_past_new: &'static str,
    /// Project Graph: Git could not say what changed an element: why.
    pub pg_past_unread: &'static str,
    /// Project Graph: only the last commits are on this computer.
    pub pg_past_short: &'static str,
    /// Project Graph: shows all the commits read.
    pub pg_all_commits: &'static str,
    /// Project Graph: shows all the lines of an element.
    pub pg_all_lines: &'static str,
    /// Project Graph: shows less of an element.
    pub pg_less: &'static str,
    /// The security problems found in what is looked at, their number.
    pub pg_security: &'static str,
    /// Said while the security problems are looked for.
    pub pg_security_reading: &'static str,
    /// Said when no rule found anything there.
    pub pg_security_none: &'static str,
    /// A line of the file looked at.
    pub pg_line: &'static str,
    /// The agents that are there, their number.
    pub pg_agents: &'static str,
    /// Said over an agent: the click shows its conversation.
    pub pg_agent_open: &'static str,
    /// The hint where a question is typed, about this.
    pub pg_ask: &'static str,
    /// The same, when nothing is chosen.
    pub pg_ask_project: &'static str,
    /// The button that sends the question.
    pub pg_ask_send: &'static str,
    /// What a question is about when nothing is chosen.
    pub pg_whole: &'static str,
    /// Above a question: what it is about.
    pub pg_asked: &'static str,
    /// Takes an answer away.
    pub pg_ask_close: &'static str,
    /// The elements an answer cites, their number.
    pub pg_cited: &'static str,
    /// Said of an answer that cites none.
    pub pg_cites_none: &'static str,
    /// Said of the numbers it cites that it was not given.
    pub pg_cites_unknown: &'static str,
    /// Slow functions there, and how many.
    pub pg_slow: &'static str,
    /// What part of the time of a command a function takes.
    pub pg_slow_time: &'static str,
    /// What part of the memory of a command a function holds.
    pub pg_slow_memory: &'static str,
    /// Nothing was measured yet.
    pub pg_slow_none: &'static str,
    /// The steps and the jobs that try, build or check it.
    pub pg_makers: &'static str,
    /// No step nor job is about it.
    pub pg_makers_none: &'static str,
    /// The file of the workflows cannot be read: they are not among them.
    pub pg_makers_faults: &'static str,
    /// A step that builds it.
    pub pg_builds: &'static str,
    /// A step that runs its tests.
    pub pg_tries: &'static str,
    /// A step that reads it: analysis, format.
    pub pg_checks: &'static str,
    /// The files a job of the CI gives.
    pub pg_gives: &'static str,
    /// What the model is told before a question about the graph.
    pub pg_ask_system: &'static str,
    /// The page of Project Graph on the parts of the project.
    pub ar_title: &'static str,
    /// What that page is, under its title.
    pub ar_why: &'static str,
    /// The column of the project as it is.
    pub ar_today: &'static str,
    /// The column of the project once the ticked changes are made.
    pub ar_ticked: &'static str,
    /// The list of the versions to compare with, when none is chosen.
    pub ar_compare: &'static str,
    /// The last commit, among these versions.
    pub ar_last_commit: &'static str,
    /// A measure: how many parts there are.
    pub ar_parts: &'static str,
    /// A measure: how many pairs of parts are linked.
    pub ar_links: &'static str,
    /// A measure: how many groups of parts use each other in a circle.
    pub ar_circles: &'static str,
    /// A measure: the share of the files that a change may touch.
    pub ar_reach: &'static str,
    /// This share: a number.
    pub ar_share: &'static str,
    /// The changes that would make the project simpler: how many.
    pub ar_changes: &'static str,
    /// When there are none.
    pub ar_none: &'static str,
    /// A change: a part stops using another.
    pub ar_cut: &'static str,
    /// Why: the parts of the circle.
    pub ar_cut_why: &'static str,
    /// A change: how many files, the part they leave, the one they go to.
    pub ar_move: &'static str,
    /// Why: the part they go to, the one they leave.
    pub ar_move_why: &'static str,
    /// A link: a file, and the one it uses.
    pub ar_uses: &'static str,
    /// What differs, with the version compared.
    pub ar_since: &'static str,
    /// How many parts came.
    pub ar_parts_new: &'static str,
    /// How many parts went.
    pub ar_parts_gone: &'static str,
    /// How many links between parts came.
    pub ar_links_new: &'static str,
    /// How many links between parts went.
    pub ar_links_gone: &'static str,
    /// When nothing differs.
    pub ar_same: &'static str,
    /// A version that Git could not give: its name, what Git says.
    pub ar_unread: &'static str,
    /// The files that do several things: how many.
    pub ar_apart: &'static str,
    /// Why it would be simpler to divide them.
    pub ar_apart_why: &'static str,
    /// Such a group: its main names, its lines, how many other files use it.
    pub ar_group: &'static str,
    /// The types that go from one part to another: how many.
    pub ar_flows: &'static str,
    /// What that list is.
    pub ar_flows_why: &'static str,
    /// The field that finds one of them.
    pub ar_flows_find: &'static str,
    /// None has the text looked for.
    pub ar_flows_none: &'static str,
    /// After the name of a type: the part that defines it.
    pub ar_flow_home: &'static str,
    /// Before the parts whose functions give a type.
    pub ar_given: &'static str,
    /// Before the parts that use a type.
    pub ar_taken: &'static str,
    /// Project Graph, architecture: the title of the rules, {} is how many.
    pub ar_rules: &'static str,
    /// Project Graph, architecture: the project has no rules; {} is their file.
    pub ar_rules_none: &'static str,
    /// Project Graph, architecture: the button that writes the first ones.
    pub ar_rules_write: &'static str,
    /// Project Graph, architecture: the link to their file, {}.
    pub ar_rules_open: &'static str,
    /// Project Graph, architecture: none is broken.
    pub ar_rules_kept: &'static str,
    /// Project Graph, architecture: their file cannot be used: the file, the line, why.
    pub ar_rules_fault: &'static str,
    /// Project Graph, architecture: a rule: these never use those.
    pub ar_rule_never: &'static str,
    /// Project Graph, architecture: a rule: these use only those.
    pub ar_rule_only: &'static str,
    /// Project Graph, architecture: how many times it is broken.
    pub ar_rules_broken: &'static str,
    /// Project Graph, architecture: a rule names a place where no file is.
    pub ar_rules_nowhere: &'static str,
    /// Project Graph, architecture: the format is not known.
    pub ar_fault_format: &'static str,
    /// Project Graph, architecture: a rule needs one of the two.
    pub ar_fault_never_or_only: &'static str,
    /// Project Graph, architecture: a place out of the project, {}.
    pub ar_fault_place: &'static str,
    /// Project Graph, architecture: a check of a workflow: the rules of the architecture.
    pub wf_check_architecture: &'static str,
    /// Project Graph, architecture: the first file of the rules.
    pub ar_rules_first: &'static str,
    /// The guide: Project Graph.
    pub gi_graph: &'static str,
    /// Merge Requests: its title.
    pub mr_title: &'static str,
    /// Merge Requests: said where VYRON does not read proposals.
    pub mr_none_here: &'static str,
    /// Merge Requests: said while they are read.
    pub mr_loading: &'static str,
    /// Merge Requests: said when none waits.
    pub mr_empty: &'static str,
    /// Merge Requests: the button that goes back to the list.
    pub mr_all: &'static str,
    /// Merge Requests: a proposal its author has not finished.
    pub mr_draft: &'static str,
    /// Merge Requests: a proposal that is in.
    pub mr_merged: &'static str,
    /// Merge Requests: a proposal closed without going in.
    pub mr_closed: &'static str,
    /// Merge Requests: a proposal in conflict with the branch it goes to.
    pub mr_conflict: &'static str,
    /// Merge Requests: a proposal that something still holds.
    pub mr_held: &'static str,
    /// Merge Requests: what may hold a proposal.
    pub mr_held_help: &'static str,
    /// Merge Requests: who said yes.
    pub mr_approved_by: &'static str,
    /// Merge Requests: who asks for something to change.
    pub mr_refused_by: &'static str,
    /// Merge Requests: the link to its page on the server.
    pub mr_page: &'static str,
    /// Merge Requests: said to who has no account there.
    pub mr_sign: &'static str,
    /// Merge Requests: the row that shows the discussion.
    pub mr_talk: &'static str,
    /// Merge Requests: how many files it changes.
    pub mr_files: &'static str,
    /// Merge Requests: said when the server did not give all the files.
    pub mr_cut: &'static str,
    /// Merge Requests: said when its author wrote nothing.
    pub mr_no_body: &'static str,
    /// Merge Requests: said of a file without lines to show.
    pub mr_no_lines: &'static str,
    /// Merge Requests: said when a file is cut.
    pub mr_long: &'static str,
    /// Merge Requests: a comment on a line that changed since.
    pub mr_outdated: &'static str,
    /// Merge Requests: a talk that is over.
    pub mr_settled: &'static str,
    /// Merge Requests: what pressing a line does.
    pub mr_comment_line: &'static str,
    /// Merge Requests: the button that sends a comment.
    pub mr_send: &'static str,
    /// Merge Requests: the button that opens the answer to the whole proposal.
    pub mr_answer: &'static str,
    /// Merge Requests: the hint of the field of that answer.
    pub mr_say_hint: &'static str,
    /// Merge Requests: the button that says yes.
    pub mr_approve: &'static str,
    /// Merge Requests: the button that says that something must change.
    pub mr_change: &'static str,
    /// Merge Requests: the button that only sends the words.
    pub mr_comment: &'static str,
    /// Merge Requests: the button that begins a merge.
    pub mr_merge: &'static str,
    /// Merge Requests: asked before a merge: its number, and the branch.
    pub mr_merge_ask: &'static str,
    /// Merge Requests: the box that makes one commit of it.
    pub mr_squash: &'static str,
    /// Merge Requests: the button that confirms the merge.
    pub mr_merge_yes: &'static str,
    /// Merge Requests: said once a comment is sent.
    pub mr_said: &'static str,
    /// Merge Requests: said once the opinion is sent.
    pub mr_judged: &'static str,
    /// Merge Requests: said once it is merged: its number, and the branch.
    pub mr_merged_in: &'static str,
    /// Merge Requests: said once a proposal is made: its number, and the server.
    pub mr_made: &'static str,
    /// Merge Requests: the server refuses to give the proposals.
    pub mr_not_read: &'static str,
    /// Merge Requests: the server refuses a comment.
    pub mr_not_said: &'static str,
    /// Merge Requests: the server refuses an opinion.
    pub mr_not_judged: &'static str,
    /// Merge Requests: the server refuses a merge.
    pub mr_not_merged: &'static str,
    /// Merge Requests: the server refuses a new proposal.
    pub mr_not_made: &'static str,
    /// Merge Requests: the button that proposes the branch checked out.
    pub mr_new: &'static str,
    /// Merge Requests: said on the branch proposals go to.
    pub mr_on_base: &'static str,
    /// Merge Requests: the hint of the title of a new one.
    pub mr_new_title: &'static str,
    /// Merge Requests: the hint of its text.
    pub mr_new_body: &'static str,
    /// Merge Requests: the box of one that is not finished.
    pub mr_new_draft: &'static str,
    /// Merge Requests: what is to be done before.
    pub mr_new_note: &'static str,
    /// Merge Requests: the button that makes it.
    pub mr_new_make: &'static str,
    /// Team: its title.
    pub eq_title: &'static str,
    /// Team: what a server is for, in a sentence.
    pub eq_about: &'static str,
    /// Team: that nothing needs it.
    pub eq_about_more: &'static str,
    /// Team: the field of the address of the server.
    pub eq_address: &'static str,
    /// Team: the field of the invitation.
    pub eq_invitation: &'static str,
    /// Team: the field of the name of the person.
    pub eq_your_name: &'static str,
    /// Team: the field of the name of this computer.
    pub eq_this_computer: &'static str,
    /// Team: the button that joins the server.
    pub eq_join: &'static str,
    /// Team: the talk with the server is open.
    pub eq_open: &'static str,
    /// Team: the talk is cut.
    pub eq_cut: &'static str,
    /// Team: what happens meanwhile.
    pub eq_cut_more: &'static str,
    /// Team: the server does not want this computer any more.
    pub eq_over: &'static str,
    /// Team: said above an invitation just made.
    pub eq_given: &'static str,
    /// Team: what to be careful with.
    pub eq_given_more: &'static str,
    /// Team: the title of the part about the project open: its name.
    pub eq_project: &'static str,
    /// Team: the project is shared: the name of the workspace.
    pub eq_shared: &'static str,
    /// Team: the person may only read.
    pub eq_only_read: &'static str,
    /// Team: nobody else is on the project.
    pub eq_nobody: &'static str,
    /// Team: the box that tells the others the file looked at.
    pub eq_show_file: &'static str,
    /// Team: the button that stops sharing.
    pub eq_stop: &'static str,
    /// Team: the project is not shared.
    pub eq_not_shared: &'static str,
    /// Team: what to do first when the person is in no team.
    pub eq_team_first: &'static str,
    /// Team: the button that shares it in a workspace that is there: its name, and that of the team.
    pub eq_share_there: &'static str,
    /// Team: the button that shares it in a new workspace: the name of the team.
    pub eq_share_new: &'static str,
    /// Team: the title of the part about the teams.
    pub eq_teams: &'static str,
    /// Team: the person is in no team.
    pub eq_no_team: &'static str,
    /// Team: the role of who decides who is there.
    pub eq_owner: &'static str,
    /// Team: the role of who reads and writes.
    pub eq_member: &'static str,
    /// Team: the role of who only reads.
    pub eq_guest: &'static str,
    /// Team: the button that invites a member.
    pub eq_invite_member: &'static str,
    /// Team: the button that invites a guest.
    pub eq_invite_guest: &'static str,
    /// Team: the hint of the name of a new team.
    pub eq_team_name: &'static str,
    /// Team: the button that makes a team.
    pub eq_make_team: &'static str,
    /// Team: the button that takes someone out of a team.
    pub eq_take_out: &'static str,
    /// Team: the same, once more.
    pub eq_take_out_sure: &'static str,
    /// Team: the button that leaves a team.
    pub eq_leave_team: &'static str,
    /// Team: the same, once more.
    pub eq_leave_team_sure: &'static str,
    /// Team: the title of the part about the computers of the person.
    pub eq_computers: &'static str,
    /// Team: the computer the person is at.
    pub eq_this_one: &'static str,
    /// Team: the button that takes a computer out.
    pub eq_forget: &'static str,
    /// Team: the same, once more.
    pub eq_forget_sure: &'static str,
    /// Team: the button that invites another computer of the person.
    pub eq_add_computer: &'static str,
    /// Team: the button that gives the way to the console.
    pub eq_console: &'static str,
    /// Team: said above the address of the console and its code.
    pub eq_console_how: &'static str,
    /// Team: how long the code and the page last.
    pub eq_console_more: &'static str,
    /// Team: what a worker is, in the list of the people.
    pub eq_worker: &'static str,
    /// Team: the button that invites a worker.
    pub eq_invite_worker: &'static str,
    /// Team: above the command that makes a worker.
    pub eq_given_worker: &'static str,
    /// Team: under that command.
    pub eq_given_worker_more: &'static str,
    /// Team: the title of what the workers do.
    pub jo_title: &'static str,
    /// Team: the team has no worker.
    pub jo_no_worker: &'static str,
    /// Team: the project has no workflow; {} is the file.
    pub jo_no_file: &'static str,
    /// Team: the project has no Git address others reach.
    pub jo_no_address: &'static str,
    /// Team: the server was not told the Git address.
    pub jo_address_unknown: &'static str,
    /// Team: the server knows another Git address, {}.
    pub jo_address_other: &'static str,
    /// Team: the button that tells the Git address, {}.
    pub jo_address_tell: &'static str,
    /// Team: the file of the workflows has faults; {} is the file.
    pub jo_faulty: &'static str,
    /// Team: the button that gives a workflow to the workers.
    pub jo_run: &'static str,
    /// Team: what it does.
    pub jo_run_why: &'static str,
    /// Team: some changes are in no commit.
    pub jo_unsaved: &'static str,
    /// Team: the commit is not on the server of Git.
    pub jo_unpushed: &'static str,
    /// Team: a job that waits.
    pub jo_waits: &'static str,
    /// Team: a job that runs.
    pub jo_runs: &'static str,
    /// Team: a job that passed.
    pub jo_done: &'static str,
    /// Team: a job that failed.
    pub jo_failed: &'static str,
    /// Team: a job that was stopped.
    pub jo_stopped: &'static str,
    /// Team: the button that shows what a job wrote.
    pub jo_open: &'static str,
    /// Team: the button that hides it.
    pub jo_close: &'static str,
    /// Team: its worker is gone.
    pub jo_gone: &'static str,
    /// Team: nobody took it.
    pub jo_nobody: &'static str,
    /// Team: the worker is not for this project.
    pub jo_stranger: &'static str,
    /// Team: something is wrong on the worker.
    pub jo_settings: &'static str,
    /// Team: Git could not bring the project.
    pub jo_unreached: &'static str,
    /// Team: no such workflow there.
    pub jo_no_workflow: &'static str,
    /// Team: a deployment is not for a worker.
    pub jo_delivers: &'static str,
    /// Team: what it made did not go.
    pub jo_unsent: &'static str,
    /// Team: something else.
    pub jo_other: &'static str,
    /// Team: the box that lets the console of the person show what goes on here.
    pub eq_show_work: &'static str,
    /// Team: what it means.
    pub eq_show_work_why: &'static str,
    /// Your work, from the console: a command was allowed; {} is it.
    pub af_allowed: &'static str,
    /// Your work, from the console: something was refused; {} is it.
    pub af_refused: &'static str,
    /// Your work, from the console: something was stopped.
    pub af_stopped: &'static str,
    /// Your work, for the console: an external agent that never asks.
    pub af_never_asks: &'static str,
    /// Team: the title of the files the project made.
    pub eq_files: &'static str,
    /// Team: no file was sent yet.
    pub eq_no_files: &'static str,
    /// Team: said above the files that are only on this computer.
    pub eq_here_only: &'static str,
    /// Team: the button that sends files to the team.
    pub eq_send: &'static str,
    /// Team: what sending them does.
    pub eq_send_why: &'static str,
    /// Team: the button that takes the files of the team.
    pub eq_take: &'static str,
    /// Team: what taking them does.
    pub eq_take_why: &'static str,
    /// Team: the files are on this computer too.
    pub eq_have: &'static str,
    /// Team: the button that takes files away from the server.
    pub eq_drop: &'static str,
    /// Team: asked before files are taken away from the server.
    pub eq_drop_sure: &'static str,
    /// Team: the files were sent.
    pub eq_sent: &'static str,
    /// Team: the files of the team came.
    pub eq_taken: &'static str,
    /// Team: what came is not what it says.
    pub eq_file_odd: &'static str,
    /// Team: no room left on the server; {} is its name.
    pub eq_full: &'static str,
    /// Team: the button that leaves the server.
    pub eq_leave: &'static str,
    /// Team: the same, once more.
    pub eq_leave_sure: &'static str,
    /// Team: the server does not answer: its name.
    pub eq_unreachable: &'static str,
    /// Team: something else answers there: its name.
    pub eq_not_one: &'static str,
    /// Team: the address cannot be read.
    pub eq_bad_address: &'static str,
    /// Team: the address is in clear.
    pub eq_in_clear: &'static str,
    /// Team: another server answers at the address: its name.
    pub eq_another: &'static str,
    /// Team: the key of this computer cannot be read.
    pub eq_no_key: &'static str,
    /// Team: the invitation is not good.
    pub eq_bad_invitation: &'static str,
    /// Team: the server does not know this computer any more: its name.
    pub eq_out: &'static str,
    /// Team: what was asked for is not there.
    pub eq_missing: &'static str,
    /// Team: the person may not do this.
    pub eq_forbidden: &'static str,
    /// Team: a team would have no owner left.
    pub eq_last: &'static str,
    /// Team: too many questions were asked: the name of the server.
    pub eq_busy: &'static str,
    /// Team: a name cannot be taken.
    pub eq_unreadable: &'static str,
    /// Team: something is wrong in the server: its name.
    pub eq_broken: &'static str,
    /// Team: the place could not be written on this computer: why.
    pub eq_not_kept: &'static str,
    /// Team: the notes could not be put together: why.
    pub eq_notes_kept: &'static str,
    /// Team: the project is not shared with the person any more.
    pub eq_closed: &'static str,
    /// Team: the status bar: how many others are on the project.
    pub eq_here: &'static str,
    /// Project Memory: its title.
    pub pm_title: &'static str,
    /// Project Memory: how many entries, and where they are kept.
    pub pm_summary: &'static str,
    /// Project Memory: the button that writes a new entry.
    pub pm_new: &'static str,
    /// Project Memory: the filter that shows every entry.
    pub pm_all: &'static str,
    /// Project Memory: an entry that is a note.
    pub pm_note: &'static str,
    /// Project Memory: an entry that is a decision.
    pub pm_decision: &'static str,
    /// Project Memory: an entry that is a warning.
    pub pm_warning: &'static str,
    /// Project Memory: the search field.
    pub pm_search: &'static str,
    /// Project Memory: the hint of the title of an entry.
    pub pm_title_hint: &'static str,
    /// Project Memory: how many entries and replies the others wrote since the person read it.
    pub pm_news: &'static str,
    /// Project Memory: the mark of what was not read yet.
    pub pm_new_one: &'static str,
    /// Project Memory: said once the notes of two branches were put together.
    pub pm_joined: &'static str,
    /// Project Memory: the filter that shows what is settled.
    pub pm_settled: &'static str,
    /// Project Memory: who settled an entry, and when.
    pub pm_settled_by: &'static str,
    /// Project Memory: something to do.
    pub pm_task: &'static str,
    /// Project Memory: the field of who does it.
    pub pm_task_who: &'static str,
    /// Project Memory: the list of the people who may do it.
    pub pm_task_choose: &'static str,
    /// Project Memory: the button that says that it is done.
    pub pm_task_done: &'static str,
    /// Project Memory: who did it, and when.
    pub pm_task_done_by: &'static str,
    /// Project Memory: the button that shows what became of the notes.
    pub pm_past: &'static str,
    /// Project Memory: what it shows.
    pub pm_past_help: &'static str,
    /// Project Memory: the button that shows what became of one note.
    pub pm_past_of: &'static str,
    /// Project Memory: the button that goes back to all the notes.
    pub pm_past_all: &'static str,
    /// Project Memory: a note was written.
    pub pm_past_written: &'static str,
    /// Project Memory: a note was changed.
    pub pm_past_changed: &'static str,
    /// Project Memory: someone answered.
    pub pm_past_answered: &'static str,
    /// Project Memory: a note was settled.
    pub pm_past_settled: &'static str,
    /// Project Memory: something to do was done.
    pub pm_past_done: &'static str,
    /// Project Memory: a note was opened again.
    pub pm_past_reopened: &'static str,
    /// Project Memory: a note was taken out.
    pub pm_past_out: &'static str,
    /// Project Memory: what a note said before; {} is that.
    pub pm_past_before: &'static str,
    /// Project Memory: older commits are not read.
    pub pm_past_more: &'static str,
    /// Project Memory: nothing is in a commit.
    pub pm_past_empty: &'static str,
    /// Project Memory: the commits are being read.
    pub pm_past_reading: &'static str,
    /// Project Memory: the commits cannot be read; {} is why.
    pub pm_past_failed: &'static str,
    /// Project Memory: the button that answers an entry.
    pub pm_reply: &'static str,
    /// Project Memory: the hint of the field of a reply.
    pub pm_reply_hint: &'static str,
    /// Project Memory: the button that keeps the reply typed.
    pub pm_send_reply: &'static str,
    /// Project Memory: the button that settles an entry.
    pub pm_settle: &'static str,
    /// Project Memory: what settling an entry does.
    pub pm_settle_help: &'static str,
    /// Project Memory: the button that opens a settled entry again.
    pub pm_reopen: &'static str,
    /// Project Memory: what opening an entry again does.
    pub pm_reopen_help: &'static str,
    /// Project Memory: what stands for the author of the words the other branch had for an entry.
    pub pm_other_words: &'static str,
    /// Project Memory: the hint of the text of an entry.
    pub pm_body_hint: &'static str,
    /// Project Memory: the line an entry is pinned to.
    pub pm_pinned: &'static str,
    /// Project Memory: the button that takes the pin of an entry away.
    pub pm_unpin: &'static str,
    /// Project Memory: an entry about the whole project.
    pub pm_whole: &'static str,
    /// Project Memory: the line of an entry is no longer in its file.
    pub pm_lost: &'static str,
    /// Project Memory: what to do when the line of an entry is lost.
    pub pm_lost_help: &'static str,
    /// Project Memory: the button that edits an entry.
    pub pm_edit: &'static str,
    /// Project Memory: the button that deletes an entry.
    pub pm_delete: &'static str,
    /// Project Memory: the button that confirms the deletion.
    pub pm_delete_sure: &'static str,
    /// Project Memory: when it has no entry yet.
    pub pm_empty: &'static str,
    /// Project Memory: when no entry matches the search.
    pub pm_no_match: &'static str,
    /// Project Memory: the file cannot be read; its path and why.
    pub pm_unreadable: &'static str,
    /// Project Memory: the file cannot be written; why.
    pub pm_saved_error: &'static str,
    /// Project Memory: the tip of a pin at the end of a line.
    pub pm_open_hint: &'static str,
    /// The guide: Project Memory.
    pub gi_memory: &'static str,
    /// Visual Pipeline: its title.
    pub vp_title: &'static str,
    /// Visual Pipeline: how many workflows and jobs.
    pub vp_summary: &'static str,
    /// Visual Pipeline: how many jobs, with a single workflow.
    pub vp_jobs: &'static str,
    /// Visual Pipeline: the last run: its number, its branch, when.
    pub vp_run: &'static str,
    /// Visual Pipeline: the link to the run on GitHub.
    pub vp_run_open: &'static str,
    /// Visual Pipeline: while the last run is read.
    pub vp_run_loading: &'static str,
    /// Visual Pipeline: the workflow never ran on the branch.
    pub vp_run_never: &'static str,
    /// Visual Pipeline: the runs of the chosen job in the last run.
    pub vp_runs: &'static str,
    /// Visual Pipeline: the link to the log of a job.
    pub vp_log: &'static str,
    /// Visual Pipeline: a job that passed.
    pub vp_success: &'static str,
    /// Visual Pipeline: a job that failed.
    pub vp_failure: &'static str,
    /// Visual Pipeline: a job that runs.
    pub vp_running: &'static str,
    /// Visual Pipeline: a job waiting for a runner.
    pub vp_queued: &'static str,
    /// Visual Pipeline: a job cancelled.
    pub vp_cancelled: &'static str,
    /// Visual Pipeline: a job skipped.
    pub vp_skipped: &'static str,
    /// Visual Pipeline: a job that ended without saying how.
    pub vp_neutral: &'static str,
    /// Visual Pipeline: no CI found.
    pub vp_none: &'static str,
    /// Visual Pipeline: a file without any job.
    pub vp_no_job: &'static str,
    /// Visual Pipeline: a file cannot be read; why.
    pub vp_error: &'static str,
    /// Visual Pipeline: what starts a workflow.
    pub vp_on: &'static str,
    /// Visual Pipeline: where a job runs.
    pub vp_runs_on: &'static str,
    /// Visual Pipeline: how many times a matrix runs a job.
    pub vp_matrix: &'static str,
    /// Visual Pipeline: a matrix computed while the workflow runs.
    pub vp_matrix_dynamic: &'static str,
    /// Visual Pipeline: when a job runs.
    pub vp_condition: &'static str,
    /// Visual Pipeline: the jobs a job waits for.
    pub vp_needs: &'static str,
    /// Visual Pipeline: the workflow a job calls.
    pub vp_calls: &'static str,
    /// Visual Pipeline: the steps of a job.
    pub vp_steps: &'static str,
    /// Visual Pipeline: how many steps a job has.
    pub vp_steps_count: &'static str,
    /// Visual Pipeline: a job of one step.
    pub vp_step_one: &'static str,
    /// Visual Pipeline: opens a job in its file.
    pub vp_open: &'static str,
    /// Visual Pipeline: when no job is chosen.
    pub vp_pick: &'static str,
    /// Visual Pipeline: the stage of a job of GitLab.
    pub vp_stage: &'static str,
    /// How a run is named beside its job; `{}` is its number.
    pub vp_run_short: &'static str,
    /// The hint of the list of the runs.
    pub vp_run_pick: &'static str,
    /// No run at all, on any branch.
    pub vp_run_never_any: &'static str,
    /// The box that shows the runs of every branch.
    pub vp_every: &'static str,
    /// The server shows it to an account only; `{}` is its name.
    pub vp_sign_in: &'static str,
    /// The account does not see the project; `{}` is the server.
    pub vp_f_not_shown: &'static str,
    /// The button that connects an account.
    pub vp_connect: &'static str,
    /// The software of the server is not known; `{}` is its name.
    pub vp_unknown_site: &'static str,
    /// Before the jobs of the run that the file does not have.
    pub vp_others: &'static str,
    /// The button that runs the failed jobs again.
    pub vp_again_failed: &'static str,
    /// The button that runs the whole again.
    pub vp_again_all: &'static str,
    /// The question before: the number of the run, the server.
    pub vp_again_ask_failed: &'static str,
    /// The same, for all the jobs.
    pub vp_again_ask_all: &'static str,
    /// The answer that does it.
    pub vp_again_yes: &'static str,
    /// It was asked: the server, the number of the run.
    pub vp_again_done: &'static str,
    /// Leaves the log for the graph.
    pub vp_log_back: &'static str,
    /// The log is being read.
    pub vp_log_loading: &'static str,
    /// The log has nothing in it.
    pub vp_log_empty: &'static str,
    /// Which error is shown, of how many.
    pub vp_log_error: &'static str,
    /// Goes to the next error.
    pub vp_log_next: &'static str,
    /// Opens the log in a document.
    pub vp_log_editor: &'static str,
    /// Copies the log.
    pub vp_log_copy: &'static str,
    /// The beginning of the log was left out.
    pub vp_log_cut: &'static str,
    /// Before the places of the project the log speaks of.
    pub vp_log_places: &'static str,
    /// The server has no log of this job.
    pub vp_f_no_log: &'static str,
    /// The server refuses to run it again; `{}` is its name.
    pub vp_f_not_now: &'static str,
    /// The title of Regex Lab.
    pub rx_title: &'static str,
    /// The placeholder of the field of the pattern.
    pub rx_pattern: &'static str,
    /// Above the text the pattern is tried on.
    pub rx_text: &'static str,
    /// The placeholder of the text to try.
    pub rx_text_hint: &'static str,
    /// The placeholder of the replacement.
    pub rx_replace: &'static str,
    /// Above the text once replaced.
    pub rx_result: &'static str,
    /// How many matches.
    pub rx_matches: &'static str,
    /// One match.
    pub rx_match_one: &'static str,
    /// No match.
    pub rx_none: &'static str,
    /// Only the first matches are listed.
    pub rx_cut: &'static str,
    /// The tab of the matches.
    pub rx_tab_matches: &'static str,
    /// The tab of the explanation.
    pub rx_tab_explain: &'static str,
    /// The tab of the code.
    pub rx_tab_code: &'static str,
    /// A group, by number.
    pub rx_group: &'static str,
    /// A group that took no part in a match.
    pub rx_unmatched: &'static str,
    /// Where a match is.
    pub rx_at: &'static str,
    /// The flag i.
    pub rx_flag_i: &'static str,
    /// The flag m.
    pub rx_flag_m: &'static str,
    /// The flag s.
    pub rx_flag_s: &'static str,
    /// The flag x.
    pub rx_flag_x: &'static str,
    /// Copies the code.
    pub rx_copy: &'static str,
    /// JavaScript cannot say this part of the pattern.
    pub rx_no_js: &'static str,
    /// Puts the pattern in the search bar of the file.
    pub rx_use_find: &'static str,
    /// What syntax it is.
    pub rx_syntax: &'static str,
    /// Nothing typed yet.
    pub rx_empty: &'static str,
    /// A text as it is.
    pub rx_w_text: &'static str,
    /// A dot.
    pub rx_w_any: &'static str,
    /// A dot with s.
    pub rx_w_any_all: &'static str,
    /// ^ with m.
    pub rx_w_start_line: &'static str,
    /// ^.
    pub rx_w_start_text: &'static str,
    /// $ with m.
    pub rx_w_end_line: &'static str,
    /// $.
    pub rx_w_end_text: &'static str,
    /// \b.
    pub rx_w_word_edge: &'static str,
    /// \B.
    pub rx_w_not_word_edge: &'static str,
    /// \d.
    pub rx_w_digit: &'static str,
    /// \D.
    pub rx_w_not_digit: &'static str,
    /// \s.
    pub rx_w_space: &'static str,
    /// \S.
    pub rx_w_not_space: &'static str,
    /// \w.
    pub rx_w_word: &'static str,
    /// \W.
    pub rx_w_not_word: &'static str,
    /// \p{…}.
    pub rx_w_unicode: &'static str,
    /// \P{…}.
    pub rx_w_not_unicode: &'static str,
    /// […].
    pub rx_w_one_of: &'static str,
    /// [^…].
    pub rx_w_none_of: &'static str,
    /// ?.
    pub rx_w_optional: &'static str,
    /// *.
    pub rx_w_any_times: &'static str,
    /// +.
    pub rx_w_one_or_more: &'static str,
    /// {n}.
    pub rx_w_exactly: &'static str,
    /// {n,}.
    pub rx_w_at_least: &'static str,
    /// {n,m}.
    pub rx_w_between: &'static str,
    /// A lazy repetition.
    pub rx_w_lazy: &'static str,
    /// A capture group.
    pub rx_w_capture: &'static str,
    /// A named capture group.
    pub rx_w_named: &'static str,
    /// A group without capture.
    pub rx_w_group: &'static str,
    /// Alternatives.
    pub rx_w_either: &'static str,
    /// Flags set inline.
    pub rx_w_flags: &'static str,
    /// An empty pattern.
    pub rx_w_empty: &'static str,
    /// The tab of the HTTP client in the bottom panel.
    pub hc_title: &'static str,
    /// The pill at the end of a request line.
    pub hc_send: &'static str,
    /// Nothing sent yet.
    pub hc_empty: &'static str,
    /// While the response is awaited.
    pub hc_sending: &'static str,
    /// A duration.
    pub hc_ms: &'static str,
    /// The request could not be sent.
    pub hc_failed: &'static str,
    /// No request where the caret is.
    pub hc_no_request: &'static str,
    /// A variable that has no value.
    pub hc_unknown: &'static str,
    /// A named request sent first.
    pub hc_needs: &'static str,
    /// The tab of the body.
    pub hc_body: &'static str,
    /// The tab of the headers.
    pub hc_headers: &'static str,
    /// The tab of the request sent.
    pub hc_request: &'static str,
    /// The list of the requests sent.
    pub hc_history: &'static str,
    /// The environment of the variables.
    pub hc_env: &'static str,
    /// No environment.
    pub hc_no_env: &'static str,
    /// Sends the request again.
    pub hc_resend: &'static str,
    /// Copies the request as a command of curl.
    pub hc_copy_curl: &'static str,
    /// Copies the body.
    pub hc_copy_body: &'static str,
    /// Opens the body in a tab.
    pub hc_open: &'static str,
    /// The body was cut.
    pub hc_cut: &'static str,
    /// A body that is not text.
    pub hc_binary: &'static str,
    /// A request reads variables of the system: which, and where it goes.
    pub hc_system_ask: &'static str,
    /// Sends it with them.
    pub hc_system_send: &'static str,
    /// Before a request sends a private file: which, where.
    pub hc_private_ask: &'static str,
    /// Before a request sends a file that is out of the project: which, where.
    pub hc_outside_ask: &'static str,
    /// Sends it with that file.
    pub hc_file_send: &'static str,
    /// The title of Code Tours.
    pub ct_title: &'static str,
    /// How many tours.
    pub ct_summary: &'static str,
    /// One tour.
    pub ct_summary_one: &'static str,
    /// The placeholder of the title of a new tour.
    pub ct_new_hint: &'static str,
    /// Creates a tour.
    pub ct_new: &'static str,
    /// No tour yet.
    pub ct_empty: &'static str,
    /// How many steps.
    pub ct_steps: &'static str,
    /// One step.
    pub ct_step_one: &'static str,
    /// The tour to take first.
    pub ct_primary: &'static str,
    /// The tour steps are added to.
    pub ct_recording: &'static str,
    /// A tour that cannot be read.
    pub ct_unreadable: &'static str,
    /// Takes a tour.
    pub ct_start: &'static str,
    /// Adds steps to a tour.
    pub ct_record: &'static str,
    /// What recording does.
    pub ct_record_hint: &'static str,
    /// The title of the form of a step.
    pub ct_step_title: &'static str,
    /// The placeholder of the title of a step.
    pub ct_title_hint: &'static str,
    /// The placeholder of the description of a step.
    pub ct_description_hint: &'static str,
    /// Saves the step.
    pub ct_save: &'static str,
    /// Removes the step.
    pub ct_delete_step: &'static str,
    /// The description is Markdown.
    pub ct_markdown: &'static str,
    /// Where the tour is.
    pub ct_progress: &'static str,
    /// Leaves the tour.
    pub ct_end: &'static str,
    /// The step before.
    pub ct_previous: &'static str,
    /// The step after.
    pub ct_next: &'static str,
    /// Ends the tour at its last step.
    pub ct_finish: &'static str,
    /// Changes the step.
    pub ct_edit: &'static str,
    /// What is recorded.
    pub ct_recording_tour: &'static str,
    /// Adds the caret as a step.
    pub ct_add_here: &'static str,
    /// Stops recording.
    pub ct_stop: &'static str,
    /// Title of the Performance Observatory window.
    pub po_title: &'static str,
    /// Hint of the command field.
    pub po_hint: &'static str,
    /// Button that runs the command under watch.
    pub po_observe: &'static str,
    /// Button that stops the command.
    pub po_stop: &'static str,
    /// Subtitle while running: elapsed time, then the command.
    pub po_running: &'static str,
    /// When no folder is open.
    pub po_no_folder: &'static str,
    /// Why no command runs in the folder of the project, on Windows: the
    /// folder.
    pub shell_no_folder: &'static str,
    /// The command could not be started: the reason.
    pub po_error: &'static str,
    /// How many cores the machine has.
    pub po_cores: &'static str,
    /// Label before the tasks of the project.
    pub po_tasks: &'static str,
    /// What the observatory does, before the first run.
    pub po_intro: &'static str,
    /// Tooltip of a change figure.
    pub po_vs_previous: &'static str,
    /// Tile: how long the run took.
    pub po_wall: &'static str,
    /// Tile: the most processor taken.
    pub po_cpu_peak: &'static str,
    /// Tile: processor on average.
    pub po_cpu_average: &'static str,
    /// Tile: processor time of all processes.
    pub po_cpu_time: &'static str,
    /// Tile: the most memory held.
    pub po_memory_peak: &'static str,
    /// Tile: bytes read and written.
    pub po_disk: &'static str,
    /// Tile: processor now.
    pub po_cpu_now: &'static str,
    /// Tile: memory now.
    pub po_memory_now: &'static str,
    /// Tile: processes running now.
    pub po_processes: &'static str,
    /// Title of the processor chart.
    pub po_cpu_chart: &'static str,
    /// Title of the memory chart.
    pub po_memory_chart: &'static str,
    /// In an empty chart.
    pub po_waiting: &'static str,
    /// In the chart of a run that ended before it could be drawn.
    pub po_too_short: &'static str,
    /// Tooltip of a figure of a run that ended before it was measured.
    pub po_not_measured: &'static str,
    /// Tooltip of a chart: time, value, processes.
    pub po_at: &'static str,
    /// Title of the table of the heaviest processes.
    pub po_heaviest: &'static str,
    /// Before the run ends.
    pub po_heaviest_after: &'static str,
    /// Processes started in all, and at most at once.
    pub po_started: &'static str,
    /// Tooltip: share of the processor time.
    pub po_share: &'static str,
    /// Tooltip: when a process ran.
    pub po_when: &'static str,
    /// Title of the output.
    pub po_output: &'static str,
    /// When the command wrote nothing.
    pub po_no_output: &'static str,
    /// Label before the runs of the session.
    pub po_runs: &'static str,
    /// The run went well.
    pub po_ok: &'static str,
    /// The run was stopped.
    pub po_stopped: &'static str,
    /// Performance Observatory: samply did not catch the program as it started.
    pub po_not_caught: &'static str,
    /// The run failed: its exit code.
    pub po_failed: &'static str,
    /// A run of several: its number, how many there are, how long it lasts,
    /// the command.
    pub po_series: &'static str,
    /// The button that runs the command several times: how many.
    pub po_measure: &'static str,
    /// What it is for: how many.
    pub po_measure_help: &'static str,
    /// What one run took.
    pub po_this_run: &'static str,
    /// What the runs took from one state of the code to the next.
    pub po_over_time: &'static str,
    /// A state of the code takes more time than another: the state, by how
    /// many hundredths, the other one, the time, the time of the other.
    pub po_slower: &'static str,
    /// It takes less time.
    pub po_faster: &'static str,
    /// It takes more memory.
    pub po_heavier: &'static str,
    /// It takes less memory.
    pub po_lighter: &'static str,
    /// Two states take the same time: both.
    pub po_alike: &'static str,
    /// Only one state was measured: which one.
    pub po_alone: &'static str,
    /// A state did not run enough to be compared: which one, how many runs
    /// are missing.
    pub po_too_few: &'static str,
    /// The state of the code cannot be told: nothing is compared.
    pub po_no_state: &'static str,
    /// A commit with changes that no commit holds: the commit.
    pub po_uncommitted: &'static str,
    /// The button that says a slowdown is meant.
    pub po_meant: &'static str,
    /// What it does.
    pub po_meant_help: &'static str,
    /// In the status bar: the command, by how many hundredths it is slower,
    /// since which state.
    pub po_slowed: &'static str,
    /// In the status bar: the command, by how many hundredths it takes more
    /// memory, since which state.
    pub po_grown: &'static str,
    /// The states of the code, above their names.
    pub po_state: &'static str,
    /// How many runs, above their numbers.
    pub po_counted: &'static str,
    /// The time in the middle, above the times.
    pub po_middle: &'static str,
    /// The shortest and the longest time.
    pub po_spread: &'static str,
    /// The tab of what each function costs.
    pub po_by_function: &'static str,
    /// The button that tells which functions cost time.
    pub po_record_time: &'static str,
    /// The button that tells which functions hold memory.
    pub po_record_memory: &'static str,
    /// The functions that cost time, when both were recorded.
    pub po_time_goes: &'static str,
    /// The functions that hold memory, when both were recorded.
    pub po_memory_goes: &'static str,
    /// What the two do: the program that records.
    pub po_record_help: &'static str,
    /// Before anything was recorded.
    pub po_functions_intro: &'static str,
    /// The commands of the project run in its container, but not this one.
    pub po_recorded_here: &'static str,
    /// The program is being built.
    pub po_building: &'static str,
    /// The program runs: what records it.
    pub po_recording: &'static str,
    /// What was recorded is being read.
    pub po_reading: &'static str,
    /// The function that takes the most time: its name, its hundredths, its line.
    pub po_costs_time: &'static str,
    /// The function that holds the most memory: its name, its hundredths, all the
    /// memory, its line.
    pub po_costs_memory: &'static str,
    /// The command recorded, all it costs, the hundredths that come from no code
    /// of the project.
    pub po_costs_of: &'static str,
    /// The functions, above their names.
    pub po_function: &'static str,
    /// What a function costs without those of the project it calls.
    pub po_own: &'static str,
    /// What it costs with those it calls.
    pub po_with: &'static str,
    /// The lines of a function: its name.
    pub po_lines_of: &'static str,
    /// A click on a line.
    pub po_go_to_line: &'static str,
    /// What records is not installed: its name. The command that installs it
    /// comes after.
    pub po_no_recorder: &'static str,
    /// Memory cannot be recorded on this system.
    pub po_memory_not_here: &'static str,
    /// The command of Cargo runs no program.
    pub po_runs_nothing: &'static str,
    /// The command is more than one program.
    pub po_not_one: &'static str,
    /// The program does not build.
    pub po_not_built: &'static str,
    /// Linux refuses: its level. The command that allows it comes after.
    pub po_refused: &'static str,
    /// Nothing of the project was seen.
    pub po_nothing_seen: &'static str,
    /// Something else failed: what.
    pub po_record_failed: &'static str,
    /// In the status bar, a command measured succeeded: the command, how long
    /// it took.
    pub run_done: &'static str,
    /// It failed: the command, its exit code, how long it took.
    pub run_failed: &'static str,
    /// Title of the Build Flow window.
    pub bf_title: &'static str,
    /// When no folder is open.
    pub bf_no_folder: &'static str,
    /// When the project is not built with Cargo.
    pub bf_not_cargo: &'static str,
    /// The report could not be read: why.
    pub bf_unreadable: &'static str,
    /// Cargo could not be started: why.
    pub bf_failed_start: &'static str,
    /// The build was stopped.
    pub bf_stopped: &'static str,
    /// Under a measure: what else ran at the same time.
    pub run_beside: &'static str,
    /// The build failed but wrote its report.
    pub bf_build_failed: &'static str,
    /// No report after the build: the last error.
    pub bf_no_report: &'static str,
    /// While building: crates compiled, elapsed time.
    pub bf_building: &'static str,
    /// Profile chip: debug build.
    pub bf_dev: &'static str,
    /// Profile chip: release build.
    pub bf_release: &'static str,
    /// Profile chip: tests build.
    pub bf_tests: &'static str,
    /// Button that stops the build.
    pub bf_stop: &'static str,
    /// Button that builds and measures.
    pub bf_build: &'static str,
    /// Button that reads the last report.
    pub bf_latest: &'static str,
    /// Hint of the filter field.
    pub bf_filter: &'static str,
    /// Checkbox: only the critical path.
    pub bf_critical_only: &'static str,
    /// What Build Flow does, before the first build.
    pub bf_intro: &'static str,
    /// Tile: total time.
    pub bf_total: &'static str,
    /// Tile: units compiled.
    pub bf_compiled: &'static str,
    /// Note: units up to date.
    pub bf_fresh: &'static str,
    /// Tile: the critical path.
    pub bf_critical: &'static str,
    /// How many crates.
    pub bf_crates: &'static str,
    /// Tile: average parallelism.
    pub bf_parallel: &'static str,
    /// Note: jobs of Cargo.
    pub bf_jobs: &'static str,
    /// Tile: most units at once.
    pub bf_peak: &'static str,
    /// When the filter hides everything.
    pub bf_none_shown: &'static str,
    /// A unit that was not compiled.
    pub bf_up_to_date: &'static str,
    /// When a unit ran: start, end, duration.
    pub bf_tip_time: &'static str,
    /// Frontend and code generation.
    pub bf_tip_split: &'static str,
    /// What a unit waited for.
    pub bf_tip_waited: &'static str,
    /// How many units waited for it.
    pub bf_tip_blocked: &'static str,
    /// Title of the concurrency chart.
    pub bf_concurrency: &'static str,
    /// Tooltip of the concurrency chart.
    pub bf_concurrency_at: &'static str,
    /// The features of a crate.
    pub bf_features: &'static str,
    /// How many units led to the chosen one.
    pub bf_chain: &'static str,
    /// Title of the suggestions.
    pub bf_hints: &'static str,
    /// When nothing was compiled.
    pub bf_all_fresh: &'static str,
    /// When there is nothing to suggest.
    pub bf_no_hint: &'static str,
    /// A heavy crate on the critical path: name, share, units waiting.
    pub bf_hint_split: &'static str,
    /// Code generation dominates the critical path.
    pub bf_hint_codegen: &'static str,
    /// Build scripts take a lot: count, time.
    pub bf_hint_scripts: &'static str,
    /// The jobs were idle: share used, jobs.
    pub bf_hint_idle: &'static str,
    /// Title of the slowest crates.
    pub bf_slowest: &'static str,
    /// Legend: libraries.
    pub bf_legend_lib: &'static str,
    /// Legend: build scripts.
    pub bf_legend_script: &'static str,
    /// Legend: programs and tests.
    pub bf_legend_bin: &'static str,
    /// Legend: critical path.
    pub bf_legend_critical: &'static str,
    /// Checkbox: show the units that were up to date.
    pub bf_show_fresh: &'static str,
    /// How long a unit waited for a free job.
    pub bf_tip_queued: &'static str,
    /// Title of the Build Center window.
    pub bc_title: &'static str,
    /// What Build Center does.
    pub bc_intro: &'static str,
    /// No task builds the project; where to write one.
    pub bc_none: &'static str,
    /// Before the first build.
    pub bc_never: &'static str,
    /// Name of the list of what can be built.
    pub bc_what: &'static str,
    /// Button: build.
    pub bc_build: &'static str,
    /// While it builds: for how long, how many errors.
    pub bc_going: &'static str,
    /// A build failed, with how many errors.
    pub bc_failed: &'static str,
    /// Tile: how the build ended.
    pub bc_result: &'static str,
    /// The build succeeded.
    pub bc_ok: &'static str,
    /// The build failed.
    pub bc_bad: &'static str,
    /// Tile: how long the build took.
    pub bc_took: &'static str,
    /// How long the build before took, and the difference.
    pub bc_before: &'static str,
    /// How long the build before took, about the same.
    pub bc_same: &'static str,
    /// Tile and filter: errors.
    pub bc_errors: &'static str,
    /// Tile and filter: warnings.
    pub bc_warnings: &'static str,
    /// One error.
    pub bc_error: &'static str,
    /// One warning.
    pub bc_warning: &'static str,
    /// How many the build before did not have.
    pub bc_new_ones: &'static str,
    /// Mark of a problem the build before did not have.
    pub bc_new: &'static str,
    /// How many errors of the build before are gone.
    pub bc_gone: &'static str,
    /// How many problems were not kept.
    pub bc_more: &'static str,
    /// Filter: all the problems.
    pub bc_all: &'static str,
    /// No problem to show.
    pub bc_nothing: &'static str,
    /// Above the last lines of a build that said no place.
    pub bc_no_place: &'static str,
    /// Development container: title of the window of the development container.
    pub cn_title: &'static str,
    /// Development container: what it is.
    pub cn_intro: &'static str,
    /// Development container: the project is not whole on this computer.
    pub cn_elsewhere: &'static str,
    /// Development container: the project describes none.
    pub cn_none: &'static str,
    /// Development container: name of the list of descriptions.
    pub cn_which: &'static str,
    /// Development container: opens the description.
    pub cn_open: &'static str,
    /// Development container: where it comes from: the image.
    pub cn_from_image: &'static str,
    /// Development container: where it comes from: a file of the project.
    pub cn_from_file: &'static str,
    /// Development container: where it comes from: the Compose files, and the container of the project.
    pub cn_from_compose: &'static str,
    /// Development container: the other containers that start.
    pub cn_with: &'static str,
    /// Development container: the folder of the project in it.
    pub cn_folder: &'static str,
    /// Development container: above what it asks of the computer.
    pub cn_asks: &'static str,
    /// Development container: it asks nothing.
    pub cn_asks_nothing: &'static str,
    /// Development container: asked: a command here.
    pub cn_runs_here: &'static str,
    /// Development container: asked: all the rights.
    pub cn_all_rights: &'static str,
    /// Development container: asked: a folder.
    pub cn_mount: &'static str,
    /// Development container: asked: a folder that it cannot change.
    pub cn_mount_read: &'static str,
    /// Development container: asked: an option for Docker.
    pub cn_option: &'static str,
    /// Development container: asked: a right of the container.
    pub cn_right: &'static str,
    /// Development container: asked: a variable of the computer.
    pub cn_variable: &'static str,
    /// Development container: asked: a port.
    pub cn_port: &'static str,
    /// Development container: asked: a port that other computers can reach.
    pub cn_port_network: &'static str,
    /// Development container: above what runs in it.
    pub cn_inside: &'static str,
    /// Development container: above what VYRON does not do.
    pub cn_left_out: &'static str,
    /// Development container: what the image asks for by itself.
    pub cn_image_asks: &'static str,
    /// Development container: button.
    pub cn_start: &'static str,
    /// Development container: button: it runs already.
    pub cn_join: &'static str,
    /// Development container: button.
    pub cn_anew: &'static str,
    /// Development container: what it does.
    pub cn_anew_hint: &'static str,
    /// Development container: button.
    pub cn_stop: &'static str,
    /// Development container: button.
    pub cn_remove: &'static str,
    /// Development container: what it does.
    pub cn_remove_hint: &'static str,
    /// Development container: the same button, once more.
    pub cn_sure: &'static str,
    /// Development container: button.
    pub cn_terminal: &'static str,
    /// Development container: docker is asked.
    pub cn_looking: &'static str,
    /// Development container: state: not made.
    pub cn_absent: &'static str,
    /// Development container: state: stopped.
    pub cn_stopped: &'static str,
    /// Development container: state: runs, not joined.
    pub cn_running: &'static str,
    /// Development container: state: runs, joined.
    pub cn_joined: &'static str,
    /// Development container: what runs in it.
    pub cn_used_by: &'static str,
    /// Development container: the description is no longer the same.
    pub cn_changed: &'static str,
    /// Development container: docker is not there.
    pub cn_no_docker: &'static str,
    /// Development container: docker does not answer.
    pub cn_silent: &'static str,
    /// Development container: going on: the command here.
    pub cn_p_here: &'static str,
    /// Development container: going on: the Compose files are read.
    pub cn_p_reading: &'static str,
    /// Development container: going on: the image comes.
    pub cn_p_getting: &'static str,
    /// Development container: going on: the image is made.
    pub cn_p_building: &'static str,
    /// Development container: going on: the tools it adds come.
    pub cn_p_fetching: &'static str,
    /// Development container: going on: its tools are put in the image.
    pub cn_p_adding: &'static str,
    /// Development container: above the tools it adds to the image.
    pub cn_tools: &'static str,
    /// Development container: its tools ask more of the computer than was shown.
    pub cn_tools_ask: &'static str,
    /// Development container: its Compose files ask more of the computer than was shown.
    pub cn_compose_asks: &'static str,
    /// Development container: what its Compose files ask is not known yet.
    pub cn_compose_unread: &'static str,
    /// Development container: Docker has no Compose.
    pub cn_no_compose: &'static str,
    /// Development container: the Compose files have no container of this name.
    pub cn_no_service: &'static str,
    /// Development container: this container does not see the files of the project.
    pub cn_no_project: &'static str,
    /// Development container: this tool cannot be added, and why.
    pub cn_tool_failed: &'static str,
    /// Development container, why a tool is not added: its name is not one VYRON follows.
    pub cn_t_name: &'static str,
    /// Development container, why a tool is not added: an account is needed.
    pub cn_t_account: &'static str,
    /// Development container, why a tool is not added: what was answered.
    pub cn_t_answer: &'static str,
    /// Development container, why a tool is not added: what is wrong in it.
    pub cn_t_broken: &'static str,
    /// Development container, why a tool is not added: it is another one.
    pub cn_t_changed: &'static str,
    /// Development container, why a tool is not added: tools wait for each other.
    pub cn_t_loop: &'static str,
    /// Development container: going on: it starts.
    pub cn_p_starting: &'static str,
    /// Development container: going on: a command in it.
    pub cn_p_inside: &'static str,
    /// Development container: it failed: at which moment, and the code.
    pub cn_failed: &'static str,
    /// Development container: it is ready.
    pub cn_ready: &'static str,
    /// Development container: the description cannot be read.
    pub cn_w_unreadable: &'static str,
    /// Development container: it is not JSON.
    pub cn_w_json: &'static str,
    /// Development container: it names no image.
    pub cn_w_no_image: &'static str,
    /// Development container: a value has another shape.
    pub cn_w_shape: &'static str,
    /// Development container: in the status bar: the project describes one, not started.
    pub cn_chip: &'static str,
    /// Development container: over the same word, where commands are measured.
    pub cn_measured: &'static str,
    /// Development container: over the tab of a terminal in it.
    pub cn_tab: &'static str,
    /// Title of the Parallel Workspaces window.
    pub pw_title: &'static str,
    /// Subtitle: one workspace.
    pub pw_one: &'static str,
    /// Subtitle: workspaces.
    pub pw_count: &'static str,
    /// Button: read again.
    pub pw_refresh: &'static str,
    /// When no folder is open.
    pub pw_no_folder: &'static str,
    /// When the folder is not a Git repository.
    pub pw_no_repo: &'static str,
    /// What the window is for.
    pub pw_intro: &'static str,
    /// Message after switching: its name.
    pub pw_switched: &'static str,
    /// An invalid branch name.
    pub pw_bad_branch: &'static str,
    /// Message: branch and folder of a new workspace.
    pub pw_created: &'static str,
    /// Message: a workspace removed.
    pub pw_removed: &'static str,
    pub pw_creating: &'static str,
    pub pw_removing: &'static str,
    /// Changes not saved before switching.
    pub pw_unsaved: &'static str,
    /// Button: cancel.
    pub pw_cancel: &'static str,
    /// Button: save and switch.
    pub pw_save_switch: &'static str,
    /// Asks before removing: its folder.
    pub pw_remove_ask: &'static str,
    /// Asks before removing one with changes.
    pub pw_remove_changed: &'static str,
    /// Button: remove.
    pub pw_remove: &'static str,
    /// Title of the form.
    pub pw_new: &'static str,
    /// Hint of the branch field.
    pub pw_branch_hint: &'static str,
    /// Before the base branch.
    pub pw_from: &'static str,
    /// Tooltip of the base branch.
    pub pw_base: &'static str,
    /// Checkbox: open it once made.
    pub pw_open_new: &'static str,
    /// Button: create.
    pub pw_create: &'static str,
    /// The branch already has a workspace.
    pub pw_note_open: &'static str,
    /// An existing branch: where it goes.
    pub pw_note_existing: &'static str,
    /// A new branch: where it goes.
    pub pw_note_new: &'static str,
    /// Chip: the workspace open.
    pub pw_current: &'static str,
    /// Chip: the main worktree.
    pub pw_main: &'static str,
    /// Chip: no branch.
    pub pw_detached: &'static str,
    /// Chip: locked.
    pub pw_locked: &'static str,
    /// Button: open a workspace.
    pub pw_open: &'static str,
    /// Its folder is gone: why.
    pub pw_gone: &'static str,
    /// While reading its state.
    pub pw_reading: &'static str,
    /// Nothing changed.
    pub pw_clean: &'static str,
    /// Files changed.
    pub pw_changed: &'static str,
    /// Commits ahead and behind.
    pub pw_ahead_behind: &'static str,
    /// Knowledge Map: its title.
    pub km_title: &'static str,
    /// Knowledge Map: subtitle: people, files.
    pub km_summary: &'static str,
    /// Knowledge Map: what it shows.
    pub km_intro: &'static str,
    /// Knowledge Map: the project is not in Git.
    pub km_no_git: &'static str,
    /// Knowledge Map: tile: the bus factor.
    pub km_bus: &'static str,
    /// Knowledge Map: what the bus factor is.
    pub km_bus_help: &'static str,
    /// Knowledge Map: who would leave first: names.
    pub km_bus_who: &'static str,
    /// Knowledge Map: tile: people still around, out of all.
    pub km_active: &'static str,
    /// Knowledge Map: who counts as still around.
    pub km_active_help: &'static str,
    /// Knowledge Map: tile and heading: the files one person alone knows.
    pub km_islands: &'static str,
    /// Knowledge Map: what to do with them.
    pub km_islands_help: &'static str,
    /// Knowledge Map: tile and heading: the files nobody still around knows.
    pub km_gone: &'static str,
    /// Knowledge Map: why they are lost.
    pub km_gone_help: &'static str,
    /// Knowledge Map: no file rests on one person.
    pub km_none_islands: &'static str,
    /// Knowledge Map: no knowledge lost.
    pub km_none_gone: &'static str,
    /// Knowledge Map: heading: the people.
    pub km_people: &'static str,
    /// Knowledge Map: how to see what one person knows.
    pub km_pick: &'static str,
    /// Knowledge Map: a person: share of the project, files they know best, commits, last commit.
    pub km_person_tip: &'static str,
    /// Knowledge Map: chip: a person who has not committed for six months.
    pub km_left: &'static str,
    /// Knowledge Map: heading: who knows the file in the editor.
    pub km_this_file: &'static str,
    /// Knowledge Map: Git never saw the file.
    pub km_unknown: &'static str,
    /// Knowledge Map: a file: its lines, when it last changed.
    pub km_file_tip: &'static str,
    /// Knowledge Map: legend: the colour.
    pub km_legend_owner: &'static str,
    /// Knowledge Map: legend: pale.
    pub km_legend_shared: &'static str,
    /// Knowledge Map: legend: red outline.
    pub km_legend_gone: &'static str,
    /// Knowledge Map: legend: grey.
    pub km_legend_none: &'static str,
    /// Knowledge Map: more people than colours.
    pub km_more: &'static str,
    /// Log Lens: its title.
    pub ll_title: &'static str,
    /// Log Lens: subtitle: entries, lines.
    pub ll_summary: &'static str,
    /// Log Lens: what it does.
    pub ll_intro: &'static str,
    /// Log Lens: no log file yet.
    pub ll_no_file: &'static str,
    /// Log Lens: the file shown (hover of the list).
    pub ll_file: &'static str,
    /// Log Lens: choose another file.
    pub ll_pick: &'static str,
    /// Log Lens: follow the file as it grows.
    pub ll_follow: &'static str,
    /// Log Lens: what following does.
    pub ll_follow_help: &'static str,
    /// Log Lens: the filter field.
    pub ll_search_hint: &'static str,
    /// Log Lens: tab: every entry.
    pub ll_list: &'static str,
    /// Log Lens: tab: similar messages grouped.
    pub ll_patterns: &'static str,
    /// Log Lens: entries without a level.
    pub ll_other: &'static str,
    /// Log Lens: the file is too long.
    pub ll_cut: &'static str,
    /// Log Lens: nothing matches.
    pub ll_none: &'static str,
    /// Log Lens: hover of +N: lines that go with the entry.
    pub ll_more_lines: &'static str,
    /// Log Lens: open the file at the line.
    pub ll_open_line: &'static str,
    /// Log Lens: copy the entry.
    pub ll_copy: &'static str,
    /// Log Lens: chip: only one kind of message.
    pub ll_only: &'static str,
    /// Log Lens: chip: only a period.
    pub ll_period: &'static str,
    /// Log Lens: remove a filter.
    pub ll_clear: &'static str,
    /// Log Lens: hover of a bar: entries, from, to.
    pub ll_hist_tip: &'static str,
    /// Log Lens: click a bar.
    pub ll_hist_help: &'static str,
    /// Log Lens: pattern: how many times.
    pub ll_times: &'static str,
    /// Log Lens: show the entries of a pattern.
    pub ll_show_pattern: &'static str,
    /// Log Lens: the file was emptied or replaced.
    pub ll_reloaded: &'static str,
    /// Log Lens: the fields of an entry.
    pub ll_fields: &'static str,
    /// Data Viewer: its title.
    pub dv_title: &'static str,
    /// Data Viewer: subtitle: rows, columns.
    pub dv_summary: &'static str,
    /// Data Viewer: what it does.
    pub dv_intro: &'static str,
    /// Data Viewer: no file yet.
    pub dv_no_file: &'static str,
    /// Data Viewer: the file shown (hover of the list).
    pub dv_file: &'static str,
    /// Data Viewer: the filter field.
    pub dv_filter_hint: &'static str,
    /// Data Viewer: rows shown, out of all.
    pub dv_shown: &'static str,
    /// Data Viewer: the separator of a CSV.
    pub dv_separator: &'static str,
    /// Data Viewer: hover of a column name.
    pub dv_sort_help: &'static str,
    /// Data Viewer: a column of text.
    pub dv_kind_text: &'static str,
    /// Data Viewer: a column of whole numbers.
    pub dv_kind_integer: &'static str,
    /// Data Viewer: a column of numbers.
    pub dv_kind_number: &'static str,
    /// Data Viewer: a column of booleans.
    pub dv_kind_bool: &'static str,
    /// Data Viewer: a column of dates.
    pub dv_kind_date: &'static str,
    /// Data Viewer: an empty column.
    pub dv_kind_empty: &'static str,
    /// Data Viewer: cells filled, in per cent.
    pub dv_filled: &'static str,
    /// Data Viewer: different values.
    pub dv_distinct: &'static str,
    /// Data Viewer: from the smallest to the largest.
    pub dv_range: &'static str,
    /// Data Viewer: the mean.
    pub dv_mean: &'static str,
    /// Data Viewer: the most frequent values.
    pub dv_top: &'static str,
    /// Data Viewer: no column chosen.
    pub dv_pick_column: &'static str,
    /// Data Viewer: the cell chosen: row, column.
    pub dv_cell: &'static str,
    /// Data Viewer: copy the path of a JSON value.
    pub dv_copy_path: &'static str,
    /// Data Viewer: copy a JSON value.
    pub dv_copy_value: &'static str,
    /// Data Viewer: elements not shown.
    pub dv_more: &'static str,
    /// Data Viewer: the file could not be read.
    pub dv_error: &'static str,
    /// Env Inspector: its title.
    pub ei_title: &'static str,
    /// Env Inspector: subtitle: files, variables.
    pub ei_summary: &'static str,
    /// Env Inspector: what it does.
    pub ei_intro: &'static str,
    /// Env Inspector: nothing found.
    pub ei_none: &'static str,
    /// Env Inspector: a .env file Git would commit.
    pub ei_exposed: &'static str,
    /// Env Inspector: add a file to .gitignore.
    pub ei_ignore: &'static str,
    /// Env Inspector: keys of the example a file lacks: file, keys.
    pub ei_missing: &'static str,
    /// Env Inspector: add the missing keys.
    pub ei_add_missing: &'static str,
    /// Env Inspector: keys the code reads that no file defines.
    pub ei_undefined: &'static str,
    /// Env Inspector: keys no code reads.
    pub ei_unused: &'static str,
    /// Env Inspector: a value refers to a variable defined nowhere: file, key, variable.
    pub ei_broken: &'static str,
    /// Env Inspector: a key given twice: file, line, key.
    pub ei_twice: &'static str,
    /// Env Inspector: a line that is not KEY=value: file, line.
    pub ei_unreadable: &'static str,
    /// Env Inspector: a quote never closed: file, line.
    pub ei_unclosed: &'static str,
    /// Env Inspector: no example file.
    pub ei_no_example: &'static str,
    /// Env Inspector: make .env.example.
    pub ei_create_example: &'static str,
    /// Env Inspector: nothing wrong.
    pub ei_all_good: &'static str,
    /// Env Inspector: show the values, secrets too.
    pub ei_show_values: &'static str,
    /// Env Inspector: the column of the keys.
    pub ei_key: &'static str,
    /// Env Inspector: the column of the code.
    pub ei_code: &'static str,
    /// Env Inspector: chip: a secret key.
    pub ei_secret: &'static str,
    /// Env Inspector: chip: an example file.
    pub ei_example: &'static str,
    /// Env Inspector: an empty value.
    pub ei_empty: &'static str,
    /// Env Inspector: how many places read a key.
    pub ei_reads: &'static str,
    /// Env Inspector: heading: where the code reads the key.
    pub ei_where: &'static str,
    /// Env Inspector: heading: its values in each file.
    pub ei_values: &'static str,
    /// Env Inspector: no code reads the key.
    pub ei_never_read: &'static str,
    /// Env Inspector: no key chosen.
    pub ei_pick: &'static str,
    /// Env Inspector: a file was changed.
    pub ei_written: &'static str,
    /// The title of the Work Journal.
    pub jn_title: &'static str,
    /// Under its title: the editing time of the week, the commits.
    pub jn_summary: &'static str,
    /// What the Work Journal shows.
    pub jn_intro: &'static str,
    /// When the journal holds nothing yet.
    pub jn_nothing: &'static str,
    /// A day with nothing in it.
    pub jn_empty_day: &'static str,
    /// A time under an hour.
    pub jn_minutes: &'static str,
    /// A time of an hour or more: hours, minutes.
    pub jn_hours: &'static str,
    /// The tile of the time spent editing.
    pub jn_editing: &'static str,
    /// The tile of when the day began and ended.
    pub jn_span: &'static str,
    /// The tile and the list of the commits.
    pub jn_commits: &'static str,
    /// The tile of the saves.
    pub jn_saves: &'static str,
    /// The list of the tasks run.
    pub jn_tasks: &'static str,
    /// A task no line says the end of.
    pub jn_no_end: &'static str,
    /// The tile of the days in a row.
    pub jn_streak: &'static str,
    /// The list of the projects of the day.
    pub jn_projects: &'static str,
    /// The list of the files of the day.
    pub jn_files: &'static str,
    /// The list of the notes of the day.
    pub jn_notes: &'static str,
    /// The field to write a note.
    pub jn_note_hint: &'static str,
    /// The button that adds the note.
    pub jn_add_note: &'static str,
    /// The title of the stand-up.
    pub jn_standup: &'static str,
    /// Under the title of the stand-up.
    pub jn_standup_intro: &'static str,
    /// In the stand-up: the last day worked.
    pub jn_last_time: &'static str,
    /// In the stand-up: the day chosen.
    pub jn_that_day: &'static str,
    /// In the stand-up: the files changed most.
    pub jn_worked_on: &'static str,
    /// In the stand-up: the tasks run.
    pub jn_ran: &'static str,
    /// The button that copies the stand-up.
    pub jn_copy: &'static str,
    /// The button that copies the week.
    pub jn_copy_week: &'static str,
    /// The title of the week copied.
    pub jn_week_of: &'static str,
    /// Once copied.
    pub jn_copied: &'static str,
    /// Whether the activity is written down.
    pub jn_record: &'static str,
    /// When the activity is not written down.
    pub jn_paused: &'static str,
    /// The button that erases the journal.
    pub jn_forget: &'static str,
    /// The button, once clicked: click again.
    pub jn_forget_sure: &'static str,
    /// Once the journal is erased.
    pub jn_forgotten: &'static str,
    /// The days of the week, from Monday, by commas.
    pub jn_weekdays: &'static str,
    /// The day of today.
    pub jn_today: &'static str,
    /// The title of the Code Playground.
    pub cp_title: &'static str,
    /// Under its title: the language, the program that runs it.
    pub cp_summary: &'static str,
    /// What the Code Playground does.
    pub cp_intro: &'static str,
    /// The choice of the language.
    pub cp_language: &'static str,
    /// The button that runs the code.
    pub cp_run: &'static str,
    /// The button that stops the code running.
    pub cp_stop: &'static str,
    /// Whether the code runs again after each change.
    pub cp_live: &'static str,
    /// The longest a run may take.
    pub cp_limit: &'static str,
    /// The title of what the program reads.
    pub cp_input: &'static str,
    /// The field of what the program reads.
    pub cp_input_hint: &'static str,
    /// The title of what the program printed.
    pub cp_output: &'static str,
    /// The title of what it printed as errors.
    pub cp_errors: &'static str,
    /// When the program printed nothing.
    pub cp_nothing_printed: &'static str,
    /// Before the first run: the shortcut that runs.
    pub cp_press_run: &'static str,
    /// While the code runs.
    pub cp_running: &'static str,
    /// How a run ended: its exit code, how long it ran.
    pub cp_exited: &'static str,
    /// How long it took to compile.
    pub cp_compiled: &'static str,
    /// When the compiler refused the code.
    pub cp_not_compiled: &'static str,
    /// When the run took too long.
    pub cp_timed_out: &'static str,
    /// When the run was stopped.
    pub cp_stopped: &'static str,
    /// When the program could not be started.
    pub cp_not_started: &'static str,
    /// When no program runs the language.
    pub cp_missing: &'static str,
    /// Next to a language that cannot run.
    pub cp_not_installed: &'static str,
    /// The button that puts the example back.
    pub cp_example: &'static str,
    /// The button that opens the code in a tab.
    pub cp_open_tab: &'static str,
    /// The button that copies the output.
    pub cp_copy_output: &'static str,
    /// The title of the last runs.
    pub cp_runs: &'static str,
    /// The lines an error points at.
    pub cp_error_lines: &'static str,
    /// When the code was taken from the editor.
    pub cp_from_selection: &'static str,
    /// A time in milliseconds.
    pub cp_ms: &'static str,
    /// A time in seconds.
    pub cp_secs: &'static str,
    /// Unicode Guard: title.
    pub ug_title: &'static str,
    /// Unicode Guard: how many findings, in how many files, of how many read.
    pub ug_summary: &'static str,
    /// Unicode Guard: what it does.
    pub ug_intro: &'static str,
    /// Unicode Guard: nothing found.
    pub ug_none: &'static str,
    /// Unicode Guard: the gravest findings.
    pub ug_critical: &'static str,
    /// Unicode Guard: grave findings.
    pub ug_high: &'static str,
    /// Unicode Guard: slips.
    pub ug_low: &'static str,
    /// Unicode Guard: how many files were read.
    pub ug_files: &'static str,
    /// Unicode Guard: show every finding.
    pub ug_all: &'static str,
    /// Unicode Guard: what a bidirectional control does.
    pub ug_bidi: &'static str,
    /// Unicode Guard: a character that takes no room.
    pub ug_invisible: &'static str,
    /// Unicode Guard: a letter of another alphabet; {} is the Latin one.
    pub ug_lookalike: &'static str,
    /// Unicode Guard: a space that is not the usual one.
    pub ug_space: &'static str,
    /// Unicode Guard: a control character.
    pub ug_control: &'static str,
    /// Unicode Guard: what the fix does: take the character out.
    pub ug_remove: &'static str,
    /// Unicode Guard: what the fix does: write {} instead.
    pub ug_replace: &'static str,
    /// Unicode Guard: put one finding right.
    pub ug_fix: &'static str,
    /// Unicode Guard: put the findings of a file right.
    pub ug_fix_file: &'static str,
    /// Unicode Guard: put every finding shown right.
    pub ug_fix_all: &'static str,
    /// Unicode Guard: {} characters put right in {} files.
    pub ug_fixed: &'static str,
    /// Unicode Guard: {} is open with unsaved changes, so it is left as it is.
    pub ug_unsaved: &'static str,
    /// Unicode Guard: not every file was read.
    pub ug_cut: &'static str,
    /// Test Radar: title.
    pub tr_title: &'static str,
    /// Test Radar: how many tests, how many runs kept.
    pub tr_summary: &'static str,
    /// Test Radar: what it does.
    pub tr_intro: &'static str,
    /// Test Radar: the command that runs the tests.
    pub tr_command: &'static str,
    /// Test Radar: run the tests.
    pub tr_run: &'static str,
    /// Test Radar: run the test chosen alone.
    pub tr_run_one: &'static str,
    /// Test Radar: run those that failed again, and how many they are.
    pub tr_run_failed: &'static str,
    /// Test Radar: a tool cannot run this test alone.
    pub tr_not_alone: &'static str,
    /// Test Radar: no test at the line of the caret.
    pub tr_none_here: &'static str,
    /// Test Radar: stop the run.
    pub tr_stop: &'static str,
    /// Test Radar: a run going: passed, failed, skipped so far.
    pub tr_running: &'static str,
    /// Test Radar: no test command found.
    pub tr_no_command: &'static str,
    /// Test Radar: no run yet.
    pub tr_never: &'static str,
    /// Test Radar: tile, how many tests.
    pub tr_tests: &'static str,
    /// Test Radar: tile and filter, tests that passed.
    pub tr_passed: &'static str,
    /// Test Radar: tile and filter, tests that failed.
    pub tr_failed: &'static str,
    /// Test Radar: tile, tests not run.
    pub tr_skipped: &'static str,
    /// Test Radar: tile and filter, flaky tests.
    pub tr_flaky: &'static str,
    /// Test Radar: tile, how long the last run took.
    pub tr_took: &'static str,
    /// Test Radar: filter, every test.
    pub tr_all: &'static str,
    /// Test Radar: filter, the slowest tests.
    pub tr_slow: &'static str,
    /// Test Radar: hint of the field that filters the tests by name.
    pub tr_find: &'static str,
    /// Test Radar: chip of a flaky test.
    pub tr_flaky_chip: &'static str,
    /// Test Radar: chip of a test that just broke.
    pub tr_broke_chip: &'static str,
    /// Test Radar: nothing chosen.
    pub tr_pick: &'static str,
    /// Test Radar: failed {} times in {} runs.
    pub tr_failed_of: &'static str,
    /// Test Radar: its median duration.
    pub tr_median: &'static str,
    /// Test Radar: heading of the last failure.
    pub tr_last_failure: &'static str,
    /// Test Radar: what was on the screen when a test failed.
    pub tr_shot: &'static str,
    /// Test Radar: a click opens this picture.
    pub tr_shot_open: &'static str,
    /// Test Radar: a test that never failed.
    pub tr_never_failed: &'static str,
    /// Test Radar: why a test is called flaky.
    pub tr_flaky_why: &'static str,
    /// Test Radar: the command gave no test; the end of its output follows.
    pub tr_no_tests: &'static str,
    /// Test Radar: the tests read passed, the command did not end well.
    pub tr_rest_badly: &'static str,
    /// Test Radar: a run that was stopped.
    pub tr_stopped: &'static str,
    /// Test Radar: a run in the strip: when, passed, failed, took.
    pub tr_run_at: &'static str,
    /// Test Radar: forget the runs kept.
    pub tr_clear: &'static str,
    /// Test Radar: forget the runs, second click.
    pub tr_clear_sure: &'static str,
    /// Test Radar: the run ended; passed, failed.
    pub tr_done: &'static str,
    /// Test Radar: the command itself ended in error, though no test failed;
    /// its exit code, passed, failed.
    pub tr_ended_badly: &'static str,
    /// The lines the tests run: the button that measures them.
    pub tl_measure: &'static str,
    /// The lines the tests run: what it does.
    pub tl_measure_help: &'static str,
    /// The lines the tests run: the tool of the tests does not say them.
    pub tl_cannot: &'static str,
    /// The lines the tests run: never measured.
    pub tl_none: &'static str,
    /// The lines the tests run: how many percent, how many, of how many.
    pub tl_tried: &'static str,
    /// The lines the tests run: when they were measured.
    pub tl_when: &'static str,
    /// The lines the tests run: the tool said nothing of them.
    pub tl_nothing: &'static str,
    /// The lines the tests run: what the tool needs to say them.
    pub tl_needs: &'static str,
    /// The lines the tests run: installs it.
    pub tl_get: &'static str,
    /// The lines the tests run: where the command runs.
    pub tl_get_help: &'static str,
    /// The lines the tests run: the list of those never run.
    pub tl_filter: &'static str,
    /// The lines the tests run: how many in a file, and which.
    pub tl_never: &'static str,
    /// The lines the tests run: none is left out.
    pub tl_all: &'static str,
    /// The lines the tests run: the tests did not run.
    pub tl_not_run: &'static str,
    /// The lines the tests run: the tip of one never run, in the margin.
    pub tl_margin_never: &'static str,
    /// The lines the tests run: the tip of one run, in the margin.
    pub tl_margin_tried: &'static str,
    /// Color Studio: title.
    pub co_title: &'static str,
    /// Color Studio: colours, uses, files read.
    pub co_summary: &'static str,
    /// Color Studio: what it does.
    pub co_intro: &'static str,
    /// Color Studio: no colour found.
    pub co_none: &'static str,
    /// Color Studio: tile, distinct colours.
    pub co_colors: &'static str,
    /// Color Studio: tile, uses.
    pub co_uses: &'static str,
    /// Color Studio: tile, colours almost the same.
    pub co_near: &'static str,
    /// Color Studio: tile, rules whose contrast is too low.
    pub co_hard: &'static str,
    /// Color Studio: tile, CSS variables naming a colour.
    pub co_vars: &'static str,
    /// Color Studio: tab, the palette.
    pub co_palette: &'static str,
    /// Color Studio: tab, the contrast of the rules.
    pub co_contrast: &'static str,
    /// Color Studio: sort the palette by use.
    pub co_by_use: &'static str,
    /// Color Studio: sort the palette by hue.
    pub co_by_hue: &'static str,
    /// Color Studio: nothing chosen.
    pub co_pick: &'static str,
    /// Color Studio: written {} times in {} files.
    pub co_used: &'static str,
    /// Color Studio: the CSS variables that name it.
    pub co_named: &'static str,
    /// Color Studio: contrast on white.
    pub co_on_white: &'static str,
    /// Color Studio: contrast on black.
    pub co_on_black: &'static str,
    /// Color Studio: label of the colour to compare with.
    pub co_with: &'static str,
    /// Color Studio: WCAG grade AAA.
    pub co_aaa: &'static str,
    /// Color Studio: WCAG grade AA.
    pub co_aa: &'static str,
    /// Color Studio: WCAG grade AA for large text only.
    pub co_large: &'static str,
    /// Color Studio: under every WCAG grade.
    pub co_fail: &'static str,
    /// Color Studio: heading of the colours almost the same.
    pub co_near_title: &'static str,
    /// Color Studio: write this colour in place of the other.
    pub co_merge: &'static str,
    /// Color Studio: what merging does; {} uses of {}.
    pub co_merge_tip: &'static str,
    /// Color Studio: {} uses in style sheets could go through var({}).
    pub co_could_var: &'static str,
    /// Color Studio: write var(--x) in their place.
    pub co_use_var: &'static str,
    /// Color Studio: heading of where it is written.
    pub co_places: &'static str,
    /// Color Studio: copy a value.
    pub co_copy: &'static str,
    /// Color Studio: {} copied.
    pub co_copied: &'static str,
    /// Color Studio: copy the palette as CSS variables.
    pub co_export: &'static str,
    /// Color Studio: what the contrast tab shows.
    pub co_pairs_intro: &'static str,
    /// Color Studio: no rule with text on a background.
    pub co_no_pairs: &'static str,
    /// Color Studio: {} uses rewritten in {} files.
    pub co_written: &'static str,
    /// How many other files could not be written, after the first.
    pub rw_others: &'static str,
    /// Changelog Writer: title.
    pub cw_title: &'static str,
    /// Changelog Writer: commits since a tag, next version.
    pub cw_summary: &'static str,
    /// Changelog Writer: what it does.
    pub cw_intro: &'static str,
    /// Changelog Writer: the project is not a Git repository.
    pub cw_no_git: &'static str,
    /// Changelog Writer: no commit since the tag.
    pub cw_none: &'static str,
    /// Changelog Writer: label of the tag the changelog starts from.
    pub cw_since: &'static str,
    /// Changelog Writer: from the first commit.
    pub cw_beginning: &'static str,
    /// Changelog Writer: label of the version field.
    pub cw_version: &'static str,
    /// Changelog Writer: why the major goes up.
    pub cw_major: &'static str,
    /// Changelog Writer: something breaks before 1.0, so the minor goes up.
    pub cw_major_early: &'static str,
    /// Repo Weight: window title.
    pub rw_title: &'static str,
    /// Repo Weight: what the window shows.
    pub rw_intro: &'static str,
    /// Repo Weight: subtitle; {} is the size of .git, {} the number of commits.
    pub rw_summary: &'static str,
    /// Repo Weight: the folder is not in a Git repository.
    pub rw_no_repo: &'static str,
    /// Repo Weight: tile, what .git takes on disk.
    pub rw_git_dir: &'static str,
    /// Repo Weight: tile, what every version of every file takes.
    pub rw_history: &'static str,
    /// Repo Weight: tile, what the files of HEAD weigh.
    pub rw_head: &'static str,
    /// Repo Weight: tile, what deleted files still take.
    pub rw_gone: &'static str,
    /// Repo Weight: tile, number of commits.
    pub rw_commits: &'static str,
    /// Repo Weight: tile, loose objects.
    pub rw_loose: &'static str,
    /// Repo Weight: tab of the files.
    pub rw_files: &'static str,
    /// Repo Weight: tab of the kinds of file.
    pub rw_kinds: &'static str,
    /// Repo Weight: tab of the folders.
    pub rw_folders: &'static str,
    /// Repo Weight: tab of the advice; {} is how many.
    pub rw_advice: &'static str,
    /// Repo Weight: filter, every file.
    pub rw_all: &'static str,
    /// Repo Weight: filter, files deleted from the code.
    pub rw_only_gone: &'static str,
    /// Repo Weight: filter, binary files.
    pub rw_only_binary: &'static str,
    /// Repo Weight: filter, built or downloaded files.
    pub rw_only_generated: &'static str,
    /// Repo Weight: hint of the path filter.
    pub rw_find: &'static str,
    /// Repo Weight: {} versions kept.
    pub rw_versions: &'static str,
    /// Repo Weight: one version kept.
    pub rw_one_version: &'static str,
    /// Repo Weight: {} is the size of the file today.
    pub rw_now: &'static str,
    /// Repo Weight: the file is no longer in the code.
    pub rw_deleted: &'static str,
    /// Repo Weight: {} is the size of all versions once unpacked.
    pub rw_unpacked: &'static str,
    /// Repo Weight: chip, the file is binary.
    pub rw_binary: &'static str,
    /// Repo Weight: chip, the file is built or downloaded.
    pub rw_generated: &'static str,
    /// Repo Weight: chip, .gitignore leaves the file out.
    pub rw_ignored: &'static str,
    /// Repo Weight: chip, Git LFS keeps the file.
    pub rw_lfs: &'static str,
    /// Repo Weight: {} hash, {} author, {} date.
    pub rw_added: &'static str,
    /// Repo Weight: {} hash, {} author, {} date.
    pub rw_removed: &'static str,
    /// Repo Weight: {} more files not shown.
    pub rw_more: &'static str,
    /// Repo Weight: advice title; {} files.
    pub rw_a_gone: &'static str,
    /// Repo Weight: why.
    pub rw_a_gone_why: &'static str,
    /// Repo Weight: advice title; {} is the folder.
    pub rw_a_generated: &'static str,
    /// Repo Weight: why.
    pub rw_a_generated_why: &'static str,
    /// Repo Weight: the folder is still tracked.
    pub rw_a_generated_now: &'static str,
    /// Repo Weight: advice title; {} extension, {} files.
    pub rw_a_lfs: &'static str,
    /// Repo Weight: why.
    pub rw_a_lfs_why: &'static str,
    /// Repo Weight: advice title; {} file, {} versions.
    pub rw_a_churn: &'static str,
    /// Repo Weight: why.
    pub rw_a_churn_why: &'static str,
    /// Repo Weight: advice title; {} files.
    pub rw_a_ignored: &'static str,
    /// Repo Weight: why.
    pub rw_a_ignored_why: &'static str,
    /// Repo Weight: advice title; {} loose objects.
    pub rw_a_pack: &'static str,
    /// Repo Weight: why.
    pub rw_a_pack_why: &'static str,
    /// Repo Weight: {} is what following the advice could save.
    pub rw_saves: &'static str,
    /// Repo Weight: warning on commands that rewrite the history.
    pub rw_rewrites: &'static str,
    /// Repo Weight: copy the commands.
    pub rw_copy: &'static str,
    /// Repo Weight: the commands were copied.
    pub rw_copied: &'static str,
    /// Repo Weight: run git gc.
    pub rw_gc: &'static str,
    /// Repo Weight: {} before, {} after.
    pub rw_gc_done: &'static str,
    /// Repo Weight: nothing to advise.
    pub rw_none: &'static str,
    /// Repo Weight: the clone is shallow.
    pub rw_shallow: &'static str,
    /// Repo Weight: while the history is read.
    pub rw_reading: &'static str,
    /// Repo Weight: open the file.
    pub rw_open: &'static str,
    /// Repo Weight: {} files of a kind or folder.
    pub rw_share_files: &'static str,
    /// Repo Weight: the files at the root of the repository.
    pub rw_root: &'static str,
    /// Repo Weight: files without extension.
    pub rw_no_ext: &'static str,
    /// Port Monitor: window title.
    pub pt_title: &'static str,
    /// Port Monitor: what the window shows.
    pub pt_intro: &'static str,
    /// Port Monitor: subtitle; {} ports, {} of the project.
    pub pt_summary: &'static str,
    /// Port Monitor: tile.
    pub pt_listening: &'static str,
    /// Port Monitor: tile and filter, the project's ports.
    pub pt_mine: &'static str,
    /// Port Monitor: tile, ports other computers can reach.
    pub pt_network: &'static str,
    /// Port Monitor: tile, ports asked for but taken.
    pub pt_clashes: &'static str,
    /// Port Monitor: {} port, {} file:line, {} process.
    pub pt_clash: &'static str,
    /// Port Monitor: a process the system does not name.
    pub pt_someone: &'static str,
    /// Port Monitor: chip, only this computer can reach the port.
    pub pt_local: &'static str,
    /// Port Monitor: chip, other computers can reach the port.
    pub pt_open: &'static str,
    /// Port Monitor: hover on the open chip.
    pub pt_open_why: &'static str,
    /// Port Monitor: chip on the project's ports.
    pub pt_project: &'static str,
    /// Port Monitor: {} is how long the process has run.
    pub pt_for: &'static str,
    /// Port Monitor: open the port in the browser.
    pub pt_browser: &'static str,
    /// Port Monitor: copy the address.
    pub pt_copy_url: &'static str,
    /// Port Monitor: {} copied.
    pub pt_copied: &'static str,
    /// Port Monitor: stop the process.
    pub pt_stop: &'static str,
    /// Port Monitor: confirm stopping.
    pub pt_sure: &'static str,
    /// Port Monitor: {} name, {} pid.
    pub pt_stopped: &'static str,
    /// Port Monitor: {} name, {} error.
    pub pt_not_stopped: &'static str,
    /// Port Monitor: refresh by itself.
    pub pt_live: &'static str,
    /// Port Monitor: hint of the filter.
    pub pt_find: &'static str,
    /// Port Monitor: find a free port.
    pub pt_free: &'static str,
    /// Port Monitor: label of the start of the search.
    pub pt_free_from: &'static str,
    /// Port Monitor: {} is free (copied).
    pub pt_is_free: &'static str,
    /// Port Monitor: no port is free from this one.
    pub pt_none_free: &'static str,
    /// Port Monitor: section of the ports asked for.
    pub pt_wanted: &'static str,
    /// Port Monitor: the port asked for is free.
    pub pt_wanted_free: &'static str,
    /// Port Monitor: the port asked for is held by the project.
    pub pt_wanted_mine: &'static str,
    /// Port Monitor: {} holds the port.
    pub pt_wanted_taken: &'static str,
    /// Port Monitor: nothing listens.
    pub pt_none: &'static str,
    /// Port Monitor: the filter hides every port.
    pub pt_none_shown: &'static str,
    /// Port Monitor: the system does not say which process.
    pub pt_no_pid: &'static str,
    /// Guide: Port Monitor.
    pub gi_port_monitor: &'static str,
    /// Database Studio: window title.
    pub db_title: &'static str,
    /// Database Studio: {} the database, {} its tables.
    pub db_summary: &'static str,
    /// Database Studio: {} the database, with {} (one) table.
    pub db_summary_one: &'static str,
    /// Database Studio: label of the address.
    pub db_address: &'static str,
    /// Database Studio: hint of the address.
    pub db_address_hint: &'static str,
    /// Database Studio: open the database.
    pub db_open: &'static str,
    /// Database Studio: nothing may be changed.
    pub db_read_only: &'static str,
    /// Database Studio: hover on read only.
    pub db_read_only_why: &'static str,
    /// Database Studio: a write was refused.
    pub db_read_only_blocks: &'static str,
    /// Database Studio: a filter held several statements.
    pub db_filter_one: &'static str,
    /// Database Studio: what it does.
    pub db_intro: &'static str,
    /// Database Studio: nothing found in the project.
    pub db_none_found: &'static str,
    /// Database Studio: the databases found.
    pub db_found: &'static str,
    /// Database Studio is looking for the project's databases: files looked at.
    pub db_looking: &'static str,
    /// The search for databases stopped at its limit: files looked at.
    pub db_cut: &'static str,
    /// Database Studio: hint of the table filter.
    pub db_find_table: &'static str,
    /// Database Studio: the database has no table.
    pub db_no_tables: &'static str,
    /// Database Studio: tab.
    pub db_data: &'static str,
    /// Database Studio: tab.
    pub db_structure: &'static str,
    /// Database Studio: tab.
    pub db_sql: &'static str,
    /// Database Studio: tab.
    pub db_relations: &'static str,
    /// Database Studio: the Compare tab.
    pub db_compare: &'static str,
    /// Database Studio: the Audit tab.
    pub db_audit: &'static str,
    /// Database Studio: what Compare does.
    pub db_cmp_intro: &'static str,
    /// Database Studio: hint of the address of the other database.
    pub db_cmp_hint: &'static str,
    /// Database Studio: reads the other database and compares.
    pub db_cmp_run: &'static str,
    /// Database Studio: the other databases of the project.
    pub db_cmp_found: &'static str,
    /// Database Studio: the other database could not be read; {} is why.
    pub db_cmp_failed: &'static str,
    /// Database Studio: the migration changes the other database; {} is its name.
    pub db_cmp_bring_other: &'static str,
    /// Database Studio: the migration changes the open database; {} is the other.
    pub db_cmp_bring_this: &'static str,
    /// Database Studio: the two schemas are the same.
    pub db_cmp_same: &'static str,
    /// Database Studio: {} added, {} removed, {} changed, {} that lose data.
    pub db_cmp_summary: &'static str,
    /// Database Studio: copies the migration.
    pub db_cmp_copy: &'static str,
    /// Database Studio: puts the migration in the SQL editor.
    pub db_cmp_to_editor: &'static str,
    /// Database Studio: tooltip of putting the migration in the SQL editor.
    pub db_cmp_to_editor_help: &'static str,
    /// Database Studio: a change that loses data.
    pub db_cmp_loses: &'static str,
    /// Database Studio: what Audit does; {} rows read per table.
    pub db_audit_intro: &'static str,
    /// Database Studio: runs the audit.
    pub db_audit_run: &'static str,
    /// Database Studio: while the audit runs.
    pub db_audit_running: &'static str,
    /// Database Studio: tile of the columns of personal data.
    pub db_audit_personal: &'static str,
    /// Database Studio: {} tables and {} rows read.
    pub db_audit_read: &'static str,
    /// Database Studio: {} (one) table and {} rows read.
    pub db_audit_read_one: &'static str,
    /// Database Studio: copies the audit as Markdown.
    pub db_audit_copy: &'static str,
    /// Database Studio: asks the model how to protect the data.
    pub db_audit_ai: &'static str,
    /// Database Studio: the audit found nothing.
    pub db_audit_clean: &'static str,
    /// Database Studio: {} values of the {} read.
    pub db_audit_seen: &'static str,
    /// Database Studio: personal data under the GDPR.
    pub db_audit_gdpr: &'static str,
    /// Database Studio: the connection is encrypted and the server proven.
    pub db_tls_verified: &'static str,
    /// Database Studio: tooltip of a verified connection.
    pub db_tls_verified_help: &'static str,
    /// Database Studio: the connection is encrypted, the server not proven.
    pub db_tls_encrypted: &'static str,
    /// Database Studio: tooltip of an encrypted connection whose certificate was not checked.
    pub db_tls_encrypted_help: &'static str,
    /// Database Studio: the connection is not encrypted.
    pub db_tls_plain: &'static str,
    /// Database Studio: tooltip of a connection in clear.
    pub db_tls_plain_help: &'static str,
    /// Database audit: kind.
    pub db_k_unencrypted: &'static str,
    /// Database audit: advice.
    pub db_a_unencrypted: &'static str,
    /// Database audit: kind.
    pub db_k_unverified: &'static str,
    /// Database audit: advice.
    pub db_a_unverified: &'static str,
    /// Database Studio: label of how many rows of each table the audit reads.
    pub db_audit_depth: &'static str,
    /// Database Studio: the audit reads every row (in the list).
    pub db_audit_all: &'static str,
    /// Database Studio: put in place of the number in the intro of the audit: reads all the rows.
    pub db_audit_all_the: &'static str,
    /// Database Studio: system prompt for the audit; {} is the engine.
    pub db_audit_ai_system: &'static str,
    /// Database Studio, Health: the tab on the size of the database and its upkeep.
    pub dbh_title: &'static str,
    /// Database Studio, Health: what a cleaning would give back, {} is a size.
    pub dbh_free: &'static str,
    /// Database Studio, Health: looks at it again.
    pub dbh_look: &'static str,
    /// Database Studio, Health: looks for damage.
    pub dbh_check: &'static str,
    /// Database Studio, Health: cleans the database.
    pub dbh_clean: &'static str,
    /// Database Studio, Health: what cleaning does.
    pub dbh_clean_hint: &'static str,
    /// Database Studio, Health: why it cannot be clicked.
    pub dbh_read_only: &'static str,
    /// Database Studio, Health: the same button, to be clicked again.
    pub dbh_sure: &'static str,
    /// Database Studio, Health: the check found nothing.
    pub dbh_sound: &'static str,
    /// Database Studio, Health: the cleaning is done.
    pub dbh_cleaned: &'static str,
    /// Database Studio, Health: who is connected, {} is how many.
    pub dbh_sessions: &'static str,
    /// Database Studio, Health: the connection of this window.
    pub dbh_own: &'static str,
    /// Database Studio, Health: it is kept waiting by these sessions.
    pub dbh_waits: &'static str,
    /// Database Studio, Health: stops the query of somebody else.
    pub dbh_stop: &'static str,
    /// Database Studio, Health: indexes nothing used, {} is how many.
    pub dbh_unused: &'static str,
    /// Database Studio, Health: what to think of them.
    pub dbh_unused_why: &'static str,
    /// Database Studio, Health: puts the SQL that drops the index in the editor.
    pub dbh_drop: &'static str,
    /// Database Studio, Health: the tables by size, {} is how many.
    pub dbh_tables: &'static str,
    /// Database Studio, Health: a column of this list.
    pub dbh_table: &'static str,
    /// Database Studio, Health: a column: the rows, as the server estimates them.
    pub dbh_rows: &'static str,
    /// Database Studio, Health: a column: the size of the rows.
    pub dbh_data: &'static str,
    /// Database Studio, Health: a column: the size of the indexes.
    pub dbh_indexes: &'static str,
    /// Database Studio, Health: a very large file.
    pub dbh_large: &'static str,
    /// Database Studio, Health: measures its tables all the same.
    pub dbh_measure: &'static str,
    /// Database audit: kind.
    pub db_k_plain_password: &'static str,
    /// Database audit: advice.
    pub db_a_plain_password: &'static str,
    /// Database audit: kind.
    pub db_k_weak_hash: &'static str,
    /// Database audit: advice.
    pub db_a_weak_hash: &'static str,
    /// Database audit: kind.
    pub db_k_card: &'static str,
    /// Database audit: advice.
    pub db_a_card: &'static str,
    /// Database audit: kind.
    pub db_k_iban: &'static str,
    /// Database audit: advice.
    pub db_a_iban: &'static str,
    /// Database audit: kind.
    pub db_k_token: &'static str,
    /// Database audit: advice.
    pub db_a_token: &'static str,
    /// Database audit: kind.
    pub db_k_superuser: &'static str,
    /// Database audit: advice.
    pub db_a_superuser: &'static str,
    /// Database audit: kind.
    pub db_k_email: &'static str,
    /// Database audit: advice.
    pub db_a_email: &'static str,
    /// Database audit: kind.
    pub db_k_phone: &'static str,
    /// Database audit: advice.
    pub db_a_phone: &'static str,
    /// Database audit: kind.
    pub db_k_ip: &'static str,
    /// Database audit: advice.
    pub db_a_ip: &'static str,
    /// Database audit: kind.
    pub db_k_no_key: &'static str,
    /// Database audit: advice.
    pub db_a_no_key: &'static str,
    /// Database audit: kind.
    pub db_k_fk_index: &'static str,
    /// Database audit: advice.
    pub db_a_fk_index: &'static str,
    /// Database Studio: chip on a view.
    pub db_view: &'static str,
    /// Database Studio: no table picked.
    pub db_pick_table: &'static str,
    /// Database Studio: hint of the WHERE filter.
    pub db_filter_hint: &'static str,
    /// Database Studio: {} first, {} last, {} total.
    pub db_rows_of: &'static str,
    /// Database Studio: the table cannot be edited.
    pub db_no_key: &'static str,
    /// Database Studio: {} changes waiting.
    pub db_pending: &'static str,
    /// Database Studio: {} changes waiting whose row or column went with a
    /// script.
    pub db_left_out: &'static str,
    /// Database Studio: apply the changes.
    pub db_apply: &'static str,
    /// Database Studio: discard the changes.
    pub db_discard: &'static str,
    /// Database Studio: copy the SQL of the changes.
    pub db_copy_sql: &'static str,
    /// Database Studio: {} rows changed.
    pub db_applied: &'static str,
    /// Database Studio: column header.
    pub db_column: &'static str,
    /// Database Studio: column header.
    pub db_type: &'static str,
    /// Database Studio: column header.
    pub db_null: &'static str,
    /// Database Studio: column header.
    pub db_default: &'static str,
    /// Database Studio: column header, foreign key.
    pub db_refers: &'static str,
    /// Database Studio: hover on the key.
    pub db_primary: &'static str,
    /// Database Studio: section.
    pub db_indexes: &'static str,
    /// Database Studio: no index.
    pub db_no_indexes: &'static str,
    /// Database Studio: chip.
    pub db_unique: &'static str,
    /// Database Studio: hint of the sentence for the model.
    pub db_ask_hint: &'static str,
    /// Database Studio: ask the model to write SQL.
    pub db_ask: &'static str,
    /// Database Studio: hint of the SQL editor.
    pub db_sql_hint: &'static str,
    /// Database Studio: run the SQL.
    pub db_run: &'static str,
    /// Database Studio: show the plan.
    pub db_plan: &'static str,
    /// Database Studio: the model explains the SQL.
    pub db_explain: &'static str,
    /// Database Studio: the statements run.
    pub db_history: &'static str,
    /// Database Studio: chip, the statement changes data.
    pub db_risk_writes: &'static str,
    /// Database Studio: {} UPDATE or DELETE.
    pub db_risk_everything: &'static str,
    /// Database Studio: {} DROP or TRUNCATE.
    pub db_risk_destroys: &'static str,
    /// Database Studio: asks before losing data.
    pub db_confirm: &'static str,
    /// Database Studio: run after the warning.
    pub db_run_anyway: &'static str,
    /// Database Studio: cancel.
    pub db_cancel: &'static str,
    /// Database Studio: the model is answering.
    pub db_thinking: &'static str,
    /// Database Studio: the model explains the plan.
    pub db_plan_ai: &'static str,
    /// Database Studio: {} is read whole.
    pub db_full_scan: &'static str,
    /// Database Studio: {} rows, {} time.
    pub db_affected: &'static str,
    /// Database Studio: {} rows, {} time.
    pub db_returned: &'static str,
    /// Database Studio: {} more columns.
    pub db_more_columns: &'static str,
    /// Database Studio: copied.
    pub db_copied: &'static str,
    /// Database Studio: system prompt to write SQL; {} is the engine.
    pub db_ai_write_system: &'static str,
    /// Database Studio: system prompt to explain SQL; {} is the engine.
    pub db_ai_explain_system: &'static str,
    /// Database Studio: system prompt to explain a plan; {} is the engine.
    pub db_ai_plan_system: &'static str,
    /// Guide: Database Studio.
    pub gi_database_studio: &'static str,
    /// Security Scanner: window title.
    pub sc_title: &'static str,
    /// Security Scanner: {} findings, {} files with findings, {} files read.
    pub sc_summary: &'static str,
    /// Security Scanner: what it does.
    pub sc_intro: &'static str,
    /// Security Scanner: the score tile.
    pub sc_score: &'static str,
    /// Security Scanner: severity.
    pub sc_high: &'static str,
    /// Security Scanner: severity.
    pub sc_medium: &'static str,
    /// Security Scanner: severity.
    pub sc_low: &'static str,
    /// Security Scanner: every finding.
    pub sc_all: &'static str,
    /// Security Scanner: the OWASP Top 10 section.
    pub sc_owasp: &'static str,
    /// Security Scanner: hint of the filter.
    pub sc_find: &'static str,
    /// Security Scanner: leave tests out.
    pub sc_hide_tests: &'static str,
    /// Security Scanner: chip on a finding in a test.
    pub sc_in_tests: &'static str,
    /// Security Scanner: nothing found.
    pub sc_none: &'static str,
    /// Security Scanner: {} lines left out.
    pub sc_ignored: &'static str,
    /// Security Scanner: too many files.
    pub sc_cut: &'static str,
    /// Security Scanner: nothing picked.
    pub sc_pick: &'static str,
    /// Security Scanner: section, why and how.
    pub sc_how: &'static str,
    /// Security Scanner: the model explains.
    pub sc_explain_ai: &'static str,
    /// Security Scanner: the model proposes a fix.
    pub sc_fix_ai: &'static str,
    /// Security Scanner: {} first line, {} last line.
    pub sc_proposal: &'static str,
    /// Security Scanner: apply the fix.
    pub sc_apply: &'static str,
    /// Security Scanner: {} file, {} line.
    pub sc_applied: &'static str,
    /// Security Scanner: the file moved since.
    pub sc_changed: &'static str,
    /// Security Scanner: {} has unsaved changes.
    pub sc_unsaved: &'static str,
    /// Security Scanner: save the report as SARIF.
    pub sc_sarif: &'static str,
    /// Security Scanner: hover on SARIF.
    pub sc_sarif_hint: &'static str,
    /// Security Scanner: {} the file written.
    pub sc_saved: &'static str,
    /// Security Scanner: copy the report.
    pub sc_copy_md: &'static str,
    /// Security Scanner: copied.
    pub sc_copied: &'static str,
    /// Security Scanner: hover on a CWE chip.
    pub sc_cwe_hint: &'static str,
    /// Security Scanner: the model is answering.
    pub sc_thinking: &'static str,
    /// Security Scanner: system prompt to explain a finding.
    pub sc_ai_explain_system: &'static str,
    /// Security Scanner: system prompt to fix a finding.
    pub sc_ai_fix_system: &'static str,
    /// Guide: Security Scanner.
    pub gi_security_scanner: &'static str,
    /// Security Scanner: title of the rule sql_injection.
    pub sc_r_sql_injection: &'static str,
    /// Security Scanner: what the rule sql_injection means and how to fix it.
    pub sc_a_sql_injection: &'static str,
    /// Security Scanner: title of the rule command_injection.
    pub sc_r_command_injection: &'static str,
    /// Security Scanner: what the rule command_injection means and how to fix it.
    pub sc_a_command_injection: &'static str,
    /// Security Scanner: title of the rule code_eval.
    pub sc_r_code_eval: &'static str,
    /// Security Scanner: what the rule code_eval means and how to fix it.
    pub sc_a_code_eval: &'static str,
    /// Security Scanner: title of the rule xss.
    pub sc_r_xss: &'static str,
    /// Security Scanner: what the rule xss means and how to fix it.
    pub sc_a_xss: &'static str,
    /// Security Scanner: title of the rule deserialization.
    pub sc_r_deserialization: &'static str,
    /// Security Scanner: what the rule deserialization means and how to fix it.
    pub sc_a_deserialization: &'static str,
    /// Security Scanner: title of the rule weak_hash.
    pub sc_r_weak_hash: &'static str,
    /// Security Scanner: what the rule weak_hash means and how to fix it.
    pub sc_a_weak_hash: &'static str,
    /// Security Scanner: title of the rule weak_cipher.
    pub sc_r_weak_cipher: &'static str,
    /// Security Scanner: what the rule weak_cipher means and how to fix it.
    pub sc_a_weak_cipher: &'static str,
    /// Security Scanner: title of the rule insecure_random.
    pub sc_r_insecure_random: &'static str,
    /// Security Scanner: what the rule insecure_random means and how to fix it.
    pub sc_a_insecure_random: &'static str,
    /// Security Scanner: title of the rule tls_unchecked.
    pub sc_r_tls_unchecked: &'static str,
    /// Security Scanner: what the rule tls_unchecked means and how to fix it.
    pub sc_a_tls_unchecked: &'static str,
    /// Security Scanner: title of the rule debug_on.
    pub sc_r_debug_on: &'static str,
    /// Security Scanner: what the rule debug_on means and how to fix it.
    pub sc_a_debug_on: &'static str,
    /// Security Scanner: title of the rule cors_any.
    pub sc_r_cors_any: &'static str,
    /// Security Scanner: what the rule cors_any means and how to fix it.
    pub sc_a_cors_any: &'static str,
    /// Security Scanner: title of the rule jwt_unchecked.
    pub sc_r_jwt_unchecked: &'static str,
    /// Security Scanner: what the rule jwt_unchecked means and how to fix it.
    pub sc_a_jwt_unchecked: &'static str,
    /// Security Scanner: title of the rule path_traversal.
    pub sc_r_path_traversal: &'static str,
    /// Security Scanner: what the rule path_traversal means and how to fix it.
    pub sc_a_path_traversal: &'static str,
    /// Security Scanner: title of the rule ssrf.
    pub sc_r_ssrf: &'static str,
    /// Security Scanner: what the rule ssrf means and how to fix it.
    pub sc_a_ssrf: &'static str,
    /// Security Scanner: title of the rule open_redirect.
    pub sc_r_open_redirect: &'static str,
    /// Security Scanner: what the rule open_redirect means and how to fix it.
    pub sc_a_open_redirect: &'static str,
    /// Security Scanner: title of the rule xxe.
    pub sc_r_xxe: &'static str,
    /// Security Scanner: what the rule xxe means and how to fix it.
    pub sc_a_xxe: &'static str,
    /// Security Scanner: title of the rule cookie_flags.
    pub sc_r_cookie_flags: &'static str,
    /// Security Scanner: what the rule cookie_flags means and how to fix it.
    pub sc_a_cookie_flags: &'static str,
    /// Security Scanner: title of the rule csrf_off.
    pub sc_r_csrf_off: &'static str,
    /// Security Scanner: what the rule csrf_off means and how to fix it.
    pub sc_a_csrf_off: &'static str,
    /// Security Scanner: title of the rule secret_logged.
    pub sc_r_secret_logged: &'static str,
    /// Security Scanner: what the rule secret_logged means and how to fix it.
    pub sc_a_secret_logged: &'static str,
    /// Security Scanner: title of the rule pipe_to_shell.
    pub sc_r_pipe_to_shell: &'static str,
    /// Security Scanner: what the rule pipe_to_shell means and how to fix it.
    pub sc_a_pipe_to_shell: &'static str,
    /// Security Scanner: title of the rule docker_unpinned.
    pub sc_r_docker_unpinned: &'static str,
    /// Security Scanner: what the rule docker_unpinned means and how to fix it.
    pub sc_a_docker_unpinned: &'static str,
    /// Security Scanner: title of the rule docker_root.
    pub sc_r_docker_root: &'static str,
    /// Security Scanner: what the rule docker_root means and how to fix it.
    pub sc_a_docker_root: &'static str,
    /// Security Scanner: title of the rule world_writable.
    pub sc_r_world_writable: &'static str,
    /// Security Scanner: what the rule world_writable means and how to fix it.
    pub sc_a_world_writable: &'static str,
    /// Security Scanner: title of the rule actions_injection.
    pub sc_r_actions_injection: &'static str,
    /// Security Scanner: what the rule actions_injection means and how to fix it.
    pub sc_a_actions_injection: &'static str,
    /// Security Scanner: title of the rule untrusted_trigger.
    pub sc_r_untrusted_trigger: &'static str,
    /// Security Scanner: what the rule untrusted_trigger means and how to fix it.
    pub sc_a_untrusted_trigger: &'static str,
    /// Security Scanner: title of the rule container_privileged.
    pub sc_r_container_privileged: &'static str,
    /// Security Scanner: what the rule container_privileged means and how to fix it.
    pub sc_a_container_privileged: &'static str,
    /// Security Scanner: title of the rule docker_socket.
    pub sc_r_docker_socket: &'static str,
    /// Security Scanner: what the rule docker_socket means and how to fix it.
    pub sc_a_docker_socket: &'static str,
    /// Security Scanner: title of the rule host_namespace.
    pub sc_r_host_namespace: &'static str,
    /// Security Scanner: what the rule host_namespace means and how to fix it.
    pub sc_a_host_namespace: &'static str,
    /// Security Scanner: title of the rule privilege_escalation.
    pub sc_r_privilege_escalation: &'static str,
    /// Security Scanner: what the rule privilege_escalation means and how to fix it.
    pub sc_a_privilege_escalation: &'static str,
    /// Security Scanner: title of the rule database_port_public.
    pub sc_r_database_port_public: &'static str,
    /// Security Scanner: what the rule database_port_public means and how to fix it.
    pub sc_a_database_port_public: &'static str,
    /// Security Scanner: title of the rule image_unpinned.
    pub sc_r_image_unpinned: &'static str,
    /// Security Scanner: what the rule image_unpinned means and how to fix it.
    pub sc_a_image_unpinned: &'static str,
    /// Security Scanner: title of the rule open_ingress.
    pub sc_r_open_ingress: &'static str,
    /// Security Scanner: what the rule open_ingress means and how to fix it.
    pub sc_a_open_ingress: &'static str,
    /// Security Scanner: title of the rule public_storage.
    pub sc_r_public_storage: &'static str,
    /// Security Scanner: what the rule public_storage means and how to fix it.
    pub sc_a_public_storage: &'static str,
    /// Security Scanner: title of the rule storage_unencrypted.
    pub sc_r_storage_unencrypted: &'static str,
    /// Security Scanner: what the rule storage_unencrypted means and how to fix it.
    pub sc_a_storage_unencrypted: &'static str,
    /// Security Scanner: title of the rule plain_password.
    pub sc_r_plain_password: &'static str,
    /// Security Scanner: what the rule plain_password means and how to fix it.
    pub sc_a_plain_password: &'static str,
    /// Security Scanner: title of the rule actions_write_all.
    pub sc_r_actions_write_all: &'static str,
    /// Security Scanner: what the rule actions_write_all means and how to fix it.
    pub sc_a_actions_write_all: &'static str,
    /// Security Scanner: title of the rule actions_unpinned.
    pub sc_r_actions_unpinned: &'static str,
    /// Security Scanner: what the rule actions_unpinned means and how to fix it.
    pub sc_a_actions_unpinned: &'static str,
    /// Security Scanner: title of the rule actions_secret_echo.
    pub sc_r_actions_secret_echo: &'static str,
    /// Security Scanner: what the rule actions_secret_echo means and how to fix it.
    pub sc_a_actions_secret_echo: &'static str,
    /// Security Scanner: title of the rule untrusted_checkout.
    pub sc_r_untrusted_checkout: &'static str,
    /// Security Scanner: what the rule untrusted_checkout means and how to fix it.
    pub sc_a_untrusted_checkout: &'static str,
    /// Security Scanner: title of the rule hardcoded_secret.
    pub sc_r_hardcoded_secret: &'static str,
    /// Security Scanner: what the rule hardcoded_secret means and how to fix it.
    pub sc_a_hardcoded_secret: &'static str,
    /// Decoder: window title.
    pub dc_title: &'static str,
    /// Decoder: subtitle, {} layers taken off.
    pub dc_layers_count: &'static str,
    /// Decoder: what it does.
    pub dc_intro: &'static str,
    /// Decoder: hint of the input.
    pub dc_input_hint: &'static str,
    /// Decoder: empties the input.
    pub dc_clear: &'static str,
    /// Decoder: label before the encoding buttons.
    pub dc_encode: &'static str,
    /// Decoder: title of the encoded text, {} = way.
    pub dc_encoded: &'static str,
    /// Decoder: title of the layers.
    pub dc_layers: &'static str,
    /// Decoder: nothing decoded.
    pub dc_no_layer: &'static str,
    /// Decoder: a layer of bytes, shown in hexadecimal.
    pub dc_binary: &'static str,
    /// Decoder: puts a text in the input.
    pub dc_use: &'static str,
    /// Decoder: copies a text.
    pub dc_copy: &'static str,
    /// Decoder: message after a copy.
    pub dc_copied: &'static str,
    /// Decoder: title of the token card.
    pub dc_jwt: &'static str,
    /// Decoder: {} = algorithm, {} = bytes of signature.
    pub dc_jwt_alg: &'static str,
    /// Decoder: the header of a token.
    pub dc_jwt_header: &'static str,
    /// Decoder: the claims of a token.
    pub dc_jwt_payload: &'static str,
    /// Decoder: claim exp.
    pub dc_exp: &'static str,
    /// Decoder: claim iat.
    pub dc_iat: &'static str,
    /// Decoder: claim nbf.
    pub dc_nbf: &'static str,
    /// Decoder: nothing wrong in the token.
    pub dc_jwt_ok: &'static str,
    /// Decoder: token without a signature.
    pub dc_w_no_signature: &'static str,
    /// Decoder: expired token, {} = date.
    pub dc_w_expired: &'static str,
    /// Decoder: token valid later, {} = date.
    pub dc_w_not_yet: &'static str,
    /// Decoder: token without exp.
    pub dc_w_no_expiry: &'static str,
    /// Decoder: token signed with a shared secret, {} = algorithm.
    pub dc_w_shared_secret: &'static str,
    /// Decoder: the text looks like a hash of these kinds.
    pub dc_hash_kind: &'static str,
    /// Decoder: a hash made for passwords.
    pub dc_hash_strong: &'static str,
    /// Decoder: a fast hash, wrong for passwords.
    pub dc_hash_weak: &'static str,
    /// Decoder: {} = date behind a number.
    pub dc_timestamp: &'static str,
    /// Decoder: title of the hashes of the input.
    pub dc_hashes: &'static str,
    /// Decoder: the AI button sends the text.
    pub dc_ai_hint: &'static str,
    /// Decoder: instructions given to the model.
    pub dc_ai_system: &'static str,
    /// Guide: the Decoder.
    pub gi_decoder: &'static str,
    /// Web Security Check: window title.
    pub ws_title: &'static str,
    /// Web Security Check: what it does.
    pub ws_intro: &'static str,
    /// Web Security Check: hint of the address.
    pub ws_url_hint: &'static str,
    /// Web Security Check: the button that checks.
    pub ws_check: &'static str,
    /// Web Security Check: while loading.
    pub ws_checking: &'static str,
    /// Web Security Check: {} = why the page could not be loaded.
    pub ws_failed: &'static str,
    /// Web Security Check: {} problems, {} to improve, {} good.
    pub ws_summary: &'static str,
    /// Web Security Check: label of the score.
    pub ws_score: &'static str,
    /// Web Security Check: title of the redirects.
    pub ws_chain: &'static str,
    /// Web Security Check: title of the configuration.
    pub ws_fix_title: &'static str,
    /// Web Security Check: nothing to add to the configuration.
    pub ws_fix_none: &'static str,
    /// Web Security Check: copies the configuration.
    pub ws_copy: &'static str,
    /// Web Security Check: after the configuration is copied.
    pub ws_copied: &'static str,
    /// Web Security Check: the AI button.
    pub ws_ai: &'static str,
    /// Web Security Check: instructions given to the model.
    pub ws_ai_system: &'static str,
    /// Web Security Check: a header is missing.
    pub ws_missing: &'static str,
    /// Web Security Check: {} = the weakness in a header.
    pub ws_weak: &'static str,
    /// Web Security Check: CSP only reported.
    pub ws_report_only: &'static str,
    /// Web Security Check: {} = the flags a cookie lacks.
    pub ws_flags: &'static str,
    /// Web Security Check: {} = what is given away.
    pub ws_disclosed: &'static str,
    /// Web Security Check: {} = a cookie's name.
    pub ws_cookie: &'static str,
    /// Web Security Check: check title.
    pub ws_c_https: &'static str,
    /// Web Security Check: advice.
    pub ws_a_https: &'static str,
    /// Web Security Check: check title.
    pub ws_c_redirect: &'static str,
    /// Web Security Check: advice.
    pub ws_a_redirect: &'static str,
    /// Web Security Check: check title.
    pub ws_c_hsts: &'static str,
    /// Web Security Check: advice.
    pub ws_a_hsts: &'static str,
    /// Web Security Check: check title.
    pub ws_c_csp: &'static str,
    /// Web Security Check: advice.
    pub ws_a_csp: &'static str,
    /// Web Security Check: check title.
    pub ws_c_frame: &'static str,
    /// Web Security Check: advice.
    pub ws_a_frame: &'static str,
    /// Web Security Check: check title.
    pub ws_c_nosniff: &'static str,
    /// Web Security Check: advice.
    pub ws_a_nosniff: &'static str,
    /// Web Security Check: check title.
    pub ws_c_referrer: &'static str,
    /// Web Security Check: advice.
    pub ws_a_referrer: &'static str,
    /// Web Security Check: check title.
    pub ws_c_permissions: &'static str,
    /// Web Security Check: advice.
    pub ws_a_permissions: &'static str,
    /// Web Security Check: check title.
    pub ws_c_isolation: &'static str,
    /// Web Security Check: advice.
    pub ws_a_isolation: &'static str,
    /// Web Security Check: check title.
    pub ws_c_cors: &'static str,
    /// Web Security Check: advice.
    pub ws_a_cors: &'static str,
    /// Web Security Check: check title.
    pub ws_c_cookie: &'static str,
    /// Web Security Check: advice.
    pub ws_a_cookie: &'static str,
    /// Web Security Check: check title.
    pub ws_c_disclosure: &'static str,
    /// Web Security Check: advice.
    pub ws_a_disclosure: &'static str,
    /// Guide: Web Security Check.
    pub gi_web_security: &'static str,
    /// Guide: Game Studio.
    pub gi_game_studio: &'static str,
    /// Guide: the AI tools.
    pub gi_ai_tools: &'static str,
    /// Secret History: title.
    pub sh_title: &'static str,
    /// Secret History: what it does.
    pub sh_intro: &'static str,
    /// Secret History: subtitle; {} secrets, {} commits.
    pub sh_summary: &'static str,
    /// Secret History: the button that reads the history again.
    pub sh_read: &'static str,
    /// Secret History: while the history is read.
    pub sh_reading: &'static str,
    /// Secret History: the history could not be read; {} is why.
    pub sh_failed: &'static str,
    /// Secret History: nothing found; {} commits read.
    pub sh_clean: &'static str,
    /// Secret History: only the most recent {} commits were read.
    pub sh_truncated: &'static str,
    /// Secret History: the filter showing only the secrets deleted from the code.
    pub sh_only_history_filter: &'static str,
    /// Secret History: copies the plan to clean the history.
    pub sh_copy_plan: &'static str,
    /// Secret History: tooltip of the cleanup plan.
    pub sh_copy_plan_help: &'static str,
    /// Secret History: asks the model how to revoke each secret.
    pub sh_ai: &'static str,
    /// Secret History: system prompt of the model.
    pub sh_ai_system: &'static str,
    /// Secret History: tile of the secrets found.
    pub sh_tile_found: &'static str,
    /// Secret History: tile of the secrets only the history holds.
    pub sh_tile_history: &'static str,
    /// Secret History: tile of the secrets of a known format.
    pub sh_tile_sure: &'static str,
    /// Secret History: tile of the commits read.
    pub sh_tile_commits: &'static str,
    /// Secret History: the secret is still in the code.
    pub sh_still_there: &'static str,
    /// Secret History: the secret was deleted from the code but stays in the history.
    pub sh_only_history: &'static str,
    /// Secret History: a possible secret (a password in clear).
    pub sh_maybe: &'static str,
    /// Secret History: the commit; {} hash, {} author, {} when, {} summary.
    pub sh_commit: &'static str,
    /// Secret History: {} other commits added the same line.
    pub sh_again: &'static str,
    /// Threat Model: title.
    pub tm_title: &'static str,
    /// Threat Model: what it does.
    pub tm_intro: &'static str,
    /// Threat Model: subtitle; {} files read, {} routes, {} sensitive files.
    pub tm_summary: &'static str,
    /// A tool that reads a project: no folder is open.
    pub tm_no_folder: &'static str,
    /// Threat Model: the button that reads the project and asks the model.
    pub tm_build: &'static str,
    /// Threat Model: while the project is read.
    pub tm_reading: &'static str,
    /// Threat Model: saves THREAT_MODEL.md.
    pub tm_save: &'static str,
    /// Threat Model: shows what was sent to the model.
    pub tm_show_brief: &'static str,
    /// Threat Model: saved; {} is the path.
    pub tm_saved: &'static str,
    /// Threat Model: could not save; {} is why.
    pub tm_save_failed: &'static str,
    /// Threat Model: the question; {} project name, {} the brief.
    pub tm_question: &'static str,
    /// Threat Model: system prompt of the model.
    pub tm_ai_system: &'static str,
    /// Threat Model: S of STRIDE.
    pub tm_s: &'static str,
    /// Threat Model: what S means.
    pub tm_s_help: &'static str,
    /// Threat Model: T of STRIDE.
    pub tm_t: &'static str,
    /// Threat Model: what T means.
    pub tm_t_help: &'static str,
    /// Threat Model: R of STRIDE.
    pub tm_r: &'static str,
    /// Threat Model: what R means.
    pub tm_r_help: &'static str,
    /// Threat Model: I of STRIDE.
    pub tm_i: &'static str,
    /// Threat Model: what I means.
    pub tm_i_help: &'static str,
    /// Threat Model: D of STRIDE.
    pub tm_d: &'static str,
    /// Threat Model: what D means.
    pub tm_d_help: &'static str,
    /// Threat Model: E of STRIDE.
    pub tm_e: &'static str,
    /// Threat Model: what E means.
    pub tm_e_help: &'static str,
    /// Guide: Secret History.
    pub gi_secret_history: &'static str,
    /// Guide: Threat Model.
    pub gi_threat_model: &'static str,
    /// Dependency Guardian: the button that writes the SBOM.
    pub dg_sbom: &'static str,
    /// Dependency Guardian: what the SBOM is.
    pub dg_sbom_hint: &'static str,
    /// Dependency Guardian: {} = file, {} components, {} vulnerabilities.
    pub dg_sbom_written: &'static str,
    /// Dependency Guardian: {} = file, {} components, written before any check.
    pub dg_sbom_unchecked: &'static str,
    /// Dependency Guardian: {} = file, {} components, written after a check
    /// that got no answer about the vulnerabilities.
    pub dg_sbom_unanswered: &'static str,
    /// Title of Game Studio.
    pub gm_title: &'static str,
    /// What Game Studio does.
    pub gm_intro: &'static str,
    /// While the project is read.
    pub gm_reading: &'static str,
    /// Tab: the game.
    pub gm_game: &'static str,
    /// Tab: the scenes, with their count.
    pub gm_scenes: &'static str,
    /// Tab: the assets, with their count.
    pub gm_assets: &'static str,
    /// Tab: a new game.
    pub gm_new: &'static str,
    /// Tab: the AI as game designer.
    pub gm_designer: &'static str,
    /// How many assets nothing uses.
    pub gm_unused_count: &'static str,
    /// Tile: the engine.
    pub gm_engine: &'static str,
    /// Tile: the language.
    pub gm_language: &'static str,
    /// Tile and list: the scripts.
    pub gm_scripts: &'static str,
    /// Tile: what the images weigh.
    pub gm_images: &'static str,
    /// Tile: what the sounds weigh.
    pub gm_sounds: &'static str,
    /// Tile: what the unused assets weigh.
    pub gm_unused: &'static str,
    /// When the project has too many files to read them all.
    pub gm_cut: &'static str,
    /// Button: run the game.
    pub gm_run: &'static str,
    /// Button: open the game in its engine's editor.
    pub gm_edit: &'static str,
    /// Link to the engine's site.
    pub gm_site: &'static str,
    /// The first scene of the game.
    pub gm_main_scene: &'static str,
    /// The input actions.
    pub gm_actions: &'static str,
    /// When the game declares no input action.
    pub gm_no_actions: &'static str,
    /// When no engine is found.
    pub gm_no_game: &'static str,
    /// When there is no scene.
    pub gm_no_scenes: &'static str,
    /// Button: open the file.
    pub gm_open_file: &'static str,
    /// A node that is another scene.
    pub gm_instance: &'static str,
    /// Kind of asset.
    pub gm_kind_image: &'static str,
    /// Kind of asset.
    pub gm_kind_audio: &'static str,
    /// Kind of asset.
    pub gm_kind_model: &'static str,
    /// Kind of asset.
    pub gm_kind_font: &'static str,
    /// Kind of asset.
    pub gm_kind_map: &'static str,
    /// Filter: only the unused assets.
    pub gm_only_unused: &'static str,
    /// Hint of the asset filter.
    pub gm_find: &'static str,
    /// What unused means.
    pub gm_unused_hint: &'static str,
    /// When no asset is listed.
    pub gm_no_assets: &'static str,
    /// Chip: unused.
    pub gm_unused_chip: &'static str,
    /// An asset the code names.
    pub gm_used_by_code: &'static str,
    /// Button: copy the path.
    pub gm_copy_path: &'static str,
    /// When a picture cannot be shown.
    pub gm_no_preview: &'static str,
    /// Title of the sprite sheet animator.
    pub gm_animator: &'static str,
    /// How to use the animator.
    pub gm_animator_hint: &'static str,
    /// Columns of the sheet.
    pub gm_columns: &'static str,
    /// Rows of the sheet.
    pub gm_rows: &'static str,
    /// Frames per second.
    pub gm_fps: &'static str,
    /// Size of a frame and number of frames.
    pub gm_frame_size: &'static str,
    /// Intro of the new game tab.
    pub gm_new_intro: &'static str,
    /// Field: the name of the game.
    pub gm_name: &'static str,
    /// Field: the folder it goes in.
    pub gm_folder: &'static str,
    /// The folder that will be made.
    pub gm_will_create: &'static str,
    /// Button: create the game.
    pub gm_create: &'static str,
    /// What happens after creation.
    pub gm_new_hint: &'static str,
    /// A game was created: name, engine, folder.
    pub gm_created: &'static str,
    /// A game could not be created: folder, error.
    pub gm_create_failed: &'static str,
    /// Intro of the AI tab.
    pub gm_designer_intro: &'static str,
    /// Field: the mechanic.
    pub gm_mechanic: &'static str,
    /// Hint of the mechanic field.
    pub gm_mechanic_hint: &'static str,
    /// Button: write the mechanic.
    pub gm_write_mechanic: &'static str,
    /// Button: ideas.
    pub gm_ask_ideas: &'static str,
    /// Button: game feel.
    pub gm_ask_feel: &'static str,
    /// Button: level design.
    pub gm_ask_levels: &'static str,
    /// Button: save the code as this file.
    pub gm_save_as: &'static str,
    /// Button: copy the code.
    pub gm_copy_code: &'static str,
    /// The mechanic was saved.
    pub gm_saved: &'static str,
    /// Something was copied.
    pub gm_copied: &'static str,
    /// Title of the terminal that runs the game.
    pub gm_run_task: &'static str,
    /// Title of the terminal that opens the editor.
    pub gm_edit_task: &'static str,
    /// System prompt: write a mechanic.
    pub gm_ai_mechanic_system: &'static str,
    /// Question: engine, language, mechanic, summary.
    pub gm_ai_mechanic_question: &'static str,
    /// System prompt: game designer.
    pub gm_ai_designer_system: &'static str,
    /// Question: ideas for the game.
    pub gm_ai_ideas: &'static str,
    /// Question: game feel.
    pub gm_ai_feel: &'static str,
    /// Question: level design.
    pub gm_ai_levels: &'static str,
    /// No file is open.
    pub ax_no_document: &'static str,
    /// The question asked to explain code.
    pub ax_explain_question: &'static str,
    /// The file is too long to work on whole.
    pub ax_select_first: &'static str,
    /// Instruction: document.
    pub ax_document: &'static str,
    /// Instruction: write tests.
    pub ax_tests: &'static str,
    /// Instruction: make faster.
    pub ax_optimize: &'static str,
    /// Instruction: simplify.
    pub ax_simplify: &'static str,
    /// The project is in no Git repository.
    pub ax_no_repo: &'static str,
    /// System prompt: commit message.
    pub ax_commit_system: &'static str,
    /// Question: recent commits, new files, diff.
    pub ax_commit_question: &'static str,
    /// The commit message was written.
    pub ax_commit_written: &'static str,
    /// Tooltip of the button that writes the commit message.
    pub ax_commit_button: &'static str,
    /// System prompt: shell command.
    pub ax_shell_system: &'static str,
    /// Question: system, shell, folder, wish.
    pub ax_shell_question: &'static str,
    /// System prompt: explain the terminal.
    pub ax_terminal_system: &'static str,
    /// Question: system, shell, output.
    pub ax_terminal_question: &'static str,
    /// The terminal shows nothing.
    pub ax_terminal_empty: &'static str,
    /// System prompt: review.
    pub ax_review_system: &'static str,
    /// Question: base, diff.
    pub ax_review_question: &'static str,
    /// The diff could not be read: base, error.
    pub ax_review_failed: &'static str,
    /// No change since the base.
    pub ax_review_nothing: &'static str,
    /// The selection of a file.
    pub ax_selection_of: &'static str,
    /// System prompt: translate code.
    pub ax_translate_system: &'static str,
    /// Question: from, to, code.
    pub ax_translate_question: &'static str,
    /// Risk.
    pub ax_risk_delete: &'static str,
    /// Risk.
    pub ax_risk_admin: &'static str,
    /// Risk.
    pub ax_risk_discard: &'static str,
    /// Risk.
    pub ax_risk_force: &'static str,
    /// Risk.
    pub ax_risk_download: &'static str,
    /// Risk.
    pub ax_risk_disk: &'static str,
    /// Risk.
    pub ax_risk_rights: &'static str,
    /// Risk.
    pub ax_risk_data: &'static str,
    /// Risk.
    pub ax_risk_kill: &'static str,
    /// Title.
    pub ax_shell_title: &'static str,
    /// Intro.
    pub ax_shell_intro: &'static str,
    /// Hint.
    pub ax_shell_hint: &'static str,
    /// Button.
    pub ax_shell_ask: &'static str,
    /// Button.
    pub ax_explain_terminal: &'static str,
    /// Tooltip.
    pub ax_explain_terminal_help: &'static str,
    /// Label.
    pub ax_shell_command: &'static str,
    /// No risk found.
    pub ax_no_risk: &'static str,
    /// Checkbox.
    pub ax_confirm: &'static str,
    /// Button.
    pub ax_type_in: &'static str,
    /// Tooltip.
    pub ax_type_in_help: &'static str,
    /// Button.
    pub ax_run: &'static str,
    /// Button.
    pub ax_copy: &'static str,
    /// Title.
    pub ax_terminal_title: &'static str,
    /// Title.
    pub ax_review_title: &'static str,
    /// Intro.
    pub ax_review_intro: &'static str,
    /// Label.
    pub ax_review_base: &'static str,
    /// Tooltip.
    pub ax_review_base_help: &'static str,
    /// Button.
    pub ax_review_ask: &'static str,
    /// Subtitle: files, added, removed.
    pub ax_review_sent: &'static str,
    /// The files whose changes were sent whole, and how many there are.
    pub sent_files: &'static str,
    /// Over what went for a suggestion as one types: how many pieces.
    pub sent_inline: &'static str,
    /// Over the text a tool sent to the model, folded.
    pub sent_text: &'static str,
    /// A file, and what is said of it.
    pub sent_row: &'static str,
    /// The lines sent of a file, and how many it has.
    pub sent_lines: &'static str,
    /// Only the name of the file was sent.
    pub sent_name: &'static str,
    /// Why a file was sent: it changed.
    pub sent_changed: &'static str,
    /// Why a file was not: a tool writes it.
    pub sent_generated: &'static str,
    /// Why a file was not: it is private.
    pub sent_private: &'static str,
    /// Lines are missing from what was sent.
    pub sent_short: &'static str,
    /// The start of a long text was sent alone.
    pub sent_cut: &'static str,
    /// How many pieces went with a question.
    pub sent_parts: &'static str,
    /// Why a piece was sent: it is around the lines.
    pub sent_around: &'static str,
    /// Why a piece was sent: the lines use it.
    pub sent_used: &'static str,
    /// Why a piece was sent: problems reported in the lines.
    pub sent_reported: &'static str,
    /// Why a piece was sent: the memory of the project about this file.
    pub sent_remembered: &'static str,
    /// Why a file was sent: the rules of the project for the AI.
    pub sent_rules: &'static str,
    /// Why a piece was sent: the person joined it to the question.
    pub sent_joined: &'static str,
    /// The title of what went with a question to the assistant: how many
    /// pieces.
    pub sent_asked: &'static str,
    /// The lines chosen are longer than what the model takes: how long, how
    /// much it takes.
    pub sent_too_long: &'static str,
    /// Under an answer: the files it names that the project has not.
    pub cited_none: &'static str,
    /// Under an answer: a file it names, the line, how many the file has.
    pub cited_past: &'static str,
    /// Findings and how many are serious.
    pub ax_review_found: &'static str,
    /// Severity.
    pub ax_high: &'static str,
    /// Severity.
    pub ax_medium: &'static str,
    /// Severity.
    pub ax_low: &'static str,
    /// Title.
    pub ax_translate_title: &'static str,
    /// Intro.
    pub ax_translate_intro: &'static str,
    /// Label.
    pub ax_translate_to: &'static str,
    /// Button.
    pub ax_translate_ask: &'static str,
    /// Button.
    pub ax_open_new_tab: &'static str,
    /// Guide: Repo Weight.
    pub gi_repo_weight: &'static str,
    /// Changelog Writer: why the minor goes up.
    pub cw_minor: &'static str,
    /// Changelog Writer: why the patch goes up.
    pub cw_patch: &'static str,
    /// Changelog Writer: option, the hashes of the commits.
    pub cw_hashes: &'static str,
    /// Changelog Writer: option, who took part.
    pub cw_authors: &'static str,
    /// Changelog Writer: copy the Markdown.
    pub cw_copy: &'static str,
    /// Changelog Writer: the Markdown was copied.
    pub cw_copied: &'static str,
    /// Changelog Writer: add the release to CHANGELOG.md.
    pub cw_write: &'static str,
    /// Changelog Writer: CHANGELOG.md was updated with version {}.
    pub cw_written: &'static str,
    /// Changelog Writer: heading of the Markdown.
    pub cw_preview: &'static str,
    /// Changelog Writer: heading of the commits, ticked when kept.
    pub cw_commits: &'static str,
    /// Changelog Writer: section, what breaks.
    pub cw_breaking: &'static str,
    /// Changelog Writer: section, added.
    pub cw_added: &'static str,
    /// Changelog Writer: section, fixed.
    pub cw_fixed: &'static str,
    /// Changelog Writer: section, performance.
    pub cw_performance: &'static str,
    /// Changelog Writer: section, changed.
    pub cw_changed: &'static str,
    /// Changelog Writer: section, removed.
    pub cw_removed: &'static str,
    /// Changelog Writer: section, security.
    pub cw_security: &'static str,
    /// Changelog Writer: section, deprecated.
    pub cw_deprecated: &'static str,
    /// Changelog Writer: section, documentation.
    pub cw_documentation: &'static str,
    /// Changelog Writer: section, dependencies.
    pub cw_dependencies: &'static str,
    /// Changelog Writer: section, maintenance (left out by default).
    pub cw_maintenance: &'static str,
    /// Changelog Writer, the release: the button that goes to the next step.
    pub nv_open: &'static str,
    /// Changelog Writer, the release: the button that goes back to the notes.
    pub nv_back: &'static str,
    /// Changelog Writer, the release: the number of now, then the next one.
    pub nv_from_to: &'static str,
    /// Changelog Writer, the release: what the step does.
    pub nv_intro: &'static str,
    /// Changelog Writer, the release: above the files that say a version.
    pub nv_files: &'static str,
    /// Changelog Writer, the release: above the files that follow.
    pub nv_also: &'static str,
    /// Changelog Writer, the release: how many lines of a file change.
    pub nv_lines: &'static str,
    /// Changelog Writer, the release: what changes in CHANGELOG.md.
    pub nv_notes: &'static str,
    /// Changelog Writer, the release: CHANGELOG.md has the release already.
    pub nv_notes_there: &'static str,
    /// Changelog Writer, the release: no file says a version.
    pub nv_no_file: &'static str,
    /// Changelog Writer, the release: the files say the next version already.
    pub nv_same: &'static str,
    /// Changelog Writer, the release: above the files that say it already, not committed yet.
    pub nv_already: &'static str,
    /// Changelog Writer, the release: the version typed is no number to put in files.
    pub nv_no_number: &'static str,
    /// Changelog Writer, the release: the label of the message of the commit.
    pub nv_message: &'static str,
    /// Changelog Writer, the release: the message proposed for the commit.
    pub nv_commit: &'static str,
    /// Changelog Writer, the release: the button that does it all.
    pub nv_go: &'static str,
    /// Changelog Writer, the release: the button that only writes the files.
    pub nv_only_files: &'static str,
    /// Changelog Writer, the release: why not: the tag exists.
    pub nv_taken: &'static str,
    /// Changelog Writer, the release: why not: Git refuses this name.
    pub nv_bad_tag: &'static str,
    /// Changelog Writer, the release: why not: Git is in the middle of something.
    pub nv_operation: &'static str,
    /// Changelog Writer, the release: why not: a file has changes that are not of the release.
    pub nv_changed: &'static str,
    /// Changelog Writer, the release: other files with changes.
    pub nv_others: &'static str,
    /// Changelog Writer, the release: the branch is behind the one it follows.
    pub nv_behind: &'static str,
    /// Changelog Writer, the release: a project this step does not work for.
    pub nv_not_here: &'static str,
    /// Changelog Writer, the release: several files were changed.
    pub nv_written_many: &'static str,
    /// Changelog Writer, the release: a file changed since it was read.
    pub nv_moved: &'static str,
    /// Changelog Writer, the release: the release is committed and tagged.
    pub nv_ready: &'static str,
    /// Changelog Writer, the release: Git refused the commit.
    pub nv_no_commit: &'static str,
    /// Changelog Writer, the release: Git refused the tag.
    pub nv_no_tag: &'static str,
    /// Changelog Writer, the release: the button that sends the branch and the tag.
    pub nv_send: &'static str,
    /// Changelog Writer, the release: the question before it is sent.
    pub nv_send_ask: &'static str,
    /// Changelog Writer, the release: the button that sends for good.
    pub nv_send_yes: &'static str,
    /// Changelog Writer, the release: both were sent.
    pub nv_sent: &'static str,
    /// Changelog Writer, the release: no remote to send it to.
    pub nv_no_remote: &'static str,
    /// Changelog Writer, the release: the way to the page of the last one.
    pub nv_page_of: &'static str,
    /// Changelog Writer, the release: the project is on no server with such pages.
    pub nv_page_nowhere: &'static str,
    /// Changelog Writer, the release: the software of the server is not known.
    pub nv_page_unknown: &'static str,
    /// Changelog Writer, the release: the way to its page on the server.
    pub nv_page_look: &'static str,
    /// Changelog Writer, the release: the server has not the tag.
    pub nv_page_no_tag: &'static str,
    /// Changelog Writer, the release: there is a page already.
    pub nv_page_there: &'static str,
    /// Changelog Writer, the release: opens the page in the browser.
    pub nv_page_see: &'static str,
    /// Changelog Writer, the release: an account is needed to make the page.
    pub nv_page_account: &'static str,
    /// Changelog Writer, the release: the title of the page.
    pub nv_page_title: &'static str,
    /// Changelog Writer, the release: the box of an early release.
    pub nv_page_early: &'static str,
    /// Changelog Writer, the release: above the notes of the page.
    pub nv_page_notes: &'static str,
    /// Changelog Writer, the release: the changelog has no notes for this one.
    pub nv_page_no_notes: &'static str,
    /// Changelog Writer, the release: the question before the page: tag, project, server, account.
    pub nv_page_ask: &'static str,
    /// Changelog Writer, the release: makes the page.
    pub nv_page_yes: &'static str,
    /// Changelog Writer, the release: the page was made.
    pub nv_page_made: &'static str,
    /// Changelog Writer, the release: the server refused the page.
    pub nv_page_refused: &'static str,
    /// Changelog Writer, the release: joins a file to the page.
    pub nv_page_join: &'static str,
    /// Changelog Writer, the release: leaves this file out of the page.
    pub nv_page_leave_out: &'static str,
    /// Changelog Writer, the release: a file that holds keys is not published.
    pub nv_page_private: &'static str,
    /// Changelog Writer, the release: nothing to join there.
    pub nv_page_empty: &'static str,
    /// Changelog Writer, the release: whether the list of the prints of the
    /// files goes with them: its name.
    pub nv_page_list: &'static str,
    /// Changelog Writer, the release: whether this list is signed: the key.
    pub nv_page_sign: &'static str,
    /// Changelog Writer, the release: whether this file goes too, that says
    /// where the others come from.
    pub nv_page_origin: &'static str,
    /// Changelog Writer, the release: before what others will read of the
    /// commands and the tools.
    pub nv_page_origin_shown: &'static str,
    /// Changelog Writer, the release: the files whose making nobody saw.
    pub nv_page_origin_without: &'static str,
    /// Changelog Writer, the release: the making of the files is looked for.
    pub nv_page_tracing: &'static str,
    /// Changelog Writer, the release: the step and the commit that made a
    /// file.
    pub nv_page_from: &'static str,
    /// Changelog Writer, the release: the step and the commit that made a
    /// file, not the one of this tag.
    pub nv_page_from_other: &'static str,
    /// Changelog Writer, the release: the step that made a file, at a commit
    /// nobody knows.
    pub nv_page_from_unknown: &'static str,
    /// Changelog Writer, the release: how many files were not in the commit.
    pub nv_page_from_more: &'static str,
    /// Changelog Writer, the release: the print of a file being made, how much
    /// of it was read, and its size.
    pub nv_page_reading: &'static str,
    /// Changelog Writer, the release: this list is being signed.
    pub nv_page_signing: &'static str,
    /// Changelog Writer, the release: the list could not be signed: why.
    pub nv_page_unsigned: &'static str,
    /// Changelog Writer, the release: the program that signs is not here.
    pub nv_page_no_program: &'static str,
    /// Changelog Writer, the release: the person stopped the sending.
    pub nv_page_stopped: &'static str,
    /// Changelog Writer, the release: a file, how much of it was sent, how much there is.
    pub nv_page_sending: &'static str,
    /// Changelog Writer, the release: a file did not arrive, then why.
    pub nv_page_not_arrived: &'static str,
    /// Changelog Writer, the release: the server refuses a file.
    pub nv_page_file_refused: &'static str,
    /// Changelog Writer, the release: the server says that a file is too large.
    pub nv_page_file_big: &'static str,
    /// Changelog Writer, the release: what stays on the server after a failure.
    pub nv_page_left: &'static str,
    /// Changelog Writer, the release: a file cannot be read any more.
    pub nv_page_no_file: &'static str,
    /// Changelog Writer, the packages: the page of the release, rather than its packages.
    pub pk_page: &'static str,
    /// Changelog Writer, the packages: its packages, rather than its page.
    pub pk_tab: &'static str,
    /// Changelog Writer, the packages: above the packages it gives to others.
    pub pk_intro: &'static str,
    /// Changelog Writer, the packages: the files are not those of this tag.
    pub pk_elsewhere: &'static str,
    /// Changelog Writer, the packages: files that Git does not have would leave too.
    pub pk_changed: &'static str,
    /// Changelog Writer, the packages: reads the project again.
    pub pk_again: &'static str,
    /// Changelog Writer, the packages: shows the files that would leave, without sending them.
    pub pk_see: &'static str,
    /// Changelog Writer, the packages: what this does.
    pub pk_see_hint: &'static str,
    /// Changelog Writer, the packages: this package is being made ready.
    pub pk_making: &'static str,
    /// Changelog Writer, the packages: its packages are ready to be looked at.
    pub pk_ready: &'static str,
    /// Changelog Writer, the packages: the person stopped the making.
    pub pk_stopped: &'static str,
    /// Changelog Writer, the packages: this package is not ready, and why.
    pub pk_not_ready: &'static str,
    /// Changelog Writer, the packages: what was made says this name and this version instead.
    pub pk_other: &'static str,
    /// Changelog Writer, the packages: this is not the address of a registry.
    pub pk_nowhere: &'static str,
    /// Changelog Writer, the packages: how many files an archive has, and their size.
    pub pk_files: &'static str,
    /// Changelog Writer, the packages: this file stops the package.
    pub pk_private: &'static str,
    /// Changelog Writer, the packages: a secret seems to be in this file, at this line.
    pub pk_secret: &'static str,
    /// Changelog Writer, the packages: a package, and where it goes.
    pub pk_one: &'static str,
    /// Changelog Writer, the packages: the question before these are published.
    pub pk_ask: &'static str,
    /// Changelog Writer, the packages: publishes them.
    pub pk_yes: &'static str,
    /// Changelog Writer, the packages: the name of the terminal that publishes this release.
    pub pk_run: &'static str,
    /// Changelog Writer, the packages: the terminal of this name goes on with it.
    pub pk_sent: &'static str,
    /// The guide: Visual Pipeline.
    pub gi_pipeline: &'static str,
    /// The guide: Merge Requests.
    pub gi_reviews: &'static str,
    /// The guide: Team.
    pub gi_team: &'static str,
    /// The guide on Regex Lab.
    pub gi_regex: &'static str,
    /// The guide on the HTTP client.
    pub gi_http: &'static str,
    /// The guide on Code Tours.
    pub gi_tours: &'static str,
    /// Guide: the Performance Observatory.
    pub gi_observatory: &'static str,
    /// Guide: Build Flow.
    pub gi_build_flow: &'static str,
    /// Guide: Build Center.
    pub gi_build_center: &'static str,
    /// Guide: the development container.
    pub gi_container: &'static str,
    /// Guide: Parallel Workspaces.
    pub gi_workspaces: &'static str,
    /// Guide: Knowledge Map.
    pub gi_knowledge: &'static str,
    /// Guide: Log Lens.
    pub gi_log_lens: &'static str,
    /// Guide: Data Viewer.
    pub gi_data_viewer: &'static str,
    /// Guide: Env Inspector.
    pub gi_env_inspector: &'static str,
    /// The guide: the Work Journal.
    pub gi_work_journal: &'static str,
    /// The guide: the Code Playground.
    pub gi_code_playground: &'static str,
    /// Guide: Unicode Guard.
    pub gi_unicode_guard: &'static str,
    /// Guide: Test Radar.
    pub gi_test_radar: &'static str,
    /// Guide: Color Studio.
    pub gi_color_studio: &'static str,
    /// Guide: Changelog Writer.
    pub gi_changelog_writer: &'static str,
    /// The guide: Code Radar.
    pub gi_radar: &'static str,
    /// The two texts compared are the same.
    pub tl_same: &'static str,
    /// Label: local history.
    pub l_local_history: &'static str,
    /// Description: local history.
    pub d_local_history: &'static str,
    /// Open Recent, when nothing was opened yet.
    pub no_recent: &'static str,
    /// Before a recent folder in Open Recent.
    pub recent_folder: &'static str,
    /// Before a recent file in Open Recent.
    pub recent_file: &'static str,
    /// The last line of Open Recent: empties the list.
    pub forget_recent: &'static str,
    /// Beside a command of the palette chosen lately.
    pub recently_used: &'static str,
    /// Copy with Colors done.
    pub copied_with_colors: &'static str,
    /// Copy with Colors failed; {} is the reason.
    pub copy_colors_failed: &'static str,
    /// Copy as Markdown Code Block done; {} is the language of the fence.
    pub copied_as_markdown: &'static str,
    /// Split into Lines found no list to split.
    pub split_nothing: &'static str,
    /// Encode or decode with nothing selected.
    pub enc_select_first: &'static str,
    /// Hint of the palette of the ways to encode.
    pub enc_as_hint: &'static str,
    /// The selection encoded; {} is the way.
    pub enc_done: &'static str,
    /// Escape String or Unescape String done; {} is how many selections changed.
    pub esc_done: &'static str,
    /// Unescape String found no escape in the selection.
    pub esc_nothing: &'static str,
    /// Sum Selection done; {} is how many numbers, then the sum, the mean, the smallest and the largest.
    pub sum_done: &'static str,
    /// Sum Selection found no number.
    pub sum_nothing: &'static str,
    /// Straighten Quotes done; {} is how many characters changed.
    pub straighten_done: &'static str,
    /// Straighten Quotes found nothing to change.
    pub straighten_nothing: &'static str,
    /// Remove Brackets found no pair around the caret.
    pub brackets_nothing: &'static str,
    /// After Wrap with Tag: how to rename it.
    pub tag_wrapped: &'static str,
    /// Remove Tag or Go to Matching Tag found no element.
    pub tag_nothing: &'static str,
    /// A path was copied; {} is what was copied.
    pub path_copied: &'static str,
    /// Copy Path: the file was never saved.
    pub path_none: &'static str,
    /// Sort Lines by Column: every row has the same value there.
    pub sort_column_same: &'static str,
    /// Align or Shrink Columns: the lines have no columns.
    pub columns_nothing: &'static str,
    /// Shown when the caret is in no Markdown table.
    pub markdown_table_nothing: &'static str,
    /// Shown when the only column of a Markdown table would be deleted.
    pub table_last_column: &'static str,
    /// Shown when a column of a Markdown table would move past the edge.
    pub table_column_edge: &'static str,
    /// No task on the lines of the caret or of the selection.
    pub markdown_no_task: &'static str,
    /// The hint over the box of a task in the Markdown preview.
    pub markdown_tick_task: &'static str,
    /// No numbered list around the caret.
    pub markdown_no_numbered_list: &'static str,
    /// No title on the lines of the caret or of the selection.
    pub markdown_no_heading: &'static str,
    /// A title is already at the first or the sixth level.
    pub markdown_heading_edge: &'static str,
    /// Hover text of the number of a footnote in the preview.
    pub markdown_footnote_text: &'static str,
    /// Hover text of the arrow back from a footnote in the preview.
    pub markdown_footnote_back: &'static str,
    /// A link of Markdown leads to a file that is not there.
    pub md_link_no_file: &'static str,
    /// A link of Markdown leads to a title this document does not have.
    pub md_link_no_title: &'static str,
    /// A link of Markdown leads to a title another document does not have.
    pub md_link_no_title_in: &'static str,
    /// A fix of a broken link: another address. {}: the address.
    pub md_link_fix_use: &'static str,
    /// A fix of a broken link: makes the file. {}: the file.
    pub md_link_fix_create: &'static str,
    /// Said once the file a link leads to is made.
    pub md_link_created: &'static str,
    /// Said once the Markdown links to a renamed file are changed: {} links, in {} files.
    pub md_links_moved: &'static str,
    /// Links of Markdown: No link was found to a file that moved, among the files read.
    pub md_links_none_moved: &'static str,
    pub md_links_following: &'static str,
    /// A Markdown title renamed: the links written again, and in how many files.
    pub md_title_renamed: &'static str,
    /// The selection decoded; {} is the way found.
    pub dec_done: &'static str,
    /// Nothing to decode.
    pub dec_nothing: &'static str,
    /// Hint of the palette of the values to insert.
    pub iv_hint: &'static str,
    /// A value to insert: the date.
    pub iv_date: &'static str,
    /// A value to insert: the date and time, ISO 8601.
    pub iv_datetime: &'static str,
    /// A value to insert: the time.
    pub iv_time: &'static str,
    /// A value to insert: a Unix timestamp in seconds.
    pub iv_unix: &'static str,
    /// A value to insert: a Unix timestamp in milliseconds.
    pub iv_unix_ms: &'static str,
    /// A value to insert: a random colour.
    pub iv_color: &'static str,
    /// A value to insert: placeholder text.
    pub iv_lorem: &'static str,
    /// Insert Value: numbers, one for each caret.
    pub iv_numbers: &'static str,
    pub iv_letters: &'static str,
    pub copy_appended: &'static str,
    pub new_from_selection_none: &'static str,
    /// Rewrap found no comment or paragraph.
    pub rewrap_nothing: &'static str,
    /// Calculate found no calculation.
    pub calc_nothing: &'static str,
    /// Align: no `=`, `=>`, `:=` or `:` on two lines to align on.
    pub align_nothing: &'static str,
    /// Align: the lines were aligned already.
    pub align_already: &'static str,
    /// Filter lines: no search to filter with.
    pub filter_no_search: &'static str,
    /// Filter lines: no line would change.
    pub filter_nothing: &'static str,
    /// Filter lines: lines kept, then removed.
    pub filter_done: &'static str,
    /// Remove blank lines: how many were removed.
    pub blank_removed: &'static str,
    /// Remove blank lines: there were none.
    pub blank_none: &'static str,
    /// Toggle value: nothing to toggle at the caret.
    pub toggle_nothing: &'static str,
    /// Convert number: no whole number at the caret.
    pub base_nothing: &'static str,
    /// Convert number: the value in every base.
    pub base_done: &'static str,
    /// Toggle Quotes found no string at the caret.
    pub quotes_none: &'static str,
    /// The language has one kind of quote for strings.
    pub quotes_not_here: &'static str,
    /// The link to the lines was copied: {} the link.
    pub rl_copied: &'static str,
    /// The lines were opened on the site: {} the link.
    pub rl_opened: &'static str,
    /// The document has no file.
    pub rl_no_file: &'static str,
    /// The file is in no Git repository.
    pub rl_no_repo: &'static str,
    /// The repository has no remote on a known site.
    pub rl_no_remote: &'static str,
    /// The repository has no commit yet.
    pub rl_no_commit: &'static str,
    /// The file differs from the commit of the link.
    pub rl_changed: &'static str,
    /// The commit of the link is on no remote branch.
    pub rl_unpushed: &'static str,
    /// The keys of the JSON were sorted.
    pub json_sorted: &'static str,
    /// The keys of the JSON were in order already.
    pub json_sort_already: &'static str,
    /// The JSON holds comments: its keys are not sorted.
    pub json_sort_comments: &'static str,
    /// The setting of Control+wheel over the editor.
    pub l_mouse_wheel_zoom: &'static str,
    /// What it does.
    pub d_mouse_wheel_zoom: &'static str,
    /// Setting: count the words.
    pub l_word_count: &'static str,
    /// Setting: count the words, described.
    pub d_word_count: &'static str,
    /// The words of the document, in the status bar.
    pub wc_words: &'static str,
    /// A single word in the document.
    pub wc_one_word: &'static str,
    /// The words of the selection and of the document.
    pub wc_some_words: &'static str,
    /// Hover of the word count: words, characters, without spaces, lines, paragraphs, minutes.
    pub wc_tip: &'static str,
    /// Said when the text of the editor changes size; {} is the size in points.
    pub editor_font_size_now: &'static str,
    /// The setting of the files opened read only.
    pub l_read_only_files: &'static str,
    /// What it does.
    pub d_read_only_files: &'static str,
    /// Said when a file becomes read only; {} is its name.
    pub read_only_on: &'static str,
    /// Said when a file becomes editable again; {} is its name.
    pub read_only_off: &'static str,
    /// Said when a change of a read-only file is refused; {} is its name.
    pub read_only_refused: &'static str,
    /// The status bar item of a read-only file.
    pub read_only_badge: &'static str,
    /// The tooltip of the status bar item: what a click does.
    pub read_only_tip: &'static str,
    /// The tooltip of the status bar lock of an editable file.
    pub read_only_editable_tip: &'static str,
    /// Label: a Neovim already running.
    pub l_nvim_server: &'static str,
    /// Description: a Neovim already running.
    pub d_nvim_server: &'static str,
    /// Label: Neovim inside WSL.
    pub l_nvim_wsl: &'static str,
    /// Description: Neovim inside WSL.
    pub d_nvim_wsl: &'static str,
    /// Neovim asked VYRON to come to the front, or the theme changed.
    pub nvim_remote: &'static str,
    /// Preferences: the program found.
    pub nvim_found: &'static str,
    /// Preferences: no program found.
    pub nvim_missing: &'static str,
    /// Preferences: the Neovide variables followed.
    pub nvim_variables: &'static str,
    /// Extensions: Who made it.
    pub ext_by: &'static str,
    /// Extensions: Signed by its author: the key.
    pub ext_sign_key: &'static str,
    /// Extensions: It comes with VYRON, or from its catalog.
    pub ext_sign_vyron: &'static str,
    /// Extensions: Nobody signed it.
    pub ext_sign_none: &'static str,
    /// Extensions: What a signature proves, before installing.
    pub ext_sign_key_lead: &'static str,
    /// Extensions: What no signature means, before installing.
    pub ext_sign_none_lead: &'static str,
    /// Extensions: Its files are not those that were signed.
    pub ext_sign_changed: &'static str,
    /// Extensions: Its signature cannot be read: why.
    pub ext_sign_unread: &'static str,
    /// Extensions: Its signature is for a newer VYRON.
    pub ext_sign_format: &'static str,
    /// Extensions: Refused, it is from another author: the name.
    pub ext_other_title: &'static str,
    /// Extensions: Why it is refused.
    pub ext_other_lead: &'static str,
    /// Extensions: Who answers for the one installed.
    pub ext_other_there: &'static str,
    /// Extensions: Who answers for the one refused.
    pub ext_other_new: &'static str,
    /// Extensions: How to take it all the same.
    pub ext_other_how: &'static str,
    /// Extensions: One of them has a newer version: its name, the version.
    pub ext_newer_one: &'static str,
    /// Extensions: Several of them have a newer version: how many.
    pub ext_newer_many: &'static str,
    /// Extensions: The name of their view, when one has a newer version.
    pub ext_badge_one: &'static str,
    /// Extensions: The name of their view, when several do: how many.
    pub ext_badge_many: &'static str,
    /// Extensions: One was taken back from the catalog: its name, why.
    pub ext_back_one: &'static str,
    /// Extensions: Several were: how many.
    pub ext_back_many: &'static str,
    /// Extensions: In the card of one, and before it is installed: why.
    pub ext_back_card: &'static str,
    /// Extensions: The name of their view, when some were: how many.
    pub ext_back_badge: &'static str,
    /// Extensions: One was not updated: its name, why, the version that stays.
    pub ext_update_error: &'static str,
    /// Extensions: Asks before an update: the name.
    pub ext_ask_update: &'static str,
    /// Extensions: The version there, and the new one.
    pub ext_ask_versions: &'static str,
    /// Extensions: Above the permissions of one that is installed.
    pub ext_ask_all: &'static str,
    /// Extensions: Before the permissions a newer version asks for besides.
    pub ext_ask_more: &'static str,
    /// Extensions: Before those it was given already.
    pub ext_ask_had: &'static str,
    /// Extensions: The categories of the catalog: what is seen, what works on the text, what joins VYRON to something else.
    pub ext_categories: [&'static str; 3],
    /// Extensions: The other extensions an extension needs: a list, as in “nora.lists >=1.2”.
    pub ext_needs: &'static str,
    /// Extensions: Something it needs is not there: name, versions.
    pub ext_need_absent: &'static str,
    /// Extensions: It is there in another version: name, the version there, the versions needed.
    pub ext_need_version: &'static str,
    /// Extensions: It is there and turned off: name.
    pub ext_need_off: &'static str,
    /// Extensions: Two or more need each other: their names, from the first to the first.
    pub ext_need_loop: &'static str,
    /// Extensions: The window that says an extension was not installed for what it needs: name.
    pub ext_need_title: &'static str,
    /// Extensions: The same, of one that is there in another version: name.
    pub ext_need_update: &'static str,
    /// Extensions: What it says first.
    pub ext_need_lead: &'static str,
    /// Extensions: What to do, when none of them is in a catalog read here.
    pub ext_need_how: &'static str,
    /// Extensions: The button that installs one it needs, then comes back to it: name, version.
    pub ext_need_install: &'static str,
    /// Extensions: In the question before an extension is removed: those that need it.
    pub ext_uninstall_needed: &'static str,
    /// Extensions: An extension that asks for nothing.
    pub ext_no_permission: &'static str,
    /// Extensions: Asks before installing: the name.
    pub ext_ask_title: &'static str,
    /// Extensions: What it will run in.
    pub ext_ask_lead: &'static str,
    /// Extensions: Grants the permissions and installs.
    pub ext_allow: &'static str,
    /// Extensions: Installed: name, version.
    pub ext_done_installed: &'static str,
    /// Extensions: Updated: name, from, to.
    pub ext_done_updated: &'static str,
    /// Extensions: Removed: name.
    pub ext_done_removed: &'static str,
    /// Extensions: It cannot be installed: why.
    pub ext_install_error: &'static str,
    /// Extensions: A command failed: name, why.
    pub ext_run_error: &'static str,
    /// Extensions: It worked too long.
    pub ext_too_long: &'static str,
    /// Extensions: It asked for too much memory.
    pub ext_too_much_memory: &'static str,
    /// Extensions: It answered without a permission: which.
    pub ext_refused: &'static str,
    /// Extensions: It stopped on an error.
    pub ext_crashed: &'static str,
    /// Extensions: Its module cannot run.
    pub ext_invalid: &'static str,
    /// Extensions: The document changed while it worked: name.
    pub ext_changed: &'static str,
    /// Extensions: A command works, for longer than a moment: name.
    pub ext_working: &'static str,
    /// Extensions: Another command of an extension runs: name.
    pub ext_busy: &'static str,
    /// Extensions: A folder of extensions that is not loaded: why.
    pub ext_broken: &'static str,
    /// Extensions: The title of the catalog online.
    pub ext_online: &'static str,
    /// Extensions: The button that reads the catalog online.
    pub ext_online_look: &'static str,
    /// Extensions: Where the catalog online is, its host, and what is sent.
    pub ext_online_hint: &'static str,
    /// Extensions: The catalog online being read.
    pub ext_online_reading: &'static str,
    /// Extensions: The catalog online could not be read: why.
    pub ext_online_error: &'static str,
    /// Extensions: The catalog online has nothing that is not already here.
    pub ext_online_none: &'static str,
    /// Extensions: An extension of the catalog online being downloaded and
    /// checked.
    pub ext_online_downloading: &'static str,
    /// Extensions: An extension online made for a later interface: its
    /// version.
    pub ext_online_update_vyron: &'static str,
    /// Extensions: An extension online made for an interface this VYRON no
    /// longer runs: its version.
    pub ext_online_too_old: &'static str,
    /// What is said above the address of a catalog to add.
    pub ext_cat_lead: &'static str,
    /// Where the address of a catalog is typed.
    pub ext_cat_address: &'static str,
    /// Adds the catalog typed.
    pub ext_cat_add: &'static str,
    /// Takes a catalog away.
    pub ext_cat_remove: &'static str,
    /// What taking it away does.
    pub ext_cat_remove_hint: &'static str,
    /// It was taken away: where it was.
    pub ext_cat_removed: &'static str,
    /// The address does not begin as it must.
    pub ext_cat_https: &'static str,
    /// What was typed is not the address of a catalog.
    pub ext_cat_plain: &'static str,
    /// The catalog is there already.
    pub ext_cat_there: &'static str,
    /// There are too many: how many one may have.
    pub ext_cat_many: &'static str,
    /// It was not read yet.
    pub ext_cat_unread: &'static str,
    /// Which catalog an extension came from.
    pub ext_cat_from: &'static str,
    /// How many extensions are not shown.
    pub ext_cat_more: &'static str,
    /// Where an extension online is searched.
    pub ext_search: &'static str,
    /// Nothing has what is searched.
    pub ext_search_none: &'static str,
    /// Extensions: How to write one.
    pub ext_sdk: &'static str,
    /// Extensions: No data folder to install in.
    pub ext_no_place: &'static str,
    /// The permissions an extension may ask for, in their order.
    pub ext_permissions: [&'static str; 9],
    /// Extensions: An extension that runs by itself was slow or kept failing: name, why.
    pub ext_put_aside: &'static str,
    /// Extensions: Why an extension no longer runs by itself, in its card.
    pub ext_aside: &'static str,
    /// Extensions: The button that lets it run by itself again.
    pub ext_aside_resume: &'static str,
    /// Extensions: In the question before it is installed: it changes what is being saved.
    pub ext_saves_alone: &'static str,
    /// Extensions: The title, folded, of what an extension did with each permission.
    pub ext_used: &'static str,
    /// Extensions: The same, with how many requests were refused: how many.
    pub ext_used_refused: &'static str,
    /// Extensions: What the count is: when it began, as in “3 days ago”.
    pub ext_used_lead: &'static str,
    /// Extensions: It used none of its permissions so far.
    pub ext_used_none: &'static str,
    /// Extensions: A permission was never used.
    pub ext_used_never: &'static str,
    /// Extensions: A permission was used once: when, as in “3 days ago”.
    pub ext_used_once: &'static str,
    /// Extensions: A permission was used: how many times, and when the last was.
    pub ext_used_times: &'static str,
    /// Extensions: One request without the permission, or for what is never given.
    pub ext_used_no_once: &'static str,
    /// Extensions: The same: how many times.
    pub ext_used_no: &'static str,
    /// Extensions: The size of what an extension keeps: a size.
    pub ext_kept: &'static str,
    /// Extensions: The button that erases what an extension keeps.
    pub ext_kept_erase: &'static str,
    /// Extensions: The question before an extension that keeps something is removed: name.
    pub ext_uninstall_title: &'static str,
    /// Extensions: What is lost with it: a size.
    pub ext_uninstall_lead: &'static str,
    /// Extensions: The question before what an extension keeps is erased: name.
    pub ext_erase_title: &'static str,
    /// Extensions: What is lost, and what stays: a size.
    pub ext_erase_lead: &'static str,
    /// Extensions: The button that says yes.
    pub ext_erase_yes: &'static str,
    /// Extensions: What an extension kept was erased: name.
    pub ext_erased: &'static str,
    /// Extensions: Why a command failed: what the extension keeps, and the error.
    pub ext_run_kept: &'static str,
    /// Why a command failed: the panel it describes is not one, and why.
    pub ext_run_panel: &'static str,
    /// A command found something wrong: its name, how many, the first one.
    pub ext_found: &'static str,
    /// The tab of the panels that extensions show.
    pub ext_panel: &'static str,
    /// Whose panel it is, always above it: the name of the extension.
    pub ext_panel_of: &'static str,
    /// Closes the panel of an extension.
    pub ext_panel_close: &'static str,
    /// Said in a panel while a command works.
    pub ext_panel_works: &'static str,
    /// Shows the panel of an extension, in its card.
    pub ext_panel_show: &'static str,
    /// A panel leads to a file that is not in the project.
    pub ext_panel_no_file: &'static str,
    /// The same as `ext_ask_lead`, for one that talks to a service.
    pub ext_ask_lead_service: &'static str,
    /// What is said of an extension that only brings themes, before it is installed.
    pub ext_ask_lead_themes: &'static str,
    /// The themes an extension brings: how many, and their names.
    pub ext_themes: &'static str,
    /// Under the address of the service of an extension: what may leave.
    pub ext_service_leaves: &'static str,
    /// Why an extension that talks to a service did not run on a document.
    pub ext_run_secret: &'static str,
    /// The button for the key of the service of an extension.
    pub ext_key: &'static str,
    /// The window of that key; {}: the extension.
    pub ext_key_title: &'static str,
    /// What becomes of that key; {}: the server.
    pub ext_key_lead: &'static str,
    /// While the keychain is read.
    pub ext_key_reading: &'static str,
    /// In the field, when there is no key.
    pub ext_key_paste: &'static str,
    /// In the field, when there is one.
    pub ext_key_replace: &'static str,
    /// Keeps the key typed.
    pub ext_key_keep: &'static str,
    /// Forgets the one there.
    pub ext_key_forget: &'static str,
    /// The keychain does not open.
    pub ext_key_locked: &'static str,
    /// There is no keychain.
    pub ext_key_nowhere: &'static str,
    /// It is in the keychain; {}: the extension.
    pub ext_key_done: &'static str,
    /// The keychain did not take it.
    pub ext_key_for_now: &'static str,
    /// It is forgotten; {}: the extension.
    pub ext_key_gone: &'static str,
    /// The keychain did not forget it.
    pub ext_key_still: &'static str,
    /// The instructions of the model for an edit.
    pub ai_edit_system: &'static str,
    /// Applies the change of the assistant.
    pub ai_accept: &'static str,
    /// Drops the change of the assistant.
    pub ai_reject: &'static str,
    /// The file changed while the assistant wrote.
    pub ai_edit_changed: &'static str,
    /// The assistant changed nothing.
    pub ai_edit_same: &'static str,
    /// The mark between the units and the decimals of a number.
    pub ai_decimal: &'static str,
    /// The letter of a byte in a size, as in `KB`: see [`Strings::size`].
    pub byte_letter: &'static str,
    /// What the price of a model means.
    pub ai_price_hint: &'static str,
    /// What the count under an answer means.
    pub ai_usage_hint: &'static str,
    /// A count of tokens estimated, not given by the provider.
    pub ai_estimated: &'static str,
    /// The tokens and cost of the whole conversation.
    pub ai_total: &'static str,
    /// The field of the name of a model to download.
    pub ai_pull_hint: &'static str,
    /// Downloads a model into Ollama.
    pub ai_pull: &'static str,
    /// While a model downloads.
    pub ai_pulling: &'static str,
    /// A model was downloaded.
    pub ai_pull_done: &'static str,
    /// Removes a model from Ollama.
    pub ai_delete_model: &'static str,
    /// Asks before removing a model.
    pub ai_delete_confirm: &'static str,
    /// The toggle of the agent, by the question.
    pub agent: &'static str,
    /// What the agent does.
    pub agent_hint: &'static str,
    /// The hint of the question, the agent on.
    pub agent_placeholder: &'static str,
    /// The agent needs a folder.
    pub agent_no_folder: &'static str,
    /// A folder listed: the folder.
    pub agent_list: &'static str,
    /// A file read: the file.
    pub agent_read: &'static str,
    /// Lines of a file read: the file, the first and last lines.
    pub agent_read_lines: &'static str,
    /// A search: the text.
    pub agent_search: &'static str,
    /// Symbols looked for: the part of their name, or the file.
    pub agent_symbols: &'static str,
    /// A definition looked for: the name.
    pub agent_definition: &'static str,
    /// The uses of a name looked for: the name.
    pub agent_references: &'static str,
    /// The agent: it looks for what uses a definition, and its tests.
    pub agent_uses: &'static str,
    /// Code looked for by its meaning: the question.
    pub agent_semantic: &'static str,
    /// A tool of the project asked about a file: the tool, the file.
    pub agent_project: &'static str,
    /// A tool of the project asked about the project: the tool.
    pub agent_project_all: &'static str,
    /// Reads what changed in a file, as Git tells it.
    pub agent_read_changes: &'static str,
    /// Reads all that changed in the project.
    pub agent_read_changes_all: &'static str,
    /// A file edited: the file.
    pub agent_edit: &'static str,
    /// A file made: the file.
    pub agent_create: &'static str,
    /// A file written again: the file.
    pub agent_write: &'static str,
    /// A file deleted: the file.
    pub agent_delete: &'static str,
    /// A command run: the command.
    pub agent_run: &'static str,
    /// How many agents work at once, in the limits of a mission.
    pub mission_agents: &'static str,
    /// What this limit does.
    pub mission_agents_hint: &'static str,
    /// The list of the agents, in the assistant.
    pub team_title: &'static str,
    /// The same: how many are at work.
    pub team_at_work: &'static str,
    /// An agent works.
    pub team_works: &'static str,
    /// An agent waits: as many as this work already.
    pub team_waits_place: &'static str,
    /// An agent waits: one writes in the project itself.
    pub team_waits_alone: &'static str,
    /// An agent waits for a file another one has: the file, what the other was asked.
    pub team_waits_file: &'static str,
    /// An agent waits for the person.
    pub team_asks: &'static str,
    /// The changes of an agent wait for the person: how many files.
    pub team_review: &'static str,
    /// The work of an agent is proved by the tests.
    pub team_proved: &'static str,
    /// The work of an agent is not proved.
    pub team_unproved: &'static str,
    /// An agent has nothing left to do, and had nothing to prove.
    pub team_over: &'static str,
    /// An agent was stopped before its end.
    pub team_stopped: &'static str,
    /// An agent failed.
    pub team_failed: &'static str,
    /// VYRON was closed while an agent worked.
    pub team_interrupted: &'static str,
    /// A conversation without an agent, in the list.
    pub team_talk: &'static str,
    /// A conversation where nothing is said yet, in the list.
    pub team_new: &'static str,
    /// Stops an agent of the list: what it was asked.
    pub team_stop: &'static str,
    /// Takes a conversation out of the list: what it is about.
    pub team_close: &'static str,
    /// Why another conversation cannot be shown now.
    pub team_busy: &'static str,
    /// Gives the task typed to another agent, while this one works.
    pub team_also: &'static str,
    /// Said when an agent beside waits for the person, or is over: what it was asked, where it is.
    pub team_told: &'static str,
    /// An external agent cannot start yet.
    pub team_external: &'static str,
    /// Files a command changed, that another agent has.
    pub team_taken: &'static str,
    /// The step under way: its number, the most steps.
    pub agent_step: &'static str,
    /// A command of the agent waits for its turn: for whom.
    pub agent_waits: &'static str,
    /// A command waits for the person.
    pub agent_approve: &'static str,
    /// Agent: the same, when it works in a copy of the project.
    pub agent_approve_copy: &'static str,
    /// Agent: the same, in the development container of the project.
    pub agent_approve_there: &'static str,
    /// Agent: the same, in the container made for its copy.
    pub agent_approve_twin: &'static str,
    /// Agent: the commands of the copy run on this computer after all; {} is
    /// why.
    pub agent_no_twin: &'static str,
    /// Agent: the same, behind the wall of the system.
    pub agent_approve_walled: &'static str,
    /// The same, with the network.
    pub agent_approve_walled_online: &'static str,
    /// Agent: it wants to change a file that runs code.
    pub agent_approve_file: &'static str,
    /// Agent: it wants to read a private file and send it to the model.
    pub agent_approve_read: &'static str,
    /// Agent: allow this file for the rest of the task.
    pub agent_allow_file_all: &'static str,
    /// Agent: the files it changed so far, before a command.
    pub agent_touched: &'static str,
    /// Restricted mode: the heading of the banner.
    pub trust_title: &'static str,
    /// Restricted mode: what does not run, and why.
    pub trust_banner: &'static str,
    /// Restricted mode: what trusting the folder does.
    pub trust_help: &'static str,
    /// Restricted mode: in the status bar.
    pub trust_status: &'static str,
    /// The folder is now trusted.
    pub trust_done: &'static str,
    /// Something of the folder would run, and waits for it to be trusted.
    pub trust_first: &'static str,
    /// The same, for a file of a folder that is not open: {} the folder.
    pub trust_reopen: &'static str,
    /// In place of [`Strings::trust_banner`], when a folder that holds this
    /// one was trusted: {} that folder. It groups projects, or is very wide.
    pub trust_above: &'static str,
    /// Why what a project holds does not run, in a folder open and trusted
    /// that groups several: {} the folder of the project.
    pub trust_apart: &'static str,
    /// Why a file right in a folder that groups projects has no language
    /// server: {} a project beside it, not trusted yet.
    pub trust_beside: &'static str,
    /// The agent starts nothing: the folder is not trusted yet.
    pub agent_held: &'static str,
    /// The agent starts nothing more: another folder was opened, or this one
    /// is not trusted any more.
    pub agent_left: &'static str,
    /// Runs the command.
    pub agent_allow: &'static str,
    /// Runs it, and the next ones.
    pub agent_allow_all: &'static str,
    /// Does not run it.
    pub agent_refuse: &'static str,
    /// The heading of the files changed: how many.
    pub agent_changes: &'static str,
    /// Keeps every change.
    pub agent_keep: &'static str,
    /// Undoes every change.
    pub agent_revert_all: &'static str,
    /// The agent proposes its changes, to review first (the toggle).
    pub agent_review: &'static str,
    /// What reviewing first means.
    pub agent_review_hint: &'static str,
    /// The changes proposed, none written yet.
    pub agent_proposed: &'static str,
    /// Writes the pieces accepted.
    pub agent_write_accepted: &'static str,
    /// Refuses every change proposed.
    pub agent_refuse_all: &'static str,
    /// A piece of a change, among the pieces of its file.
    pub agent_piece: &'static str,
    /// A change refused: nothing written.
    pub agent_refused: &'static str,
    pub agent_not_done: &'static str,
    /// One agent of several wants the work of another corrected.
    pub agent_again: &'static str,
    /// Compare models: its title.
    pub mc_title: &'static str,
    /// Compare models: the place of a model.
    pub mc_model_n: &'static str,
    /// Compare models: what it does.
    pub mc_intro: &'static str,
    /// Compare models: the request, empty.
    pub mc_question_hint: &'static str,
    /// Compare models: the name of a model, empty.
    pub mc_model_hint: &'static str,
    /// Compare models: adds a model.
    pub mc_add: &'static str,
    /// Compare models: removes a model.
    pub mc_remove: &'static str,
    /// Compare models: sends the request to every model.
    pub mc_send: &'static str,
    /// Compare models: stops every answer.
    pub mc_stop: &'static str,
    /// Compare models: the time before the first word.
    pub mc_first: &'static str,
    /// Compare models: the time of the whole answer.
    pub mc_took: &'static str,
    /// Compare models: the tokens sent and received.
    pub mc_tokens: &'static str,
    /// Compare models: a model that costs nothing.
    pub mc_free: &'static str,
    /// Compare models: a model whose price is not known.
    pub mc_unknown_price: &'static str,
    /// Compare models: the fastest answer.
    pub mc_fastest: &'static str,
    /// Compare models: the cheapest answer.
    pub mc_cheapest: &'static str,
    /// Compare models: the assistant uses this model.
    pub mc_use: &'static str,
    /// Compare models: the model the assistant now uses.
    pub mc_using: &'static str,
    /// Git, the change understood: its title.
    pub gc_title: &'static str,
    /// The change understood: what it is.
    pub gc_help: &'static str,
    /// The change understood: it is being read.
    pub gc_reading: &'static str,
    /// The change understood: it is being read for the first time.
    pub gc_reading_first: &'static str,
    /// The change understood: there is none.
    pub gc_nothing: &'static str,
    /// The change understood: the next commit, to choose.
    pub gc_commit: &'static str,
    /// The change understood: the branch since it left another one ({}), to choose.
    pub gc_branch: &'static str,
    /// The change understood: the commits ({}) made since the branch left another one ({}).
    pub gc_branch_help: &'static str,
    /// The change understood: its files, the lines added and removed.
    pub gc_count: &'static str,
    /// The change understood: only its first files were read.
    pub gc_cut: &'static str,
    /// The change understood: the score of the project, before and after.
    pub gc_score: &'static str,
    /// The change understood: the score does not change.
    pub gc_score_same: &'static str,
    /// The change understood: how both scores are found.
    pub gc_score_help: &'static str,
    /// The change understood: how many files it may have forgotten.
    pub gc_usual: &'static str,
    /// The change understood: how a file forgotten is found; the commits
    /// read.
    pub gc_usual_help: &'static str,
    /// The change understood: how often a file changed, out of how many
    /// times, and with which one.
    pub gc_usual_with: &'static str,
    /// The change understood: the file is changed, but left out.
    pub gc_usual_waiting: &'static str,
    /// The change understood: the secrets it adds.
    pub gc_secrets: &'static str,
    /// The change understood: what to do of its secrets.
    pub gc_secrets_do: &'static str,
    /// The change understood: what may be a secret.
    pub gc_maybe: &'static str,
    /// The change understood: a file it removes.
    pub gc_gone: &'static str,
    /// The change understood: a file that changes often (its commits, its lines).
    pub gc_hot: &'static str,
    /// The change understood: a file only another person knows.
    pub gc_alone: &'static str,
    /// The change understood: a file nobody still around knows (those who did).
    pub gc_lost: &'static str,
    /// The change understood: no test of a file was found.
    pub gc_no_test: &'static str,
    /// The change understood: the tests of a file.
    pub gc_tests: &'static str,
    /// The change understood: the tests are in the file itself.
    pub gc_own_tests: &'static str,
    /// The change understood: how the tests are found.
    pub gc_tests_help: &'static str,
    /// The change understood: the lines added that no test runs (how many, which).
    pub gc_never: &'static str,
    /// The change understood: the tests run every line added.
    pub gc_tried: &'static str,
    /// The change understood: where these lines come from.
    pub gc_lines_help: &'static str,
    /// The change understood: the files with nothing to say.
    pub gc_quiet: &'static str,
    /// The change understood: its files that are not code.
    pub gc_others: &'static str,
    /// The change understood: the files changed that are left out ({}).
    pub gc_outside: &'static str,
    /// The change understood: show all its files.
    pub gc_all: &'static str,
    /// The change understood: show fewer files.
    pub gc_less: &'static str,
    /// Project health: its title.
    pub ph_title: &'static str,
    /// Project health: what it is.
    pub ph_intro: &'static str,
    /// Project health: the project is being read.
    pub ph_reading: &'static str,
    /// Project health: read the project again.
    pub ph_refresh: &'static str,
    /// Project health: no folder is open.
    pub ph_no_project: &'static str,
    /// Project health: the score, out of 100.
    pub ph_score: &'static str,
    /// Project health: what was read (files, dependencies, runs of the tests).
    pub ph_facts: &'static str,
    /// Project health: the project is not in Git.
    pub ph_not_git: &'static str,
    /// Project health: the step to take first.
    pub ph_first: &'static str,
    /// Project health: the other steps.
    pub ph_then: &'static str,
    /// Project health: nothing urgent.
    pub ph_all_good: &'static str,
    /// Project health: open the tool that shows a step whole.
    pub ph_open_tool: &'static str,
    /// Project health: how many more items a step has.
    pub ph_more: &'static str,
    /// Project health: secrets in the code.
    pub ph_secrets: &'static str,
    /// Project health: what to do of the secrets.
    pub ph_secrets_do: &'static str,
    /// Project health: dependencies with a known flaw.
    pub ph_vulnerable: &'static str,
    /// Project health: what to do of the dependencies with a flaw.
    pub ph_vulnerable_do: &'static str,
    /// Project health: the flaws of a dependency and the version that fixes them.
    pub ph_vulnerable_fix: &'static str,
    /// Project health: tests failing in the last run.
    pub ph_failing: &'static str,
    /// Project health: what to do of the failing tests.
    pub ph_failing_do: &'static str,
    /// Project health: files nobody still around knows.
    pub ph_lost: &'static str,
    /// Project health: what to do of the files nobody knows.
    pub ph_lost_do: &'static str,
    /// Project health: the lines of a file and who knew it.
    pub ph_lost_item: &'static str,
    /// Project health: unstable tests.
    pub ph_flaky: &'static str,
    /// Project health: what to do of the unstable tests.
    pub ph_flaky_do: &'static str,
    /// Project health: the failures of a test, out of its runs.
    pub ph_flaky_item: &'static str,
    /// Project health: passwords that may be in clear.
    pub ph_maybe: &'static str,
    /// Project health: what to do of the passwords in clear.
    pub ph_maybe_do: &'static str,
    /// Project health: files that change often and only one person knows.
    pub ph_islands: &'static str,
    /// Project health: what to do of the files one person knows.
    pub ph_islands_do: &'static str,
    /// Project health: who knows a file.
    pub ph_islands_item: &'static str,
    /// Project health: big files changed often.
    pub ph_hot: &'static str,
    /// Project health: what to do of the hot spots.
    pub ph_hot_do: &'static str,
    /// Project health: the commits and the lines of a file.
    pub ph_hot_item: &'static str,
    /// Project health: dependencies with a newer version.
    pub ph_behind: &'static str,
    /// Project health: what to do of the dependencies behind.
    pub ph_behind_do: &'static str,
    /// Project health: dependencies never checked.
    pub ph_unchecked: &'static str,
    /// Project health: what to do of the dependencies never checked.
    pub ph_unchecked_do: &'static str,
    /// Project health: the tests were never run.
    pub ph_untested: &'static str,
    /// Project health: what to do when the tests were never run.
    pub ph_untested_do: &'static str,
    /// Project health: the title of the curve of the last days.
    pub ph_curve: &'static str,
    /// Project health: the curve has no two days yet.
    pub ph_curve_begins: &'static str,
    /// Project health: the curve in words: how many days, the first and its score, the last and its score.
    pub ph_curve_words: &'static str,
    /// Project health: the change of the score, and since which day.
    pub ph_since: &'static str,
    /// Project health: hot spots getting worse.
    pub ph_worse: &'static str,
    /// Project health: the day the hot spots are compared with, and what to do.
    pub ph_worse_do: &'static str,
    /// Project health: the commits of a hot spot, before and now.
    pub ph_worse_commits: &'static str,
    /// Project health: the lines of a hot spot, before and now.
    pub ph_worse_lines: &'static str,
    /// Project health: the people still around who wrote in a hot spot, before and now.
    pub ph_worse_authors: &'static str,
    /// Project health: said once: a hot spot gets worse.
    pub ph_worse_said_one: &'static str,
    /// Project health: said once: several hot spots get worse.
    pub ph_worse_said: &'static str,
    /// Welcome: the card of the health of the project.
    pub ph_welcome: &'static str,
    /// Welcome: open the health of the project.
    pub ph_welcome_open: &'static str,
    /// Welcome: the health was read without git, the folder not being trusted.
    pub ph_restricted: &'static str,
    /// Guide: Project health.
    pub gi_health: &'static str,
    /// Menu: the views that understand the project.
    pub menu_understand: &'static str,
    /// Guide: the topic about understanding a project.
    pub gt_project: &'static str,
    /// Welcome: what Hotspots shows.
    pub un_hotspots: &'static str,
    /// Welcome: what Knowledge Map shows.
    pub un_knowledge: &'static str,
    /// Welcome: what Project Memory keeps.
    pub un_memory: &'static str,
    /// Welcome: what the search by meaning does.
    pub un_meaning: &'static str,
    /// Search by meaning: its name.
    pub bm_title: &'static str,
    /// Search by meaning: what it does.
    pub bm_intro: &'static str,
    /// Search by meaning: a question for example.
    pub bm_hint: &'static str,
    /// Search by meaning: the folder searched.
    pub bm_under: &'static str,
    /// Search by meaning: no folder given.
    pub bm_under_hint: &'static str,
    /// Search by meaning: searches.
    pub bm_search: &'static str,
    /// Search by meaning: why a model is needed.
    pub bm_setup: &'static str,
    /// Search by meaning: the provider of the model.
    pub bm_provider: &'static str,
    /// Search by meaning: the model.
    pub bm_model: &'static str,
    /// Search by meaning: asks the provider for its models.
    pub bm_list: &'static str,
    /// Search by meaning: the provider lists no such model: its name.
    pub bm_none_listed: &'static str,
    /// Search by meaning: the model of Ollama is to download first.
    pub bm_pull: &'static str,
    /// Search by meaning: the model is chosen.
    pub bm_use: &'static str,
    /// Uses no model any more.
    pub bm_none: &'static str,
    /// Search by meaning: chooses another model.
    pub bm_change: &'static str,
    /// Search by meaning: a model of this computer: its name, its provider.
    pub bm_local: &'static str,
    /// Search by meaning: a model elsewhere: its name, its provider, its address.
    pub bm_remote: &'static str,
    /// Search by meaning: the files are read.
    pub bm_reading: &'static str,
    /// Search by meaning: pieces sent, of how many.
    pub bm_sending: &'static str,
    /// Search by meaning: the question is asked.
    pub bm_asking: &'static str,
    /// Search by meaning: nothing to search.
    pub bm_empty: &'static str,
    /// Search by meaning: the question, and how many pieces were compared.
    pub bm_found: &'static str,
    /// The same, for one piece: `{}` is the question.
    pub bm_found_one: &'static str,
    /// Search by meaning: how many pieces were read of a larger project.
    pub bm_left_out: &'static str,
    /// Search by meaning: how near a piece is.
    pub bm_near: &'static str,
    /// Search by meaning: the first and last lines of a piece.
    pub bm_lines: &'static str,
    /// Welcome: what the agent does.
    pub un_agent_hint: &'static str,
    /// Guide: understanding a project.
    pub gi_project: &'static str,
    /// The keys moved from keys.toml to the keychain of the system.
    pub ai_keys_moved: &'static str,
    /// The key is kept in the keychain of the system.
    pub ai_key_in_keychain: &'static str,
    /// The key is kept in keys.toml, there being no keychain.
    pub ai_key_in_file: &'static str,
    /// The key serves until VYRON closes: its file could not be written.
    pub ai_key_for_now: &'static str,
    /// The tests run, with their command.
    pub agent_test: &'static str,
    pub agent_measure: &'static str,
    /// The proof of the work by the tests.
    pub agent_proof: &'static str,
    /// The failures before and after, of how many tests.
    pub agent_proof_before_after: &'static str,
    /// One run of the tests: passed, failing.
    pub agent_proof_once: &'static str,
    /// A test that failed and passes now.
    pub agent_proof_fixed: &'static str,
    /// A test that fails still.
    pub agent_proof_still: &'static str,
    /// A test that fails since the changes.
    pub agent_proof_broke: &'static str,
    /// The tests were stopped: those it did not reach are not known.
    pub agent_proof_cut: &'static str,
    /// No test failed, and the command ended in error all the same.
    pub agent_proof_error: &'static str,
    /// The work got to its end.
    pub vd_done: &'static str,
    /// The work stopped before its end.
    pub vd_unfinished: &'static str,
    /// After it: tests ran after the last change, and pass.
    pub vd_passed: &'static str,
    /// After it: some tests fail.
    pub vd_failing: &'static str,
    /// After it: the tests did not get to their end.
    pub vd_broken: &'static str,
    /// After it: files changed after the tests.
    pub vd_older: &'static str,
    /// After it: files changed, and no test ran.
    pub vd_missing: &'static str,
    /// After it: the agent changed no file.
    pub vd_nothing: &'static str,
    /// No secret is added; how many files were looked into.
    pub vd_no_secret: &'static str,
    /// Secrets are added; how many.
    pub vd_secrets: &'static str,
    /// Above the files to look at first.
    pub vd_sensitive: &'static str,
    /// Why a file is to be read first: keys, passwords.
    pub vd_private: &'static str,
    /// Why a file is to be read first: the project runs it.
    pub vd_runs: &'static str,
    /// Above what nobody checked.
    pub vd_unchecked: &'static str,
    /// The person did not keep all that the tests tried.
    pub vd_in_part: &'static str,
    /// The changes are only proposed.
    pub vd_not_written: &'static str,
    /// Scripts were read, and not tried.
    pub vd_only_read: &'static str,
    /// Tests that did not run again after the last change: the commands.
    pub vd_not_again: &'static str,
    /// Tests skipped; how many.
    pub vd_skipped: &'static str,
    /// Tests that ran at first and are not there any more.
    pub vd_tests_gone: &'static str,
    /// The agent changed these files of tests, there before it.
    pub vd_tests_changed: &'static str,
    /// The agent made these files of tests.
    pub vd_tests_added: &'static str,
    /// Commands ran after the last tests; how many.
    pub vd_commands_after: &'static str,
    /// Commands ran in the project; how many.
    pub vd_by_commands: &'static str,
    /// Files no secret could be looked for in.
    pub vd_not_read: &'static str,
    /// The verdict: the files a mission may have forgotten.
    pub vd_usual: &'static str,
    /// The last agent still asks for something to be corrected.
    pub vd_to_correct: &'static str,
    /// A review that saw all the changes and names only what is there.
    pub vd_review_whole: &'static str,
    /// A review that did not see all the changes, or names what is not there.
    pub vd_review_part: &'static str,
    /// A review with no change to look at.
    pub vd_review_none: &'static str,
    /// The tests pass, and none of them is new.
    pub vd_no_new_test: &'static str,
    /// How many of the changed files the review was shown whole, and of how many.
    pub vd_review_read: &'static str,
    /// The changed files it was not shown whole.
    pub vd_review_unread: &'static str,
    /// How many places the review names, all of them there.
    pub vd_places: &'static str,
    /// How many places it names, and how many are not there.
    pub vd_places_absent: &'static str,
    /// The new tests seen passing: how many, and their names.
    pub vd_new_passed: &'static str,
    /// The new tests seen failing: how many, and their names.
    pub vd_new_failed: &'static str,
    /// Commands of tests that never ran before the changes: what is new in them is not known.
    pub vd_new_unknown: &'static str,
    /// All that a plan names was looked at.
    pub vd_plan_whole: &'static str,
    /// A plan the person has to check.
    pub vd_plan_part: &'static str,
    /// A plan that names no file.
    pub vd_plan_none: &'static str,
    /// Each alert of the scanner was answered.
    pub vd_alerts_whole: &'static str,
    /// Answers the person has to check.
    pub vd_alerts_part: &'static str,
    /// The scanner had nothing to answer for.
    pub vd_alerts_none: &'static str,
    /// The tests pass, and none was seen failing before.
    pub vd_no_repair: &'static str,
    pub vd_not_faster: &'static str,
    pub vd_documents_whole: &'static str,
    pub vd_documents_part: &'static str,
    pub vd_documents_none: &'static str,
    pub vd_release_whole: &'static str,
    pub vd_release_part: &'static str,
    pub vd_release_none: &'static str,
    /// How many files of the plan were looked at, of how many.
    pub vd_plan_placed: &'static str,
    /// Those that were not.
    pub vd_plan_unseen: &'static str,
    /// How many files the plan makes, and which.
    pub vd_plan_new: &'static str,
    /// How many alerts were answered, of how many.
    pub vd_alerts_told: &'static str,
    /// Those that were not.
    pub vd_alerts_left: &'static str,
    /// How many alerts the agent was not given.
    pub vd_alerts_more: &'static str,
    /// How many tests were repaired, and which.
    pub vd_fixed: &'static str,
    /// How many still fail, and which.
    pub vd_still: &'static str,
    pub vd_faster: &'static str,
    pub vd_slower: &'static str,
    pub vd_alike: &'static str,
    pub vd_half_measured: &'static str,
    pub vd_documents: &'static str,
    pub vd_links: &'static str,
    pub vd_release: &'static str,
    pub vd_release_first: &'static str,
    pub vd_release_back: &'static str,
    pub vd_release_left: &'static str,
    pub vd_release_told: &'static str,
    pub vd_release_yours: &'static str,
    /// Asks for another solution of the same mission.
    pub so_another: &'static str,
    /// What it does.
    pub so_another_hint: &'static str,
    /// Above the two solutions side by side.
    pub so_title: &'static str,
    /// One of them, by its number.
    pub so_one: &'static str,
    /// How many files it changes.
    pub so_files: &'static str,
    /// The lines it adds and takes away.
    pub so_lines: &'static str,
    /// What was proved during the mission.
    pub so_mission: &'static str,
    /// The tests passed after the last change.
    pub so_proved: &'static str,
    /// No test proves it.
    pub so_not_proved: &'static str,
    /// The tests run to compare.
    pub so_tests: &'static str,
    /// They all pass; how many.
    pub so_passed: &'static str,
    /// Some fail; how many.
    pub so_failed: &'static str,
    /// They were stopped: too long.
    pub so_late: &'static str,
    /// They ended in error before they could tell.
    pub so_not_finished: &'static str,
    /// The project has no test that is known.
    pub so_none: &'static str,
    /// The health of the project with it.
    pub so_health: &'static str,
    /// It does not change.
    pub so_same: &'static str,
    /// The points it adds, or takes away, with their sign.
    pub so_points: &'static str,
    /// How long the mission took.
    pub so_time: &'static str,
    /// What the mission cost.
    pub so_cost: &'static str,
    /// The tokens it used, when their price is not known.
    pub so_tokens: &'static str,
    /// The tests a solution breaks: its number, their names.
    pub so_breaks: &'static str,
    /// How many tests failed before it: its number, and how many.
    pub so_still: &'static str,
    /// What it adds to do in the project: its number, and what.
    pub so_adds: &'static str,
    /// Shows the last lines of its tests.
    pub so_said: &'static str,
    /// It cannot be tried: its number, and a file.
    pub so_moved: &'static str,
    /// It could not be written in its copy: its number, a file, why.
    pub so_not_written: &'static str,
    /// Its tests did not start: its number, why.
    pub so_not_run: &'static str,
    /// Runs the tests on both.
    pub so_try: &'static str,
    /// Reads both, when there are no tests.
    pub so_try_health: &'static str,
    /// Where the tests run, behind the wall.
    pub so_try_walled: &'static str,
    /// Where the tests run, without a wall.
    pub so_try_free: &'static str,
    /// No tests were found.
    pub so_no_tests: &'static str,
    /// The project is copied.
    pub so_copying: &'static str,
    /// The tests of one run: its number.
    pub so_testing: &'static str,
    /// The tests of the project as it is run.
    pub so_testing_project: &'static str,
    /// Keeps one: its number.
    pub so_keep: &'static str,
    /// What it does.
    pub so_keep_hint: &'static str,
    /// Undoes the change of a file.
    pub agent_revert: &'static str,
    /// A change undone.
    pub agent_reverted: &'static str,
    /// The changes kept.
    pub agent_kept: &'static str,
    /// A file the agent made.
    pub agent_new: &'static str,
    /// A file the agent deleted.
    pub agent_deleted: &'static str,
    /// Opens a file.
    pub agent_open: &'static str,
    /// The agent stopped by the person.
    pub agent_stopped: &'static str,
    /// The mission of the agent, shown before it starts.
    pub mission_title: &'static str,
    /// A name and what it is worth: « Steps: 40 ».
    pub mission_line: &'static str,
    /// What the agent is there for.
    pub mission_agent: &'static str,
    /// What several agents of one mission do, one after the other.
    pub mission_relay_hint: &'static str,
    /// The button that adds an agent after the others.
    pub mission_add_agent: &'static str,
    /// Takes an agent away: {} is its name.
    pub mission_take_away: &'static str,
    /// The agents advised together.
    pub mission_team: &'static str,
    /// What the agents advised together do.
    pub mission_team_hint: &'static str,
    /// The agent that does whatever is asked.
    pub mission_general: &'static str,
    /// The agent that reviews the changes.
    pub mission_review: &'static str,
    /// The agent that writes tests.
    pub mission_tests: &'static str,
    /// What the one that reviews does.
    pub mission_review_hint: &'static str,
    /// What the one that writes tests does.
    pub mission_tests_hint: &'static str,
    /// A request to start from, for the one that reviews.
    pub mission_review_ask: &'static str,
    /// A request to start from, for the one that writes tests.
    pub mission_tests_ask: &'static str,
    /// The agent that plans.
    pub mission_architect: &'static str,
    /// The agent that writes code with its tests.
    pub mission_developer: &'static str,
    /// The agent that repairs.
    pub mission_debug: &'static str,
    /// The agent that answers the alerts.
    pub mission_security: &'static str,
    pub mission_performance: &'static str,
    pub mission_documentation: &'static str,
    pub mission_release: &'static str,
    /// What it is there for.
    pub mission_architect_hint: &'static str,
    /// What it is there for.
    pub mission_developer_hint: &'static str,
    /// What it is there for.
    pub mission_debug_hint: &'static str,
    /// What it is there for.
    pub mission_security_hint: &'static str,
    pub mission_performance_hint: &'static str,
    pub mission_documentation_hint: &'static str,
    pub mission_release_hint: &'static str,
    /// The request to start from.
    pub mission_architect_ask: &'static str,
    /// The request to start from.
    pub mission_developer_ask: &'static str,
    /// The request to start from.
    pub mission_debug_ask: &'static str,
    /// The request to start from.
    pub mission_security_ask: &'static str,
    pub mission_performance_ask: &'static str,
    pub mission_documentation_ask: &'static str,
    pub mission_release_ask: &'static str,
    /// The one that writes tests changes no other file.
    pub mission_writes_tests: &'static str,
    pub mission_writes_documents: &'static str,
    pub mission_writes_release: &'static str,
    /// First level of autonomy: it changes nothing.
    pub mission_level_1: &'static str,
    pub mission_level_1_hint: &'static str,
    /// Second level: the changes wait for the person.
    pub mission_level_2: &'static str,
    /// Third level: it works in the project, what is risky is asked.
    pub mission_level_3: &'static str,
    pub mission_level_3_hint: &'static str,
    /// The last one, behind the wall of the system.
    pub mission_level_4: &'static str,
    /// What it means.
    pub mission_level_4_hint: &'static str,
    /// Where a mission that acts works.
    pub mission_in_project: &'static str,
    /// The same, beside the project.
    pub mission_in_copy: &'static str,
    /// What working in a copy means.
    pub mission_in_copy_hint: &'static str,
    /// What a command can do in it, on a system without a wall.
    pub mission_copy_open: &'static str,
    /// The same, on a system with one.
    pub mission_copy_walled: &'static str,
    /// Mission: where the commands run, for a project whose container is
    /// joined.
    pub mission_there: &'static str,
    /// The same, for a mission in a copy: one is made for it.
    pub mission_twin: &'static str,
    /// `mission_folders_hint`, in a copy.
    pub mission_folders_copy_hint: &'static str,
    /// `mission_reads`, in a copy.
    pub mission_reads_copy: &'static str,
    /// `mission_writes`, in a copy.
    pub mission_writes_copy: &'static str,
    /// End of a mission in a copy: files not taken back.
    pub mission_outside: &'static str,
    pub mission_objective: &'static str,
    pub mission_no_objective: &'static str,
    pub mission_level: &'static str,
    /// The folders whose files it may change.
    pub mission_where: &'static str,
    pub mission_folders: &'static str,
    pub mission_everywhere: &'static str,
    pub mission_folders_hint: &'static str,
    /// Why the last folder chosen cannot be taken away.
    pub mission_folders_last: &'static str,
    pub mission_tools: &'static str,
    pub mission_reads: &'static str,
    pub mission_writes: &'static str,
    pub mission_writes_not: &'static str,
    pub mission_proposes: &'static str,
    pub mission_runs: &'static str,
    /// The same for a mission that goes on alone.
    pub mission_runs_alone: &'static str,
    pub mission_runs_not: &'static str,
    pub mission_runs_held: &'static str,
    pub mission_limits: &'static str,
    pub mission_limits_hint: &'static str,
    /// The name of each limit.
    pub mission_steps: &'static str,
    pub mission_time: &'static str,
    pub mission_tokens: &'static str,
    pub mission_files: &'static str,
    pub mission_commands: &'static str,
    pub mission_minutes: &'static str,
    pub mission_seconds: &'static str,
    pub mission_no_limit: &'static str,
    /// The steps when no number was chosen: how many.
    pub mission_by_level: &'static str,
    /// A limit is reached: which one.
    pub mission_reached: &'static str,
    pub mission_go_on: &'static str,
    pub mission_end_here: &'static str,
    /// The person ended the mission at a limit: which one.
    pub mission_ended: &'static str,
    /// Conversations kept: `talk_withheld`.
    // The conversation kept from one launch to the next.
    pub talk_withheld: &'static str,
    /// Conversations kept: `talk_did`.
    pub talk_did: &'static str,
    /// Conversations kept: `talk_files`.
    pub talk_files: &'static str,
    /// Conversations kept: `talk_interrupted`.
    pub talk_interrupted: &'static str,
    /// Conversations kept: `talk_interrupted_copy`.
    pub talk_interrupted_copy: &'static str,
    /// Conversations kept: `talk_resume`.
    pub talk_resume: &'static str,
    /// Conversations kept: `talk_give_up`.
    pub talk_give_up: &'static str,
    /// Conversations kept: `talk_waits`.
    pub talk_waits: &'static str,
    /// Conversations kept: `talk_unsaved`.
    pub talk_unsaved: &'static str,
    pub talk_lost: &'static str,
    /// Conversations kept: `l_keep_talk`.
    pub l_keep_talk: &'static str,
    /// Conversations kept: `d_keep_talk`.
    pub d_keep_talk: &'static str,
    /// The agent failed: why.
    pub agent_failed: &'static str,
    /// The language of the person, in English, for the model.
    pub agent_language: &'static str,
    /// Changes to review: they are for another project ({}) than the one open.
    pub xa_for: &'static str,
    /// Changes to review: opens their project.
    pub xa_open_project: &'static str,
    /// Changes to review: their project is open, and not trusted.
    pub xa_for_untrusted: &'static str,
    /// Changes to review: the copy of their online project is not held by this
    /// window.
    pub xa_for_waits: &'static str,
    /// Changes to review: an agent is at work, nothing is written meanwhile.
    pub xa_wait_end: &'static str,
    /// A change to review: the file is not text, it has one piece.
    pub xa_whole: &'static str,
    /// A change to review: the file can run code, and starts refused.
    pub xa_runs: &'static str,
    /// A change to review: what was there cannot be kept once the conversation
    /// is closed; for a file deleted, then for one replaced.
    pub xa_short_undo: [&'static str; 2],
    /// A change to review: the file is no longer as the agent read it.
    pub xa_moved: &'static str,
    /// A change to review: the disk said no, and why.
    pub xa_not_written: &'static str,
    /// A change written: it is not undone, the file changed since.
    pub xa_undo_moved: &'static str,
    /// A change to review: the file has text not saved in VYRON.
    pub xa_typing: &'static str,
    /// Changes to review: shows more files, how many are left.
    pub xa_more_files: &'static str,
    /// External agent: the open files are saved before the copy.
    pub xa_saving: &'static str,
    /// External agent: the project is copied.
    pub xa_copying: &'static str,
    /// External agent: its program starts.
    pub xa_starting: &'static str,
    /// External agent: it is at work.
    pub xa_working: &'static str,
    /// External agent: a question waits for the person.
    pub xa_waiting: &'static str,
    /// External agent: it was told to stop, and is not gone yet.
    pub xa_stopping: &'static str,
    /// External agent: how many files the copy has.
    pub xa_copied: &'static str,
    /// External agent: how many files are not in the copy, to open.
    pub xa_not_copied: &'static str,
    /// External agent: the documents never saved, not in the copy.
    pub xa_not_saved_new: &'static str,
    /// External agent: shows the first lines of a long turn, how many.
    pub xa_earlier: &'static str,
    /// External agent: how many tools it used past those shown.
    pub xa_more_steps: &'static str,
    /// External agent: after a tool that failed.
    pub xa_step_failed: &'static str,
    /// External agent: after a tool still at work when it was stopped.
    pub xa_step_stopped: &'static str,
    /// External agent: it was started without a mode in which it asks.
    pub xa_free: &'static str,
    /// External agent: the mode it works in, one the person chose.
    pub xa_mode: &'static str,
    /// External agent: forgets that mode, to choose again.
    pub xa_mode_again: &'static str,
    /// External agent: that mode is forgotten.
    pub xa_mode_forgotten: &'static str,
    /// External agent: another project was opened, it was stopped.
    pub xa_left_project: &'static str,
    /// External agent, a question: its title.
    pub xa_asks: &'static str,
    /// External agent: the kinds of things it does, in the order of the
    /// protocol.
    pub xa_kinds: [&'static str; 10],
    /// External agent, a question: its words may not be true.
    pub xa_words: &'static str,
    /// External agent, a question: what the tool is given.
    pub xa_input: &'static str,
    /// External agent, a question: what goes with it.
    pub xa_shown: &'static str,
    /// External agent, a question: its files.
    pub xa_places: &'static str,
    /// External agent, a question: the file a link leads to.
    pub xa_leads: &'static str,
    /// External agent, a question: a file out of the copy.
    pub xa_outside: &'static str,
    /// External agent, a question: a private file.
    pub xa_private: &'static str,
    /// External agent, a question: what is done out of the copy is not
    /// reviewed.
    pub xa_outside_note: &'static str,
    /// External agent, a question: characters nobody sees were written out.
    pub xa_hidden: &'static str,
    /// External agent, a question: yes, once.
    pub xa_once: &'static str,
    /// External agent, a question: yes each time it is the same.
    pub xa_same: &'static str,
    /// External agent, a question that can only be refused: it wants more than
    /// one time, it is too long, it says nothing.
    pub xa_only_refuse: [&'static str; 3],
    /// External agent, a question: the minutes left to answer.
    pub xa_time: &'static str,
    /// External agent, a question once answered, with its kind: yes, yes each
    /// time, no, nobody answered.
    pub xa_answered: [&'static str; 4],
    /// External agent, no mode known to ask: its title.
    pub xa_never_title: &'static str,
    /// External agent, no mode known to ask: those it offers.
    pub xa_never_pick: &'static str,
    /// External agent, no mode known to ask: after the one it is in.
    pub xa_never_now: &'static str,
    /// External agent, no mode known to ask: it offers none.
    pub xa_never_none: &'static str,
    /// External agent, no mode known to ask: starts again in the one chosen.
    pub xa_never_use: &'static str,
    /// External agent, no mode known to ask: goes on all the same.
    pub xa_never_go: &'static str,
    /// External agent, no mode known to ask: does not go on.
    pub xa_never_no: &'static str,
    /// External agent, no mode known to ask: nobody answered.
    pub xa_never_late: &'static str,
    /// External agent: why a file is not in the copy, or does not come back
    /// from it.
    pub xa_whys: [&'static str; 11],
    /// External agent: why it ended before the end: an answer too long, too
    /// many steps, a request refused, another reason, in its words.
    pub xa_stop: [&'static str; 4],
    /// External agent: why the project was not copied: too many files, too
    /// large, the copy gone, an error of the disk.
    pub xa_no_copy: [&'static str; 4],
    /// External agent: its program did not start: its name, why.
    pub xa_not_started: &'static str,
    /// External agent: it needs the person to sign in.
    pub xa_sign_in: &'static str,
    /// The same, when it offers no way that VYRON can ask for.
    pub xa_sign_in_none: &'static str,
    /// External agent: the ways it offers to sign in.
    pub xa_sign_in_ways: &'static str,
    /// External agent: how to leave it the variable that holds its key.
    pub xa_sign_in_key: &'static str,
    /// External agent: the button that opens a terminal, to sign in.
    pub xa_terminal: &'static str,
    /// External agent: it speaks another version of the protocol: its name,
    /// which.
    pub xa_version: &'static str,
    /// External agent: it did not go to the mode in which it asks: its name,
    /// the mode.
    pub xa_mode_not_set: &'static str,
    /// External agent: it left the mode in which it asks: its name, the mode it
    /// went to.
    pub xa_mode_left: &'static str,
    /// External agent: the person said no, and nothing was sent.
    pub xa_not_sent: &'static str,
    /// External agent: it was stopped, its project being closed, or not trusted
    /// any more.
    pub xa_not_here: &'static str,
    /// External agent: it did not answer: its name, the seconds it had.
    pub xa_silent: &'static str,
    /// External agent: it answered with an error: its name, which.
    pub xa_failed: &'static str,
    /// External agent: its program stopped by itself.
    pub xa_crashed: &'static str,
    /// External agent: it sent a message too large to be read.
    pub xa_too_large: &'static str,
    /// External agent: the program does not speak the protocol.
    pub xa_not_agent: &'static str,
    /// External agent: the heading of what its program wrote last.
    pub xa_last: &'static str,
    /// External agent: its changes are those of a work cut short.
    pub xa_unfinished: &'static str,
    /// External agent: it changed nothing.
    pub xa_no_change: &'static str,
    /// External agent: the copy could not be compared with the project: why.
    pub xa_not_compared: &'static str,
    /// External agent: why the copy could not be compared: it is not there.
    pub xa_copy_gone: &'static str,
    /// External agent: the files that changed on both sides, the project
    /// keeping its own.
    pub xa_clashes: &'static str,
    /// External agents: what they made where a file is only online: their names.
    pub xa_online: &'static str,
    /// External agent: the files of the project that changed while it worked.
    pub xa_meanwhile: &'static str,
    /// External agent: not all the new files of the project were looked at.
    pub xa_meanwhile_cut: &'static str,
    /// External agent: the files of the copy that do not come back.
    pub xa_stayed: &'static str,
    /// External agent: not all the files it made are offered.
    pub xa_cut: &'static str,
    /// External agent: the button that opens its settings.
    pub xa_fix: &'static str,
    /// External agent: what follows any reason not to start it.
    pub xa_kept: &'static str,
    /// External agent: not started, the folder is not trusted.
    pub xa_untrusted: &'static str,
    /// External agent: not started, the online project is not trusted.
    pub xa_untrusted_online: &'static str,
    /// External agent: not started, its program is not there.
    pub xa_gone: &'static str,
    /// External agent: not started, it is not in the settings any more.
    pub xa_removed: &'static str,
    /// External agent: not started, its program or a file of its arguments is
    /// in the project: its name, which.
    pub xa_inside: &'static str,
    /// External agent: not started, these files could not be saved.
    pub xa_unsaved: &'static str,
    /// External agent: not started, these files changed in VYRON and on the
    /// disk.
    pub xa_both: &'static str,
    /// External agent: not started, its project was left meanwhile.
    pub xa_left_before: &'static str,
    /// External agent, before the first launch: the title.
    pub xa_agree_title: &'static str,
    /// External agent, before a launch: it is not what was agreed to any more.
    pub xa_agree_changed: &'static str,
    /// External agent, before the first launch: what the copy protects, and
    /// what it does not.
    pub xa_agree: &'static str,
    /// External agent: what it is given, and where that may go.
    pub xa_privacy: &'static str,
    /// External agent, before the first launch: what VYRON lends it.
    pub xa_agree_lends: &'static str,
    /// The same: it gets these servers of tools of the person.
    pub xa_agree_servers: &'static str,
    /// External agent, before the first launch: the link to the details.
    pub xa_agree_more: &'static str,
    /// External agent, before the first launch: the details.
    pub xa_agree_detail: &'static str,
    /// External agent, before the first launch: the full path of its program.
    pub xa_agree_program: &'static str,
    /// External agent, before the first launch: the button that starts it.
    pub xa_agree_go: &'static str,
    /// External agent: the arguments of its program.
    pub xa_args: &'static str,
    /// External agent: the names of the variables it may have though they hold
    /// a secret.
    pub xa_keep: &'static str,
    /// External agent, before leaving it: the title.
    pub xa_leave_title: &'static str,
    /// External agent, before leaving it: it is still at work.
    pub xa_leave_run: &'static str,
    /// External agent, before leaving it: how many changes nobody looked at.
    pub xa_leave_review: &'static str,
    /// An agent, before leaving it: how many files were not written, or not
    /// put back, as the person asked.
    pub xa_leave_missed: &'static str,
    /// A document not saved: its file is being written for an agent.
    pub xa_save_later: &'static str,
    /// External agent, before leaving it: the button that loses its work.
    pub xa_leave_go: &'static str,
    /// External agent, before leaving it: the button that goes back to it.
    pub xa_leave_stay: &'static str,
    /// The external agents, in the settings.
    pub xa_title: &'static str,
    /// What an external agent is, under this title.
    pub xa_about: &'static str,
    /// No external agent was added.
    pub xa_none: &'static str,
    /// The button that adds an external agent, in the settings and in the menu
    /// of the agents.
    pub xa_add: &'static str,
    /// The button that changes an external agent.
    pub xa_edit: &'static str,
    /// The title of the form of a new external agent.
    pub xa_form_new: &'static str,
    /// The title of the form of an external agent there is: its name.
    pub xa_form_of: &'static str,
    /// The form comes back with what was typed in it before.
    pub xa_form_kept: &'static str,
    /// The button that takes an external agent away.
    pub xa_remove: &'static str,
    /// Asked before an external agent is taken away: its name.
    pub xa_remove_sure: &'static str,
    /// The name of an external agent, in its form.
    pub xa_name: &'static str,
    /// In the field of the name, while it is empty.
    pub xa_name_hint: &'static str,
    /// The program of an external agent, in its form.
    pub xa_program: &'static str,
    /// In the field of the program, while it is empty.
    pub xa_program_hint: &'static str,
    /// The program typed was found: its full path.
    pub xa_found: &'static str,
    /// Under the field of the arguments.
    pub xa_args_hint: &'static str,
    /// What most agents do not need, closed in the form.
    pub xa_advanced: &'static str,
    /// In the form of an agent: the box that lends it what VYRON understands
    /// of the project.
    pub xa_lends: &'static str,
    /// Under that box: what it is, and what leaves with it.
    pub xa_lends_hint: &'static str,
    /// Under the field of the variables.
    pub xa_keep_hint: &'static str,
    /// The modes in which the agent asks, in its form.
    pub xa_modes: &'static str,
    /// Under the field of the modes.
    pub xa_modes_hint: &'static str,
    /// The name is missing, or another agent has it.
    pub xa_bad_name: &'static str,
    /// The program was not found.
    pub xa_bad_program: &'static str,
    /// The program is a file of the project open.
    pub xa_bad_inside: &'static str,
    /// An argument is a file of the project open: its path there.
    pub xa_bad_argument: &'static str,
    /// An argument looks like a password or a key.
    pub xa_bad_secret: &'static str,
    /// A line of the variables is not the name of one.
    pub xa_bad_variable: &'static str,
    /// Which agent works, above the question: its name.
    pub xa_which: &'static str,
    /// The agent of VYRON itself, in the menu of the agents.
    pub xa_own: &'static str,
    /// What it is, over it.
    pub xa_own_detail: &'static str,
    /// What an external agent is, over it.
    pub xa_other_detail: &'static str,
    /// The conversation is empty, an external agent chosen: its name.
    pub xa_empty: &'static str,
    /// Changes wait to be reviewed: the next copy will not have them.
    pub xa_pending_next: &'static str,
    /// Tries the agent typed in the form.
    pub xc_check: &'static str,
    /// What trying an agent does, beside the button, before any click.
    pub xc_about: &'static str,
    /// The check is at work: for how many seconds.
    pub xc_running: &'static str,
    /// Stops the check.
    pub xc_stop: &'static str,
    /// The agent opened a session.
    pub xc_ok: &'static str,
    /// What a check that went well does not say.
    pub xc_ok_limit: &'static str,
    /// The name the agent gives itself.
    pub xc_presents: &'static str,
    /// The file is not a program.
    pub xc_not_runnable: &'static str,
    /// The script of the agent is run by this program, which is not there.
    pub xc_needs: &'static str,
    /// The agent would use this file of the open project.
    pub xc_inside: &'static str,
    /// The open folder holds the ones of VYRON, where the agent would run.
    pub xc_too_wide: &'static str,
    /// The empty folder could not be made: why.
    pub xc_no_folder: &'static str,
    /// The variables to give the agent that VYRON does not have: their names.
    pub xc_missing: &'static str,
    /// The agent asks who uses it; the ways to sign in are under it.
    pub xc_sign_in: &'static str,
    /// The same, when it offers no way.
    pub xc_sign_in_none: &'static str,
    /// A button that signs in: the name of the way.
    pub xc_sign_in_with: &'static str,
    /// What signing in from VYRON does.
    pub xc_sign_in_note: &'static str,
    /// Unfolds the ways to sign in to an agent that answers.
    pub xc_sign_in_again: &'static str,
    /// The person is signing in: for how many seconds.
    pub xc_signing: &'static str,
    /// The agent refused the sign-in: its words come under it.
    pub xc_sign_in_failed: &'static str,
    /// The same, when it says nothing of why.
    pub xc_sign_in_refused: &'static str,
    /// The sign-in was not finished in time: how many minutes.
    pub xc_sign_in_late: &'static str,
    /// The sign-in worked, and the next start of the agent asks for it again.
    pub xc_sign_in_forgotten: &'static str,
    /// The agent refused its mode: its name.
    pub xc_mode_not_set: &'static str,
    /// The agent answered with an error: its name, and its words come under
    /// it.
    pub xc_failed: &'static str,
    /// The agent stopped before the check was over.
    pub xc_crashed: &'static str,
    /// The agent did not answer: within how many seconds.
    pub xc_silent: &'static str,
    /// The person stopped the check.
    pub xc_stopped: &'static str,
    /// What is typed is not what was checked any more.
    pub xc_changed: &'static str,
    /// The heading of the modes the agent offers.
    pub xc_modes: &'static str,
    /// Under it: who describes them, and what VYRON does with the one chosen.
    pub xc_modes_about: &'static str,
    /// No mode is chosen now.
    pub xc_modes_later: &'static str,
    /// The agent offers no mode.
    pub xc_modes_none: &'static str,
    /// The agent offers none of the modes typed or saved.
    pub xc_mode_gone: &'static str,
    /// The heading of the agents VYRON knows and found on the computer.
    pub xc_found_title: &'static str,
    /// Fills the form for one of them: its name.
    pub xc_found_use: &'static str,
    /// Public list of agents: the button that reads the public list of agents.
    pub xp_see: &'static str,
    /// Public list of agents: what that button does.
    pub xp_see_help: &'static str,
    /// Public list of agents: the title of the list.
    pub xp_title: &'static str,
    /// Public list of agents: the list is being read.
    pub xp_reading: &'static str,
    /// Public list of agents: the button that reads it again.
    pub xp_again: &'static str,
    /// Public list of agents: the button that goes back to the agents added.
    pub xp_close: &'static str,
    /// Public list of agents: the hint of the search.
    pub xp_search: &'static str,
    /// Public list of agents: no agent has these words.
    pub xp_none: &'static str,
    /// Public list of agents: the link to the page of an agent.
    pub xp_page: &'static str,
    /// Public list of agents: an agent VYRON cannot install.
    pub xp_not_here: &'static str,
    /// Public list of agents: the button that starts an installation.
    pub xp_install: &'static str,
    /// Public list of agents: the question before: its name, its version.
    pub xp_sure: &'static str,
    /// Public list of agents: where the file comes from.
    pub xp_from_file: &'static str,
    /// Public list of agents: the package of npm.
    pub xp_from_npm: &'static str,
    /// Public list of agents: the print will be checked.
    pub xp_print: &'static str,
    /// Public list of agents: there is no print.
    pub xp_no_print: &'static str,
    /// Public list of agents: npm checks the package.
    pub xp_npm_print: &'static str,
    /// Public list of agents: what it means to install it.
    pub xp_rights: &'static str,
    /// Public list of agents: the button that installs it.
    pub xp_go: &'static str,
    /// Public list of agents: it is about to download.
    pub xp_starting: &'static str,
    /// Public list of agents: how much is downloaded: {}.
    pub xp_downloading: &'static str,
    /// Public list of agents: it is unpacked, or npm installs it.
    pub xp_installing: &'static str,
    /// Public list of agents: the list or the file did not come: {}.
    pub xp_bad_net: &'static str,
    /// Public list of agents: another file came.
    pub xp_bad_print: &'static str,
    /// Public list of agents: it is too large.
    pub xp_bad_large: &'static str,
    /// Public list of agents: npm is missing.
    pub xp_bad_npm: &'static str,
    /// Public list of agents: it could not be installed: {}.
    pub xp_bad_install: &'static str,
    /// Public list of agents: its program is missing.
    pub xp_bad_program: &'static str,
    /// Public list of agents: the disk refused: {}.
    pub xp_bad_disk: &'static str,
    /// Public list of agents: the person stopped it.
    pub xp_stopped: &'static str,
    /// Public list of agents: the question before one VYRON installed is taken away.
    pub xp_remove_sure: &'static str,
    /// Title of the part of the settings about the servers of tools.
    pub ts_title: &'static str,
    /// What they are, under it.
    pub ts_about: &'static str,
    /// None was added.
    pub ts_none: &'static str,
    /// The button that adds one.
    pub ts_add: &'static str,
    /// The title of the form of a new one.
    pub ts_new: &'static str,
    /// In the empty field of its name.
    pub ts_name_hint: &'static str,
    /// Under the field of its arguments.
    pub ts_args_hint: &'static str,
    /// Servers of tools: under the program of a new server.
    pub ts_notice: &'static str,
    /// Servers of tools: the instructions give a value to these variables.
    pub ts_notice_variables: &'static str,
    /// Servers of tools: title of the field of the program, or of the address.
    pub ts_program: &'static str,
    /// Servers of tools: in that field while it is empty.
    pub ts_program_hint: &'static str,
    /// Servers of tools: the server is at an address: its computer.
    pub ts_goes_to: &'static str,
    /// Servers of tools: the address is not one where VYRON goes.
    pub ts_bad_address: &'static str,
    /// Servers of tools: title of the field of the variable of the key.
    pub ts_key: &'static str,
    /// Servers of tools: under that field.
    pub ts_key_hint: &'static str,
    /// Servers of tools: the instructions pasted have a key.
    pub ts_notice_key: &'static str,
    /// Servers of tools: what trying a server at an address does.
    pub ts_about_check_far: &'static str,
    /// Servers of tools: the server at an address did not answer as one.
    pub ts_unreachable: &'static str,
    /// Servers of tools: the server at an address refuses without a key, or this one.
    pub ts_needs_key: &'static str,
    /// Under the field of its variables.
    pub ts_keep_hint: &'static str,
    /// It has no name, or that of another one.
    pub ts_bad_name: &'static str,
    /// An argument looks like a secret.
    pub ts_bad_secret: &'static str,
    /// The box: the agent may use it.
    pub ts_on: &'static str,
    /// Beside the name of one that is not used.
    pub ts_off: &'static str,
    /// The box: the external agents get it too.
    pub ts_external: &'static str,
    /// Under that box.
    pub ts_external_hint: &'static str,
    /// Under the button that tries it.
    pub ts_about_check: &'static str,
    /// It works: how many tools, and their names.
    pub ts_works: &'static str,
    /// It works, but has no tool.
    pub ts_works_none: &'static str,
    /// It could not start: why.
    pub ts_not_started: &'static str,
    /// It stopped by itself, or does not speak the protocol.
    pub ts_gone: &'static str,
    /// It speaks no version that VYRON knows.
    pub ts_other_version: &'static str,
    /// It did not answer in time, in seconds.
    pub ts_silent: &'static str,
    /// It refused, its words after.
    pub ts_refused: &'static str,
    /// Its answer is too large.
    pub ts_too_large: &'static str,
    /// In a mission: these servers start.
    pub ts_starting: &'static str,
    /// In a mission: this server gives this number of tools.
    pub ts_served: &'static str,
    /// In a mission: this server gives none, and why.
    pub ts_not_served: &'static str,
    /// In a mission: the agent uses this tool, of this server.
    pub ts_uses: &'static str,
    /// The question before a tool is used: the tool, its server.
    pub ts_asks: &'static str,
    /// The answer: this tool, until the end of the mission.
    pub ts_allow_all: &'static str,
    /// The heading of how much the model thinks.
    pub ai_level: &'static str,
    /// Said to the model with the file: where the caret is.
    pub ai_caret: &'static str,
    /// While the model thinks, before it writes.
    pub ai_thinking: &'static str,
    /// The heading of the reasoning of the model.
    pub ai_reasoning: &'static str,
    /// Setting: the provider.
    pub l_ai_provider: &'static str,
    /// Help of the setting of the provider.
    pub d_ai_provider: &'static str,
    /// Setting: the level of thinking.
    pub l_ai_level: &'static str,
    /// Help of the setting of the level of thinking.
    pub d_ai_level: &'static str,
    /// Setting: the key.
    pub l_ai_key: &'static str,
    /// Help of the setting of the key.
    pub d_ai_key: &'static str,
    /// The levels of thinking, from the quickest.
    pub ai_levels: [&'static str; 5],
    /// What each level of thinking does.
    pub ai_level_details: [&'static str; 5],
    /// What each level adds to the instructions of a model that has no setting of its own.
    pub ai_level_hints: [&'static str; 5],
    /// Assistant.
    pub assistant_section: &'static str,
    /// Assistant.
    pub l_ai_endpoint: &'static str,
    /// Assistant.
    pub d_ai_endpoint: &'static str,
    /// Assistant.
    pub l_ai_model: &'static str,
    /// Assistant.
    pub d_ai_model: &'static str,
    /// The debugger.
    pub dbg_unsupported: &'static str,
    /// The debugger.
    pub dbg_missing: &'static str,
    /// What the container of the project does not have, and what installs it.
    pub dbg_missing_there: &'static str,
    /// Where what is debugged runs, with a container.
    pub dbg_there: &'static str,
    /// The debugger.
    pub dbg_build_failed: &'static str,
    /// The debugger.
    pub dbg_no_program: &'static str,
    /// F5 on a file of an application of Facile.
    pub dbg_facile: &'static str,
    /// F5 on a file of Rythme that only has tests: the command that runs them.
    pub dbg_rythme_tests: &'static str,
    /// F5 on a file of a library of Go: what to open.
    pub dbg_go_library: &'static str,
    /// What to open, when no file of the project is found to say.
    pub dbg_go_open: &'static str,
    /// Go is too old for its debugger: its version, the oldest that will do.
    pub dbg_go_old: &'static str,
    /// The debugger of Go is too old: the version of Go, the command that installs the newest.
    pub dbg_delve_old: &'static str,
    /// The debugger of Go is too old for VYRON: the command that installs the newest.
    pub dbg_delve_ancient: &'static str,
    /// Node is too old for TypeScript: its version, and the one it takes.
    pub dbg_node_old: &'static str,
    /// A file with JSX: the tool that runs it, and the command that adds it.
    pub dbg_node_needs: &'static str,
    /// The debugger.
    pub dbg_no_file: &'static str,
    /// The debugger.
    pub dbg_starting: &'static str,
    /// The debugger.
    pub dbg_adapter_closed: &'static str,
    /// The debugger.
    pub dbg_exited: &'static str,
    /// The debugger.
    pub dbg_ended: &'static str,
    /// A request of the debugger had no answer in time: what, seconds.
    pub dbg_no_answer: &'static str,
    /// The debugger.
    pub dbg_idle: &'static str,
    /// The debugger.
    pub dbg_idle_short: &'static str,
    /// The debugger.
    pub dbg_building: &'static str,
    /// The debugger.
    pub dbg_starting_short: &'static str,
    /// The debugger.
    pub dbg_running: &'static str,
    /// The debugger.
    pub dbg_paused: &'static str,
    /// The debugger.
    pub dbg_call_stack: &'static str,
    /// The debugger.
    pub dbg_variables: &'static str,
    /// The debugger.
    pub dbg_breakpoints: &'static str,
    /// The debugger.
    pub dbg_evaluate: &'static str,
    /// The debugger.
    pub gt_debug: &'static str,
    /// The debugger.
    pub gi_debug: &'static str,
    /// The debugger.
    pub breakpoint_help: &'static str,
    /// The card of a breakpoint: its line.
    pub dbg_point_title: &'static str,
    /// The condition of a breakpoint.
    pub dbg_point_if: &'static str,
    /// From which time on a breakpoint stops.
    pub dbg_point_hits: &'static str,
    /// What a breakpoint writes instead of stopping.
    pub dbg_point_says: &'static str,
    /// The button that keeps what is asked of a breakpoint.
    pub dbg_point_done: &'static str,
    /// The button that takes a breakpoint away.
    pub dbg_point_remove: &'static str,
    /// The condition of a breakpoint makes no sense for the debugger: its line, why.
    pub dbg_point_refused: &'static str,
    /// Why the program stopped: a breakpoint, a step, a pause, an exception, its start.
    pub dbg_reasons: [&'static str; 5],
    /// The Python environment of the project no longer starts: its folder, the command that makes it again.
    pub dbg_environment: &'static str,
    /// The program is stopped on an error (the state of the session).
    pub dbg_on_error: &'static str,
    /// What an error is: forbidden memory, stopped itself, impossible calculation, unknown instruction, stack full, panic of Rust, exception of C++ thrown, any other.
    pub dbg_faults: [&'static str; 8],
    /// The program is stopped, without a call stack to show.
    pub dbg_no_stack: &'static str,
    /// The label of the arguments of a program: its name.
    pub dbg_arguments: &'static str,
    /// An example of arguments, in their empty field.
    pub dbg_arguments_hint: &'static str,
    /// The arguments typed while the program runs.
    pub dbg_next_launch: &'static str,
    /// The choice to stop at the errors the program catches too.
    pub dbg_every_error: &'static str,
    /// The debugger has no way to do that.
    pub dbg_every_unknown: &'static str,
    /// A quote is missing in the arguments: which.
    pub dbg_quote_open: &'static str,
    /// What the list of the programs that run asks for.
    pub dbg_attach_hint: &'static str,
    /// They are being looked for.
    pub dbg_attach_reading: &'static str,
    /// None runs that could be debugged.
    pub dbg_attach_none: &'static str,
    /// Before a program of the project.
    pub dbg_attach_here: &'static str,
    /// Before a program of its container.
    pub dbg_attach_there: &'static str,
    /// A program that ran before is held: its name, its number.
    pub dbg_attached: &'static str,
    /// It is let go: its name.
    pub dbg_detached: &'static str,
    /// Another program is debugged on the port of Node.
    pub dbg_port_taken: &'static str,
    /// The program to attach to ended before.
    pub dbg_over: &'static str,
    /// The system keeps a debugger from holding a program: the command that
    /// lets it.
    pub dbg_forbidden: &'static str,
    /// Bug report: what the window says first.
    pub br_intro: &'static str,
    /// Bug report: the field of the description.
    pub br_what: &'static str,
    /// Bug report: the hint of the description.
    pub br_hint: &'static str,
    /// Bug report: join the log, with the count of its lines.
    pub br_log: &'static str,
    /// Bug report: no log yet.
    pub br_no_log: &'static str,
    /// Bug report: join the last crash report.
    pub br_crash: &'static str,
    /// Bug report: no crash report.
    pub br_no_crash: &'static str,
    /// Bug report: what is hidden.
    pub br_hidden: &'static str,
    /// Bug report: the heading of what will be sent.
    pub br_preview: &'static str,
    /// Bug report: the address holds less than the whole report.
    pub br_shortened: &'static str,
    /// Bug report: the button that opens the issue.
    pub br_open: &'static str,
    /// Bug report: the button that copies the report.
    pub br_copy: &'static str,
    /// Bug report: said once the issue is open in the browser.
    pub br_opened: &'static str,
    /// Bug report: said once the report is copied.
    pub br_copied: &'static str,
    /// Updates: the title of the window.
    pub up_title: &'static str,
    /// Updates: looking for a newer version.
    pub up_checking: &'static str,
    /// Updates: up to date, with the version.
    pub up_current: &'static str,
    /// Updates: a newer version, with it and the version that runs.
    pub up_available: &'static str,
    /// Updates: the mark of a preview.
    pub up_preview: &'static str,
    /// Updates: the heading of the notes of the version.
    pub up_notes: &'static str,
    /// Updates: the link to the page of the release.
    pub up_page: &'static str,
    /// Updates: what was checked.
    pub up_checked: &'static str,
    /// Updates: the button that replaces the program.
    pub up_install: &'static str,
    /// Updates: the button that downloads the installer.
    pub up_download: &'static str,
    /// Updates: the button that closes the window.
    pub up_later: &'static str,
    /// Updates: downloading and checking a file, with its name.
    pub up_downloading: &'static str,
    /// Updates: installed, with the version.
    pub up_installed: &'static str,
    /// Updates: the button that starts VYRON again.
    pub up_restart: &'static str,
    /// Updates: the installer is saved, with its folder, and what to do.
    pub up_installer: &'static str,
    /// Updates: the button that closes VYRON while its installer is open.
    pub up_close: &'static str,
    /// Updates: something failed, with why.
    pub up_failed: &'static str,
    /// Updates: it failed and the program could not come back to its place:
    /// why, then where it is.
    pub up_moved: &'static str,
    /// Updates: a release not signed with the key of VYRON, with its tag.
    pub up_bad_signature: &'static str,
    /// Updates: no file for this system.
    pub up_no_file: &'static str,
    /// The manifest of the newest version is too old to be believed.
    pub up_expired: &'static str,
    /// Updates: not possible here (a system VYRON is not built for).
    pub up_unavailable: &'static str,
    /// Updates: the item of the status bar, with the version.
    pub up_status: &'static str,
    /// Updates: said once, when a version is found without being asked for.
    pub up_found: &'static str,
    /// Updates: how VYRON looks for versions, and where to change it.
    pub up_how: &'static str,
    /// Settings: the section of the updates.
    pub up_section: &'static str,
    /// Settings: look for updates.
    pub l_up_check: &'static str,
    /// Settings: what looking for updates does.
    pub d_up_check: &'static str,
    /// Settings: the channel of the updates.
    pub l_up_channel: &'static str,
    /// Settings: what the channels are.
    pub d_up_channel: &'static str,
    /// Settings: the names of the channels: stable, previews.
    pub up_channels: [&'static str; 2],
    /// What the errors of the system and of the network mean, in the order
    /// of `KNOWN` in `plain.rs`: after a colon, so without a capital nor a
    /// full stop.
    pub causes: [&'static str; 36],
    /// Output panel: a folder opens.
    pub log_opening: &'static str,
    /// Output panel: the folder opened is not trusted.
    pub log_restricted: &'static str,
    /// Output panel: no language server is installed for a language.
    pub log_no_server: &'static str,
    /// Output panel: a language server, in a folder.
    pub log_server_started: &'static str,
    /// Output panel: a language server.
    pub log_server_ready: &'static str,
    /// Output panel: a language server, and why.
    pub log_server_stopped: &'static str,
    /// Output panel: a file saved without waiting for its formatting.
    pub log_format_late: &'static str,
    /// Output panel: an external agent works.
    pub log_agent_started: &'static str,
    /// Output panel: an external agent ended: the seconds, the files changed.
    pub log_agent_ended: &'static str,
    /// Output panel: an external agent was tried, in so many seconds.
    pub log_agent_checked: &'static str,
    /// Output panel: a version of VYRON.
    pub log_available: &'static str,
    /// Output panel: no version is newer.
    pub log_up_to_date: &'static str,
    /// A request asked from a file that holds none.
    pub hc_not_http: &'static str,
    /// The part of Rust a project needs is not installed: its server, its
    /// version of Rust.
    pub lsp_missing_component: &'static str,
    /// What to do about it.
    pub lsp_missing_component_help: &'static str,
    pub lsp_working: &'static str,
    pub search_results_one: &'static str,
    pub search_results_one_file: &'static str,
    // Online projects.
    /// Online projects: What opening an online project does.
    pub ol_intro: &'static str,
    /// Online projects: What the tile of the welcome screen adds.
    pub ol_welcome: &'static str,
    /// Online projects: The topic of the guide.
    pub ol_guide: &'static str,
    /// Online projects: The field of the address.
    pub ol_address: &'static str,
    /// Online projects: What the field takes.
    pub ol_address_help: &'static str,
    /// Online projects: The software of a server not known.
    pub ol_server: &'static str,
    /// Online projects: Why the software is asked.
    pub ol_server_help: &'static str,
    /// Online projects: Another software.
    pub ol_server_other: &'static str,
    /// Online projects: Gitea or its sibling.
    pub ol_gitea: &'static str,
    /// Online projects: How the person signs in.
    pub ol_signin: &'static str,
    /// Online projects: The sign-in Git already has.
    pub ol_own: &'static str,
    /// Online projects: What it means.
    pub ol_own_help: &'static str,
    /// Online projects: An SSH address.
    pub ol_own_ssh: &'static str,
    /// Online projects: A token.
    pub ol_token: &'static str,
    /// Online projects: The field of the token.
    pub ol_token_field: &'static str,
    /// Online projects: The rights of a token of GitHub.
    pub ol_rights_github: &'static str,
    /// Online projects: The rights of a token of GitLab.
    pub ol_rights_gitlab: &'static str,
    /// Online projects: The rights of a token of Gitea or Forgejo.
    pub ol_rights_gitea: &'static str,
    /// Online projects: The rights of a token elsewhere.
    pub ol_rights_other: &'static str,
    /// Online projects: The field of the name of the person on the server.
    pub ol_user: &'static str,
    /// Online projects: Keeps the token in the keychain.
    pub ol_keep: &'static str,
    /// Online projects: The token is not kept.
    pub ol_keep_not: &'static str,
    /// Online projects: No keychain on this computer.
    pub ol_no_keychain: &'static str,
    /// Online projects: The keychain refused the token.
    pub ol_not_kept: &'static str,
    /// Online projects: A token is in the keychain: the host.
    pub ol_token_kept: &'static str,
    /// Online projects: A token was given in this session: the host.
    pub ol_token_given: &'static str,
    /// Online projects: Gives another token.
    pub ol_token_other: &'static str,
    /// Online projects: Forgets the token.
    pub ol_token_forget: &'static str,
    /// Online projects: The token was forgotten.
    pub ol_token_forgotten: &'static str,
    /// Online projects: The keychain did not forget the token.
    pub ol_forget_locked: &'static str,
    /// Online projects: Asks for the branches.
    pub ol_see_branches: &'static str,
    /// Online projects: The branch to open.
    pub ol_branch: &'static str,
    /// Online projects: The filter of the branches.
    pub ol_branch_find: &'static str,
    /// Online projects: The first branch of the project.
    pub ol_branch_default: &'static str,
    /// Online projects: The filter finds nothing.
    pub ol_branch_none: &'static str,
    /// Online projects: Opens a branch: the project, the branch.
    pub ol_open_button: &'static str,
    /// Online projects: The project is already here: the project, the branch.
    pub ol_already: &'static str,
    /// Online projects: The two ways.
    pub ol_already_help: &'static str,
    /// Online projects: Goes on with the copy.
    pub ol_resume: &'static str,
    /// Online projects: Takes the online version.
    pub ol_again: &'static str,
    /// Online projects: What goes to the Trash with the copy: the names.
    pub ol_again_ignored: &'static str,
    /// Online projects: Puts the copy in the Trash, and starts again.
    pub ol_again_confirm: &'static str,
    /// Online projects: There is work not published.
    pub ol_again_work: &'static str,
    /// Online projects: Documents of the project have changes.
    pub ol_again_unsaved: &'static str,
    /// Online projects: Other projects in it hold files: their folders.
    pub ol_again_inside: &'static str,
    /// Online projects: Work put aside is nowhere else.
    pub ol_again_aside: &'static str,
    /// Online projects: A terminal is open in it.
    pub ol_again_terminal: &'static str,
    /// Online projects: The host is asked: its name.
    pub ol_asking: &'static str,
    /// Online projects: The files come.
    pub ol_receiving: &'static str,
    /// Online projects: The files are written.
    pub ol_writing: &'static str,
    /// Online projects: What it does: the changes of others and those of the person.
    pub ol_joining: &'static str,
    /// Online projects: The changes leave.
    pub ol_sending: &'static str,
    /// Online projects: The work is being stopped.
    pub ol_stopping: &'static str,
    /// Online projects: A project was opened: its name.
    pub ol_opened: &'static str,
    /// Cloning: The button beside the one that opens a project online.
    pub cl_button: &'static str,
    /// Cloning: The button that picks the folder, then clones: the project, the branch.
    pub cl_button_named: &'static str,
    /// Cloning: What it is, beside a project online.
    pub cl_help: &'static str,
    /// Cloning: It is there: the project, its folder.
    pub cl_done: &'static str,
    /// Cloning: The same, brought with a token: the project, its folder.
    pub cl_done_token: &'static str,
    /// Online projects: The banner of a project not trusted.
    pub ol_trust: &'static str,
    /// Online projects: The title of the card of the Git view.
    pub ol_card: &'static str,
    /// Online projects: What it means.
    pub ol_card_help: &'static str,
    /// Online projects: Nothing to publish.
    pub ol_clean: &'static str,
    /// Online projects: The changes are being looked for.
    pub ol_looking: &'static str,
    /// Online projects: One file not published.
    pub ol_unpublished_one: &'static str,
    /// Online projects: Files not published: how many.
    pub ol_unpublished: &'static str,
    /// Online projects: The status bar: how many files are not published.
    pub ol_to_publish: &'static str,
    /// Online projects: Commits made by hand, not published: how many.
    pub ol_commits: &'static str,
    /// Online projects: Files kept by Git LFS: how many.
    pub ol_special_lfs: &'static str,
    /// Online projects: Submodules: how many.
    pub ol_special_submodules: &'static str,
    /// Online projects: Other projects in it hold files: their folders.
    pub ol_inside: &'static str,
    /// Online projects: Files this system cannot write: how many.
    pub ol_special_absent: &'static str,
    /// Online projects: A document of an online project was saved: its name.
    pub ol_saved: &'static str,
    /// Online projects: Switching or making a branch is refused.
    pub ol_no_switch: &'static str,
    /// Online projects: Amend, rebase, revert and cherry-pick are refused.
    pub ol_no_rewrite: &'static str,
    /// Online projects: A workspace cannot be made.
    pub ol_no_workspace: &'static str,
    /// Online projects: Publish outside an online project.
    pub ol_not_online: &'static str,
    /// Online projects: The copy is being opened.
    pub ol_not_ready: &'static str,
    /// Online projects: Tries again.
    pub ol_try_again: &'static str,
    /// Online projects: Documents could not be saved: their names.
    pub ol_unsaved: &'static str,
    /// Online projects: The documents are being saved.
    pub ol_saving: &'static str,
    /// Online projects: The files to publish.
    pub ol_files: &'static str,
    /// Online projects: Ticks them all.
    pub ol_all: &'static str,
    /// Online projects: Ticks none.
    pub ol_none: &'static str,
    /// Online projects: There is nothing to publish.
    pub ol_nothing: &'static str,
    /// Online projects: No file is chosen.
    pub ol_choose_file: &'static str,
    /// Online projects: Marks a new file as a program.
    pub ol_program: &'static str,
    /// Online projects: The field of the message.
    pub ol_message: &'static str,
    /// Online projects: The hint of the message.
    pub ol_message_hint: &'static str,
    /// Online projects: Where it goes.
    pub ol_where: &'static str,
    /// Online projects: A new branch.
    pub ol_new_branch: &'static str,
    /// Online projects: What it means.
    pub ol_new_branch_help: &'static str,
    /// Online projects: The field of its name.
    pub ol_new_branch_name: &'static str,
    /// Online projects: The branch the copy is on: its name.
    pub ol_current: &'static str,
    /// Online projects: What it means.
    pub ol_current_help: &'static str,
    /// Online projects: Git does not know the person.
    pub ol_identity: &'static str,
    /// Online projects: The name of the person.
    pub ol_name: &'static str,
    /// Online projects: The address of the person.
    pub ol_email: &'static str,
    /// Online projects: Goes to the check.
    pub ol_check: &'static str,
    /// Online projects: Back to the choice.
    pub ol_back: &'static str,
    /// Online projects: What the check shows.
    pub ol_checked: &'static str,
    /// Online projects: The name written with it.
    pub ol_signed: &'static str,
    /// Online projects: The commits made by hand go too.
    pub ol_by_hand: &'static str,
    /// Online projects: The files of these commits.
    pub ol_by_hand_files: &'static str,
    /// Online projects: Publishes one file: the project, the branch.
    pub ol_send_one: &'static str,
    /// Online projects: Publishes files: how many, the project, the branch.
    pub ol_send: &'static str,
    /// Online projects: Publishes the commits alone: the project, the branch.
    pub ol_send_commits: &'static str,
    /// Online projects: The title of the warnings.
    pub ol_warning: &'static str,
    /// Online projects: Why.
    pub ol_warning_help: &'static str,
    /// Online projects: A secret in a file: the file, the line, its beginning.
    pub ol_warning_secret: &'static str,
    /// Online projects: A private file: its name.
    pub ol_warning_private: &'static str,
    /// Online projects: The same in one of the commits made by hand: the warning, its message.
    pub ol_warning_commit: &'static str,
    /// Online projects: The person looked.
    pub ol_warning_ok: &'static str,
    /// Online projects: The mark of a private file, not ticked.
    pub ol_private_mark: &'static str,
    /// Online projects: Why a file cannot be published.
    pub ol_why_lfs: &'static str,
    /// Online projects: Why a file cannot be published.
    pub ol_why_filter: &'static str,
    /// Online projects: Why a file cannot be published.
    pub ol_why_submodule: &'static str,
    /// Online projects: Why a file cannot be published.
    pub ol_why_repository: &'static str,
    /// Online projects: Why a file cannot be published.
    pub ol_why_conflict: &'static str,
    /// Online projects: Why a file cannot be published.
    pub ol_why_name: &'static str,
    /// Online projects: A file that is not text: its sizes before and after.
    pub ol_binary: &'static str,
    /// Online projects: There is no file, before or after.
    pub ol_no_file: &'static str,
    /// Online projects: A file too large to be shown: its size.
    pub ol_too_large: &'static str,
    /// Online projects: A link: where it leads.
    pub ol_link: &'static str,
    /// Online projects: Only the way the file is stored changes.
    pub ol_same_text: &'static str,
    /// Online projects: A file cannot be read: why.
    pub ol_unreadable: &'static str,
    /// Online projects: Published: the branch.
    pub ol_done: &'static str,
    /// Online projects: The copy is on this branch now.
    pub ol_done_here: &'static str,
    /// Online projects: Commits made meanwhile stay on a branch here: the branch, twice.
    pub ol_kept: &'static str,
    /// Online projects: Opens the page that proposes the branch.
    pub ol_propose: &'static str,
    /// Online projects: The same on GitLab.
    pub ol_propose_gitlab: &'static str,
    /// Online projects: What happens then.
    pub ol_propose_help: &'static str,
    /// Online projects: Opens the page of the branch.
    pub ol_see_page: &'static str,
    /// Online projects: The branch moved: its name.
    pub ol_moved: &'static str,
    /// Online projects: The branch is not online any more: its name.
    pub ol_gone: &'static str,
    /// Online projects: The same of the main branch, that nothing replaces: its name.
    pub ol_gone_main: &'static str,
    /// Online projects: The host no longer has the version the copy started from.
    pub ol_restarted: &'static str,
    /// Online projects: Work on a copy in part cannot leave before what others published is in it.
    pub ol_behind: &'static str,
    /// Online projects: Publish on a new branch, beside [`Strings::ol_take`].
    pub ol_on_new: &'static str,
    /// Online projects: Brings in what others changed, after a refusal.
    pub ol_take: &'static str,
    /// Online projects: The same, always there in the Git view; also the title of its window.
    pub ol_take_card: &'static str,
    /// Online projects: What it does first.
    pub ol_take_help: &'static str,
    /// Online projects: Goes on from another branch, its own being gone: that branch.
    pub ol_take_from: &'static str,
    /// Online projects: The agent is at work: nothing is brought in.
    pub ol_take_agent: &'static str,
    /// Online projects: Nothing is new online.
    pub ol_latest: &'static str,
    /// Online projects: What is new online: the branch.
    pub ol_news: &'static str,
    /// Online projects: The files that differ there.
    pub ol_news_files: &'static str,
    /// Online projects: The branch was rewritten online: its name.
    pub ol_rewritten: &'static str,
    /// Online projects: What taking it does.
    pub ol_rewritten_help: &'static str,
    /// Online projects: It is not known whether the branch was rewritten: its name.
    pub ol_unknown: &'static str,
    /// Online projects: The branch is gone, and nothing of it was found in the main one: the branch, the main one twice.
    pub ol_apart: &'static str,
    /// Online projects: Takes a version that may have lost something.
    pub ol_take_new: &'static str,
    /// Online projects: Leaves everything as it is.
    pub ol_not_now: &'static str,
    /// Online projects: What others changed is here.
    pub ol_took: &'static str,
    /// Online projects: The copy is on another branch: its name.
    pub ol_took_left: &'static str,
    /// Online projects: What was published on the branch now gone: that branch, the new one.
    pub ol_took_left_work: &'static str,
    /// Online projects: How many files were written or deleted here.
    pub ol_took_files: &'static str,
    /// Online projects: Files where both sides were put together: their names.
    pub ol_took_joined: &'static str,
    /// Online projects: The commits made by hand are changes again.
    pub ol_took_commits: &'static str,
    /// Online projects: Other projects whose version was changed by hand: their folders.
    pub ol_took_submodules: &'static str,
    /// Online projects: Nothing left this computer.
    pub ol_took_none: &'static str,
    /// Online projects: From there to the choice of what to publish.
    pub ol_to_publish_now: &'static str,
    /// Online projects: Undoes the bringing in.
    pub ol_put_back: &'static str,
    /// Online projects: The same, at the second click.
    pub ol_put_back_sure: &'static str,
    /// Online projects: It was undone.
    pub ol_put_back_done: &'static str,
    /// Online projects: Undoes the undoing.
    pub ol_forth: &'static str,
    /// Online projects: The same, at the second click.
    pub ol_forth_sure: &'static str,
    /// Online projects: What was brought in is here again.
    pub ol_forth_done: &'static str,
    /// Online projects: Files another program was writing: their names.
    pub ol_back_left: &'static str,
    /// Online projects: How many files are left to choose for.
    pub ol_settle: &'static str,
    /// Online projects: What to do with them.
    pub ol_settle_help: &'static str,
    /// Online projects: Once the last of them is settled, nothing being brought in yet.
    pub ol_settle_all: &'static str,
    /// Online projects: Why a file is to settle: the same lines changed.
    pub ol_clash_lines: &'static str,
    /// Online projects: Its lines cannot be put together.
    pub ol_clash_whole: &'static str,
    /// Online projects: Changed here, deleted online.
    pub ol_clash_deleted_online: &'static str,
    /// Online projects: Deleted here, changed online.
    pub ol_clash_deleted_here: &'static str,
    /// Online projects: Taken out of the project here, changed online.
    pub ol_clash_taken_out: &'static str,
    /// Online projects: Ignored by Git here, new online.
    pub ol_clash_ignored: &'static str,
    /// Online projects: Keeps the version of the person.
    pub ol_keep_mine: &'static str,
    /// Online projects: Keeps the version online.
    pub ol_keep_online: &'static str,
    /// Online projects: Deletes a file deleted online.
    pub ol_delete_too: &'static str,
    /// Online projects: Leaves deleted a file changed online.
    pub ol_keep_deleted: &'static str,
    /// Online projects: Leaves out of the project a file changed online.
    pub ol_keep_out: &'static str,
    /// Online projects: Opens a file at its first conflict.
    pub ol_open_file: &'static str,
    /// Online projects: Written beside the marks of a conflict, in ASCII: the version of the person.
    pub ol_side_mine: &'static str,
    /// Online projects: The same: what both started from.
    pub ol_side_before: &'static str,
    /// Online projects: The same: the version online.
    pub ol_side_online: &'static str,
    /// Online projects: How many copies of the work are nowhere else.
    pub ol_aside: &'static str,
    /// Online projects: What they are.
    pub ol_aside_help: &'static str,
    /// Online projects: Lets go of one.
    pub ol_aside_forget: &'static str,
    /// Online projects: The same, at the second click.
    pub ol_aside_forget_sure: &'static str,
    /// Online projects: The new branch exists online: its name.
    pub ol_taken: &'static str,
    /// Online projects: A branch online keeps the name from being used: the name, that branch.
    pub ol_taken_near: &'static str,
    /// Online projects: The branch is protected: its name.
    pub ol_protected: &'static str,
    /// Online projects: A new branch is refused: its name.
    pub ol_protected_new: &'static str,
    /// Online projects: The words of the host.
    pub ol_host_says: &'static str,
    /// Online projects: It is not known whether it arrived.
    pub ol_unsure: &'static str,
    /// Online projects: What to do.
    pub ol_unsure_help: &'static str,
    /// Online projects: Asks the host.
    pub ol_ask_again: &'static str,
    /// Online projects: The person saw them.
    pub ol_arrived: &'static str,
    /// Online projects: The person did not see them.
    pub ol_arrived_not: &'static str,
    /// Online projects: The last publication arrived: the branch.
    pub ol_settled: &'static str,
    /// Online projects: The last publication did not arrive.
    pub ol_settled_not: &'static str,
    /// Online projects: Why a text is not an address.
    pub ol_bad_unreadable: &'static str,
    /// Online projects: Why a text is not an address.
    pub ol_bad_not_secure: &'static str,
    /// Online projects: Why a text is not an address.
    pub ol_bad_folder: &'static str,
    /// Online projects: Why a text is not an address.
    pub ol_bad_no_project: &'static str,
    /// Online projects: Git is not there.
    pub ol_f_no_git: &'static str,
    /// Online projects: Git is too old: its version.
    pub ol_f_old_git: &'static str,
    /// Online projects: The host cannot be reached.
    pub ol_f_network: &'static str,
    /// Online projects: The certificate is not accepted.
    pub ol_f_certificate: &'static str,
    /// Online projects: The sign-in is refused.
    pub ol_f_sign_in: &'static str,
    /// Online projects: No right.
    pub ol_f_forbidden: &'static str,
    /// Online projects: No such project.
    pub ol_f_not_found: &'static str,
    /// Online projects: The project moved.
    pub ol_f_elsewhere: &'static str,
    /// Online projects: SSH does not know the host.
    pub ol_f_host_key: &'static str,
    /// Online projects: SSH knows the host by another key.
    pub ol_f_host_changed: &'static str,
    /// Online projects: The host refuses the SSH key.
    pub ol_f_ssh_key: &'static str,
    /// Online projects: The token is for another host.
    pub ol_f_other_host: &'static str,
    /// Online projects: A token does not work with SSH.
    pub ol_f_no_token: &'static str,
    /// Online projects: The project is empty.
    pub ol_f_empty: &'static str,
    /// Online projects: No such branch: its name.
    pub ol_f_no_branch: &'static str,
    /// Online projects: A bad name: the name.
    pub ol_f_bad_branch: &'static str,
    /// Online projects: The copy has this branch: its name.
    pub ol_f_branch_taken: &'static str,
    /// Online projects: The person stopped it.
    pub ol_f_cancelled: &'static str,
    /// Online projects: The disk said no: why.
    pub ol_f_disk: &'static str,
    /// Online projects: Another program uses the files of the project.
    pub ol_f_used: &'static str,
    /// Online projects: Windows cannot have a file of the project: its name.
    pub ol_f_bad_name: &'static str,
    /// Online projects: Another window has the copy.
    pub ol_f_in_use: &'static str,
    /// Online projects: The copy is damaged.
    pub ol_f_gone: &'static str,
    /// Online projects: A newer VYRON made it.
    pub ol_f_newer: &'static str,
    /// Online projects: The last publication is not settled.
    pub ol_f_pending: &'static str,
    /// Online projects: The copy is on another branch: the one it should be on.
    pub ol_f_switched: &'static str,
    /// Online projects: A merge is not finished.
    pub ol_f_unfinished: &'static str,
    /// Online projects: A file cannot leave: its name, why.
    pub ol_f_blocked: &'static str,
    /// Online projects: No message.
    pub ol_f_no_message: &'static str,
    /// Online projects: The copy changed since the review.
    pub ol_f_changed: &'static str,
    /// Online projects: Something stands where a file must go: that file.
    pub ol_f_in_the_way: &'static str,
    /// Online projects: The work could not be copied aside: why.
    pub ol_f_unkept: &'static str,
    /// Online projects: Bringing in stopped in the middle.
    pub ol_f_halfway: &'static str,
    /// Online projects: The same, and a command moved the branch since.
    pub ol_f_halfway_moved: &'static str,
    /// Online projects: Nothing was sent.
    pub ol_f_lost: &'static str,
    /// Online projects: The host refused: its words.
    pub ol_f_refused: &'static str,
    /// Online projects: What Git said.
    pub ol_f_git: &'static str,
    /// Online projects: The keychain is locked.
    pub ol_f_locked: &'static str,
    /// Online projects: The token is not in the keychain.
    pub ol_f_forgotten: &'static str,
    /// Online projects: The token holds a space.
    pub ol_f_bad_token: &'static str,
    /// Online projects: The work stopped without an answer.
    pub ol_f_unexpected: &'static str,
    /// Online projects: The server answered with a page, not with a project.
    pub ol_f_page: &'static str,
    /// Online projects: The server has too much to do.
    pub ol_f_busy: &'static str,
    /// Online projects: Bitbucket refuses the sign-in.
    pub ol_f_sign_in_bitbucket: &'static str,
    /// Online projects: Azure DevOps refuses the sign-in.
    pub ol_f_sign_in_azure: &'static str,
    /// Online projects: Azure DevOps refuses the SSH key.
    pub ol_f_ssh_key_azure: &'static str,
    /// Online projects: A file that is online only, in place of its content.
    pub oa_page: &'static str,
    /// Online projects: Why a file cannot be published: its online version was never seen.
    pub oa_why_unseen: &'static str,
    /// Online projects: The server sends projects whole only.
    pub oa_no_filter: &'static str,
    /// Online projects: The server does not send a file alone.
    pub oa_no_pieces: &'static str,
    /// Online projects: The server lost this version of a file.
    pub oa_not_there: &'static str,
    /// Online projects: A tool reads every file, and some are online only.
    pub oa_needs_all: &'static str,
    /// Online projects: Downloads a file that is online only, or a folder.
    pub oa_download: &'static str,
    /// Online projects: Downloads the folder a file that is online only is in.
    pub oa_download_folder: &'static str,
    /// Online projects: What the explorer says of a file that is online only.
    pub oa_only_online: &'static str,
    /// Online projects: What the explorer says of a folder that is online only.
    pub oa_only_online_folder: &'static str,
    /// Online projects: Nothing is made at the place of a file that is online only: its name.
    pub oa_exists: &'static str,
    /// Online projects: Something that is online only, or in part, is neither moved nor deleted: its name.
    pub oa_not_whole: &'static str,
    /// Online projects: Which files are online only is not known yet: nothing is made meanwhile.
    pub oa_not_yet: &'static str,
    /// Online projects: Which files are online only cannot be known: why.
    pub oa_not_known: &'static str,
    /// Online projects: What a download left as it was: their names.
    pub oa_kept: &'static str,
    /// Online projects: The files this disk cannot hold beside the others: their names.
    pub oa_not_held: &'static str,
    /// Online projects: What was downloaded is here: how many files.
    pub oa_here: &'static str,
    /// Online projects: The files others moved to a folder that is online only: their names.
    pub oa_now_away: &'static str,
    /// Online projects: What a download ends.
    pub oa_ends_undo: &'static str,
    /// Online projects: How many files of the project were not read by what is shown.
    pub oa_not_searched: &'static str,
    /// Online projects: The same, for one file.
    pub oa_not_searched_one: &'static str,
    /// Online projects: The same, while it is not known which files they are.
    pub oa_not_searched_some: &'static str,
    /// Online projects: Files came or went after a tool read the project.
    pub oa_changed_since: &'static str,
    /// Online projects: Files of tasks or of rules that are only online; {} is their paths.
    pub oa_not_followed: &'static str,
    /// Online projects: Opens a project of which only some folders are downloaded, or their choice again.
    pub oa_choose: &'static str,
    /// Online projects: What it is for.
    pub oa_choose_help: &'static str,
    /// Online projects: The window that chooses folders.
    pub oa_choose_title: &'static str,
    /// Online projects: Why it tells no size.
    pub oa_choose_size: &'static str,
    /// Online projects: The field that searches the folders.
    pub oa_find_folder: &'static str,
    /// Online projects: No folder has the words searched.
    pub oa_no_folder: &'static str,
    /// Online projects: The project has no folder.
    pub oa_no_folders: &'static str,
    /// Online projects: How many files a folder has.
    pub oa_files_in: &'static str,
    /// Online projects: The same, for one file.
    pub oa_files_in_one: &'static str,
    /// Online projects: The same, and how many of them are here.
    pub oa_files_part: &'static str,
    /// Online projects: A folder that is all here.
    pub oa_all_here: &'static str,
    /// Online projects: The whole project is here.
    pub oa_whole: &'static str,
    /// Online projects: Downloads the folders ticked: how many files.
    pub oa_download_some: &'static str,
    /// Online projects: The same, for one file.
    pub oa_download_one: &'static str,
    /// Online projects: Downloads all that is online only.
    pub oa_download_all: &'static str,
    /// Online projects: How much came so far: the size.
    pub oa_downloading: &'static str,
    /// Online projects: Many files were downloaded: how many.
    pub oa_came: &'static str,
    /// Online projects: How many files of the project are online only.
    pub oa_card: &'static str,
    /// Online projects: The same, for one file.
    pub oa_card_one: &'static str,
    /// Online projects: A project takes long to come.
    pub oa_hint: &'static str,
    /// Online projects: What the button beside it does.
    pub oa_hint_button: &'static str,
    /// Online projects: Under a file whose online version was never seen.
    pub oa_compare: &'static str,
    /// Online projects: What the list of the projects says of one that is not all here.
    pub oa_state: &'static str,
    /// Online projects: The same, in full.
    pub oa_state_help: &'static str,
    /// Online projects: What came is not the content of a large file.
    pub ob_wrong: &'static str,
    /// Online projects: The disk has no room for a large file: its size.
    pub ob_disk: &'static str,
    /// Online projects: A program must transform a large file.
    pub ob_needs_program: &'static str,
    /// Online projects: A large file changed while it was downloaded: its name.
    pub ob_changed_meanwhile: &'static str,
    /// Online projects: A large file changed here and online: its name.
    pub ob_both: &'static str,
    /// Online projects: The host does not have the content of a large file.
    pub ob_gone: &'static str,
    /// Online projects: The project used up its large files on the host.
    pub ob_quota: &'static str,
    /// Online projects: The large files are on another server: its name.
    pub ob_other_server: &'static str,
    /// Online projects: The page of a large file that is not here: its size.
    pub ob_page: &'static str,
    /// Online projects: How much of a large file came: that, and its size.
    pub ob_progress: &'static str,
    /// Online projects: The button that stops the download of a large file.
    pub ob_stop: &'static str,
    /// Online projects: An update names a new content of large files: their names.
    pub ob_new_version: &'static str,
    /// Online projects: The host does not let a large file be downloaded.
    pub ob_forbidden: &'static str,
    /// Online projects: What stands for a large file is not in the project.
    pub ob_unknown: &'static str,
    /// Online projects: Files Git was told not to look at were changed: their names.
    pub oh_hidden: &'static str,
    /// Online projects: Other folders work with this copy (`git worktree`): the folders.
    pub oh_elsewhere: &'static str,
    /// Online projects: What goes to the Trash with a copy: a tag, its name.
    pub oh_a_tag: &'static str,
    /// Online projects: What goes to the Trash with a copy: notes of Git, their name.
    pub oh_a_notes: &'static str,
    /// Online projects: What goes to the Trash with a copy: a file only the index has, its path.
    pub oh_a_staged: &'static str,
    /// Online projects: The Trash refused a copy: what the system said.
    pub oh_f_untrashed: &'static str,
    /// Online projects: A copy could not be put back in its place.
    pub oh_f_aside: &'static str,
    /// Online projects: A folder of a copy cannot be read: its path.
    pub oh_f_unread: &'static str,
    /// Online projects: Tags alone lead to commits not known to be online: their names.
    pub oh_tagged: &'static str,
    /// Online projects: The Trash copied a copy and could not delete all of it here: what the system said, and where the rest is.
    pub oh_f_half_trashed: &'static str,
    /// Online projects: What to do when another window uses a project to be taken away or updated.
    pub oh_other_window: &'static str,
    /// Online projects: What to do while VYRON is at work in the project.
    pub oh_busy: &'static str,
    /// Online projects: What to do when text not saved of a closed window waits; `{}`: the files.
    pub oh_kept: &'static str,
    /// Online projects: The same, when that text cannot be read.
    pub oh_kept_unread: &'static str,
    /// Online projects: A project not open was updated; `{}`: its name.
    pub oh_updated: &'static str,
    /// Online projects: An update that is not a simple one.
    pub oh_update_open: &'static str,
    /// Online projects: While the past commits of a project come.
    pub oh_past_working: &'static str,
    /// Online projects: They came.
    pub oh_past_done: &'static str,
    /// Online projects: The same, but a command that reads them waits for the trust.
    pub oh_trust: &'static str,
    /// Online projects: They could not all come.
    pub oh_cut: &'static str,
    /// Online projects: A project was taken away; `{}`: its name.
    pub oh_removed: &'static str,
    /// Online projects: It went to the Trash; `{}`: its name, then the one it has there.
    pub oh_in_trash: &'static str,
    /// Online projects: What the window of the projects kept here is for.
    pub oh_help: &'static str,
    /// Online projects: No project is kept here.
    pub oh_none: &'static str,
    /// Online projects: How many projects, and what they take on the disk.
    pub oh_total: &'static str,
    /// Online projects: The same for one project; `{}`: what it takes.
    pub oh_total_one: &'static str,
    /// Online projects: While the size of a project is measured.
    pub oh_measuring: &'static str,
    /// Online projects: What the files of a project take, then what Git keeps.
    pub oh_size: &'static str,
    /// Online projects: What a command says when the project was not looked at yet.
    pub oh_looking: &'static str,
    /// Online projects: State of a project: work that is only here.
    pub oh_state_work: &'static str,
    /// Online projects: State of a project: it is the one open.
    pub oh_state_here: &'static str,
    /// Online projects: State of a project: another window has it.
    pub oh_state_other: &'static str,
    /// Online projects: State of a project: all its past commits are here.
    pub oh_state_past: &'static str,
    /// Online projects: Opens the project chosen.
    pub oh_open: &'static str,
    /// Online projects: Brings in what is new online in the project chosen.
    pub oh_update: &'static str,
    /// Online projects: While it does.
    pub oh_updating: &'static str,
    /// Online projects: Opens the project, then does it there with the person.
    pub oh_open_update: &'static str,
    /// Online projects: Brings all the past commits of a project.
    pub oh_past: &'static str,
    /// Online projects: What that means, before it is asked.
    pub oh_past_help: &'static str,
    /// Online projects: Why a command that reads the past commits does not run.
    pub oh_needs: &'static str,
    /// Online projects: What to do when the server asks who the person is.
    pub oh_sign_in: &'static str,
    /// Online projects: Goes where a token is given.
    pub oh_sign_in_go: &'static str,
    /// Online projects: Why Changelog Writer does not run.
    pub oh_no_versions: &'static str,
    /// Online projects: Asks to take a project away.
    pub oh_remove: &'static str,
    /// Online projects: While what it would lose is looked for.
    pub oh_remove_looking: &'static str,
    /// Online projects: The question when nothing would go with it; `{}`: its name.
    pub oh_remove_sure: &'static str,
    /// Online projects: What VYRON cannot see before a project goes.
    pub oh_other_programs: &'static str,
    /// Online projects: Takes it away.
    pub oh_remove_go: &'static str,
    /// Online projects: The question when something would go with it, before the list.
    pub oh_also: &'static str,
    /// Online projects: What going to the Trash means.
    pub oh_trash_help: &'static str,
    /// Online projects: Sends it there.
    pub oh_trash_go: &'static str,
    /// Online projects: While it goes.
    pub oh_removing: &'static str,
    /// Online projects: A copy VYRON cannot read; `{}`: its folder.
    pub oh_broken: &'static str,
    /// Online projects: The Trash was taking a project when VYRON was closed; `{}`: where the rest is.
    pub oh_f_half_cut: &'static str,
    /// Online projects: In the list, a project with text typed that is not on the disk.
    pub oh_state_unsaved: &'static str,
    /// Online projects: In the list, a project with nothing to publish, but with things VYRON never publishes.
    pub oh_state_apart: &'static str,
    /// Online projects: The same, for the project chosen: the names of these things.
    pub oh_only_here: &'static str,
    /// Online projects: The window was closed and something more would go with the project: it stayed. `{}`: its name.
    pub oh_asked_again: &'static str,
    /// Online projects: An update made from the list left files for the person to settle.
    pub oh_to_settle: &'static str,
    /// Online projects: A message about a project that is not the one shown: its name, then the message.
    pub oh_about: &'static str,
    /// Online projects: The window is asked to close while a project is being removed.
    pub oh_closing: &'static str,
    /// The window is asked to close while a tool changes many files of the project.
    pub closing_writes: &'static str,
    /// Accounts of online projects: The state could not be written: the token is not kept.
    pub ac_not_written: &'static str,
    /// Accounts of online projects: The token of a site was forgotten: the site.
    pub ac_forgotten: &'static str,
    /// Accounts of online projects: The same, during a publication: the site.
    pub ac_forgotten_sending: &'static str,
    /// Accounts of online projects: The keychain did not erase a token: the site.
    pub ac_refused: &'static str,
    /// Accounts of online projects: There is no keychain to erase a token from: the site.
    pub ac_refused_none: &'static str,
    /// Accounts of online projects: No keychain, though a token was kept.
    pub ac_f_no_keychain: &'static str,
    /// Accounts of online projects: A token is known already: the site.
    pub ac_replaces_token: &'static str,
    /// Accounts of online projects: Goes to the screen before.
    pub ac_back: &'static str,
    /// Accounts of online projects: Where a token is made on GitHub, and its rights.
    pub ac_rights_github: &'static str,
    /// Accounts of online projects: The same on GitLab: its rights.
    pub ac_rights_gitlab: &'static str,
    /// Accounts of online projects: The same on Gitea and Forgejo: its rights.
    pub ac_rights_gitea: &'static str,
    /// Accounts of online projects: The same on Bitbucket: its rights.
    pub ac_rights_bitbucket: &'static str,
    /// Accounts of online projects: The same on Azure DevOps: its right.
    pub ac_rights_azure: &'static str,
    /// Accounts of online projects: The same on Bitbucket Data Center: its rights.
    pub ac_rights_bitbucket_server: &'static str,
    /// Accounts of online projects: Opens the list of the projects of the person.
    pub ac_choose: &'static str,
    /// Accounts of online projects: What it is for.
    pub ac_choose_help: &'static str,
    /// Accounts of online projects: Opens a project by its address.
    pub ac_by_address: &'static str,
    /// Accounts of online projects: The title of the choice of the site.
    pub ac_site_title: &'static str,
    /// Accounts of online projects: The field of the address of the site.
    pub ac_site: &'static str,
    /// Accounts of online projects: What to write in it.
    pub ac_site_help: &'static str,
    /// Accounts of online projects: It is not an address.
    pub ac_site_bad: &'static str,
    /// Accounts of online projects: An address of Azure DevOps names no organization.
    pub ac_azure_org: &'static str,
    /// Accounts of online projects: Goes on.
    pub ac_next: &'static str,
    /// Accounts of online projects: VYRON finds out what the server is: the site.
    pub ac_looking: &'static str,
    /// Accounts of online projects: A token is known already: the site.
    pub ac_has_token: &'static str,
    /// Accounts of online projects: Uses it.
    pub ac_use_token: &'static str,
    /// Accounts of online projects: The token known does not allow listing.
    pub ac_cannot_list: &'static str,
    /// Accounts of online projects: A site whose projects VYRON cannot list.
    pub ac_not_listed: &'static str,
    /// Accounts of online projects: The server does not tell what it is: the site.
    pub ac_unknown: &'static str,
    /// Accounts of online projects: Where to find it.
    pub ac_unknown_help: &'static str,
    /// Accounts of online projects: The field of the address of the server.
    pub ac_server_at: &'static str,
    /// Accounts of online projects: When to add a folder.
    pub ac_server_at_help: &'static str,
    /// Accounts of online projects: The label of the address of a collection of Azure DevOps Server.
    pub ac_collection: &'static str,
    /// Accounts of online projects: An example of one.
    pub ac_collection_help: &'static str,
    /// Accounts of online projects: The title of the token: the site.
    pub ac_token_title: &'static str,
    /// Accounts of online projects: What a token is.
    pub ac_token_what: &'static str,
    /// Accounts of online projects: First step.
    pub ac_step_page: &'static str,
    /// Accounts of online projects: Opens the page of the tokens in the browser.
    pub ac_open_page: &'static str,
    /// Accounts of online projects: Second step, when the page has the rights chosen.
    pub ac_step_ticked: &'static str,
    /// Accounts of online projects: Second step, when the person chooses them.
    pub ac_step_tick: &'static str,
    /// Accounts of online projects: What else to choose on GitHub.
    pub ac_step_github: &'static str,
    /// Accounts of online projects: What to choose on the page of Bitbucket.
    pub ac_step_bitbucket: &'static str,
    /// Accounts of online projects: What else the page of Azure DevOps asks, and what to do where tokens are forbidden.
    pub ac_step_azure: &'static str,
    /// Accounts of online projects: Where to go from the page of the account of Bitbucket Data Center.
    pub ac_step_bitbucket_server: &'static str,
    /// Accounts of online projects: No real account was tried on this site yet.
    pub ac_untried: &'static str,
    /// Accounts of online projects: The same, for a server that is not a public site: its software.
    pub ac_untried_server: &'static str,
    /// Accounts of online projects: The end date of a token.
    pub ac_step_date: &'static str,
    /// Accounts of online projects: Third step.
    pub ac_step_paste: &'static str,
    /// Accounts of online projects: Connects the account.
    pub ac_connect: &'static str,
    /// Accounts of online projects: An account is connected already: the site, its name.
    pub ac_replaces: &'static str,
    /// Accounts of online projects: The server is being asked: the site.
    pub ac_connecting: &'static str,
    /// Accounts of online projects: The keychain is being read.
    pub ac_keychain: &'static str,
    /// Accounts of online projects: The label of the choice of the account.
    pub ac_account: &'static str,
    /// Accounts of online projects: Opens the list of the accounts.
    pub ac_manage: &'static str,
    /// Accounts of online projects: Reads the list of the projects again.
    pub ac_refresh: &'static str,
    /// Accounts of online projects: The field that searches the projects.
    pub ac_find: &'static str,
    /// Accounts of online projects: The list is being read.
    pub ac_loading: &'static str,
    /// Accounts of online projects: The server is being searched.
    pub ac_searching: &'static str,
    /// Accounts of online projects: Why a search is long.
    pub ac_slow: &'static str,
    /// Accounts of online projects: Stops it.
    pub ac_stop: &'static str,
    /// Accounts of online projects: Reads the next part of the list.
    pub ac_more: &'static str,
    /// Accounts of online projects: Goes on with a search.
    pub ac_more_find: &'static str,
    /// Accounts of online projects: The token shows no project.
    pub ac_none: &'static str,
    /// Accounts of online projects: Nothing has these words: the words.
    pub ac_none_found: &'static str,
    /// Accounts of online projects: Nothing has them so far: the words.
    pub ac_none_yet: &'static str,
    /// Accounts of online projects: Some projects are missing.
    pub ac_incomplete: &'static str,
    /// Accounts of online projects: Why a project can be missing on GitHub.
    pub ac_github_missing: &'static str,
    /// Accounts of online projects: The order of the projects of Bitbucket, and which can be missing.
    pub ac_order_workspace: &'static str,
    /// Accounts of online projects: Under a list of Azure DevOps: the order it is in, and why.
    pub ac_order_name: &'static str,
    /// Accounts of online projects: Under a list in the order of the server, that says no date.
    pub ac_order_server: &'static str,
    /// Accounts of online projects: A mark: a private project.
    pub ac_private: &'static str,
    /// Accounts of online projects: A mark: a project for the members of the site.
    pub ac_internal: &'static str,
    /// Accounts of online projects: A mark: an archived project.
    pub ac_archived: &'static str,
    /// Accounts of online projects: A mark: an empty project.
    pub ac_empty: &'static str,
    /// Accounts of online projects: A mark: the account may not read the files of the project.
    pub ac_closed: &'static str,
    /// Accounts of online projects: The account may not read the files of the project chosen.
    pub ac_f_closed: &'static str,
    /// Accounts of online projects: A mark: a project its site keeps closed to everyone for now.
    pub ac_disabled: &'static str,
    /// Accounts of online projects: That project was chosen: why nobody can open it.
    pub ac_f_disabled: &'static str,
    /// Accounts of online projects: What an archived project does not allow.
    pub ac_archived_note: &'static str,
    /// Accounts of online projects: What a click on a project does.
    pub ac_pick: &'static str,
    /// Accounts of online projects: The token does not allow publishing.
    pub ac_read_only: &'static str,
    /// Accounts of online projects: The token only shows public projects.
    pub ac_public_only: &'static str,
    /// Accounts of online projects: The address of a project cannot be read.
    pub ac_f_address: &'static str,
    /// Accounts of online projects: The title of the accounts.
    pub ac_accounts: &'static str,
    /// Accounts of online projects: Connects another site.
    pub ac_other: &'static str,
    /// Accounts of online projects: Shows the projects of an account.
    pub ac_see: &'static str,
    /// Accounts of online projects: A token without an account.
    pub ac_bare: &'static str,
    /// Accounts of online projects: Where a token is: the keychain.
    pub ac_in_keychain: &'static str,
    /// Accounts of online projects: Where a token is: the memory.
    pub ac_in_memory: &'static str,
    /// Accounts of online projects: Opens the page where the tokens are deleted.
    pub ac_site_tokens: &'static str,
    /// Accounts of online projects: Forgets an account.
    pub ac_forget: &'static str,
    /// Accounts of online projects: What forgetting does: the site.
    pub ac_forget_ask: &'static str,
    /// Accounts of online projects: The keychain is erasing a token.
    pub ac_forgetting: &'static str,
    /// Accounts of online projects: The server refuses the token: the site.
    pub ac_f_token: &'static str,
    /// Accounts of online projects: The same on Azure DevOps, that gives no reason: the organization, and the right.
    pub ac_f_token_azure: &'static str,
    /// Accounts of online projects: The same on Bitbucket Data Center, that says it of a token without the right too: the site, the rights.
    pub ac_f_token_server: &'static str,
    /// Accounts of online projects: The token lacks a right: its name.
    pub ac_f_right: &'static str,
    /// Accounts of online projects: The token lacks a right that is not named.
    pub ac_f_right_unsaid: &'static str,
    /// Accounts of online projects: Too many requests: the site, how long to wait.
    pub ac_f_too_many: &'static str,
    /// Accounts of online projects: The list is not found: the site.
    pub ac_f_not_found: &'static str,
    /// Accounts of online projects: The same on Azure DevOps: the address, whose name may be mistyped.
    pub ac_f_no_org: &'static str,
    /// Accounts of online projects: The site sends to another one: its address.
    pub ac_f_moved: &'static str,
    /// Accounts of online projects: The site sends to another page.
    pub ac_f_moved_unsaid: &'static str,
    /// Accounts of online projects: No site has this name: the site.
    pub ac_f_name: &'static str,
    /// Accounts of online projects: Nothing answers: the site.
    pub ac_f_refused: &'static str,
    /// Accounts of online projects: The site is too slow: the site.
    pub ac_f_slow: &'static str,
    /// Accounts of online projects: It does not answer in https: the site.
    pub ac_f_not_https: &'static str,
    /// Accounts of online projects: The proxy does not answer, or refuses.
    pub ac_f_proxy: &'static str,
    /// Accounts of online projects: It is another software: the site, the software expected.
    pub ac_f_kind: &'static str,
    /// Accounts of online projects: Its answer cannot be read: the site.
    pub ac_f_unreadable: &'static str,
    /// Accounts of online projects: No workspace takes this token: the site.
    pub ac_f_kept_out: &'static str,
    /// Accounts of online projects: The same on a server of a company: the account may not use it any more. The site.
    pub ac_f_kept_out_server: &'static str,
    /// Accounts of online projects: Something in front of it refuses: the site.
    pub ac_f_wall: &'static str,
    /// Accounts of online projects: It answers with an error: the site, the number.
    pub ac_f_status: &'static str,
    /// Accounts of online projects: Uses the address the site sends to.
    pub ac_use_address: &'static str,
    /// Accounts of online projects: The list shows the project, and Git is refused: the rights.
    pub ac_f_git: &'static str,
    /// Accounts of online projects: The same, for a project not found: the project, the rights.
    pub ac_f_gone: &'static str,
    /// Accounts of online projects: the guide of the online projects.
    pub ac_guide: &'static str,
    // End of online projects.
    // ── What VYRON keeps ──────────────────────────────────────────────────
    /// Files VYRON keeps: The state was read from the copy before it.
    pub sf_state_previous: &'static str,
    /// Files VYRON keeps: Neither the state nor its copy can be read: where the damaged file is.
    pub sf_state_lost: &'static str,
    /// Files VYRON keeps: A newer VYRON wrote the state.
    pub sf_state_newer: &'static str,
    /// Files VYRON keeps: An older VYRON wrote the state: the trust in the folders was taken from the copy, or taken away.
    pub sf_older_passed: &'static str,
    /// Files VYRON keeps: The first launch that knows the trust: the folders opened before have it.
    pub sf_known_trusted: &'static str,
    /// Files VYRON keeps: The system does not let the state be read.
    pub sf_state_closed: &'static str,
    /// Files VYRON keeps: The state cannot be written: its file.
    pub sf_state_not_saved: &'static str,
    /// Files VYRON keeps: The settings file has an error: a change is not written.
    pub sf_settings_not_saved: &'static str,
    /// Files VYRON keeps: The settings file was empty. The place is that of the file.
    pub sf_settings_empty: &'static str,
    /// Files VYRON keeps: The file of the keys cannot be read: where it is now.
    pub sf_keys_lost: &'static str,
    /// Files VYRON keeps: The list of the folders refused cannot be read.
    pub sf_refused_lost: &'static str,
    /// Files VYRON keeps: The list of the extensions was read from the copy before it.
    pub sf_extensions_previous: &'static str,
    /// Files VYRON keeps: Some documents kept aside cannot be read: where they are now.
    pub sf_unsaved_lost: &'static str,
    /// Files VYRON keeps: A newer VYRON wrote this file, which stays as it is: where it is.
    pub sf_kept_newer: &'static str,
    /// The identity of a project: The list of the projects cannot be read: where it is now.
    pub pj_lost: &'static str,
    /// The identity of a project: Asks whether the folder open is the project that was in another place: that place.
    pub pj_question: &'static str,
    /// The identity of a project: What a yes and a no do.
    pub pj_question_more: &'static str,
    /// The identity of a project: The button that says yes.
    pub pj_yes: &'static str,
    /// The identity of a project: The button that says no.
    pub pj_no: &'static str,
    /// The identity of a project: What was known of the other one is here now.
    pub pj_joined: &'static str,
    /// Files VYRON keeps: A newer VYRON wrote the list of the folders refused.
    pub sf_refused_newer: &'static str,
    /// Files VYRON keeps: The shortcuts for commands that are not known: the names of the commands.
    pub sf_unknown_shortcut: &'static str,
    /// Files VYRON keeps: Closes the messages.
    pub sf_got_it: &'static str,
    /// Files VYRON keeps: A file of a project was written by a newer VYRON.
    pub sf_newer_file: &'static str,
    /// Files the agent touched: A change that cannot be undone, in the place of its button.
    pub fk_no_undo: &'static str,
    /// Files the agent touched: Writes a change though what it replaces has no copy.
    pub fk_write_anyway: &'static str,
    /// Files the agent touched: A change not undone: what the file holds now has no copy.
    pub fk_undo_not_kept: &'static str,
    /// Files the agent touched: Undoes it all the same.
    pub fk_undo_anyway: &'static str,
    /// Files the agent touched: The agent asks to delete a private file, whose copy is kept.
    pub fk_ask_private: &'static str,
    /// Files the agent touched: The agent asks to delete a file that has no copy: why ({}).
    pub fk_ask_delete: &'static str,
    /// Files the agent touched: The agent asks to change a file that has no copy: why ({}).
    pub fk_ask_change: &'static str,
    /// Files the agent touched: Why a file has no copy: too large.
    pub fk_why_large: &'static str,
    /// Files the agent touched: Why a file has no copy: no room left for the copies.
    pub fk_why_full: &'static str,
    /// Files the agent touched: Why a file has no copy: another program writes it.
    pub fk_why_changing: &'static str,
    /// Files the agent touched: Why a file has no copy: it cannot be read.
    pub fk_why_unreadable: &'static str,
    /// Files the agent touched: Why a file has no copy: a pipe, a device.
    pub fk_why_not_file: &'static str,
    /// Files the agent touched: Why a file has no copy: the disk said no, and why ({}).
    pub fk_why_disk: &'static str,
    /// Files the agent touched: Why a file has no copy: VYRON keeps nothing on this computer.
    pub fk_why_nowhere: &'static str,
    /// AI Journal: the title of the window.
    pub aj_title: &'static str,
    /// AI Journal: what it is.
    pub aj_intro: &'static str,
    /// AI Journal: the hint of the search.
    pub aj_search: &'static str,
    /// AI Journal: the tasks of all the projects.
    pub aj_everywhere: &'static str,
    /// AI Journal: the journal is being read.
    pub aj_loading: &'static str,
    /// AI Journal: nothing is written yet.
    pub aj_empty: &'static str,
    /// AI Journal: reads the lines before.
    pub aj_older: &'static str,
    /// AI Journal: a task whose request is not among the lines read.
    pub aj_no_request: &'static str,
    /// AI Journal: the check found nothing: how many lines.
    pub aj_intact: &'static str,
    /// AI Journal: what the check does not prove.
    pub aj_limits: &'static str,
    /// AI Journal: the check found something.
    pub aj_altered: &'static str,
    /// AI Journal: a line is not as it was written.
    pub aj_changed_line: &'static str,
    /// AI Journal: a line is not there.
    pub aj_missing_line: &'static str,
    /// AI Journal: lines are not there.
    pub aj_missing_lines: &'static str,
    /// AI Journal: the file that says which line is the last is not there.
    pub aj_no_end: &'static str,
    /// AI Journal: more faults, not named.
    pub aj_others: &'static str,
    /// AI Journal: erases the journal.
    pub aj_erase: &'static str,
    /// AI Journal: before it is erased.
    pub aj_erase_sure: &'static str,
    /// AI Journal: it is erased: how many lines.
    pub aj_erased_all: &'static str,
    /// AI Journal: the file was damaged: where it is kept.
    pub aj_damaged: &'static str,
    /// AI Journal: a newer VYRON wrote it.
    pub aj_newer: &'static str,
    /// AI Journal: it cannot be written: why.
    pub aj_not_written: &'static str,
    /// AI Journal: it cannot be read: why.
    pub aj_not_read: &'static str,
    /// AI Journal: an action, done or only wanted: a folder listed, a
    /// reading, a search, a change, a file made, deleted, moved, a command,
    /// the tests, the Internet, something else.
    pub aj_actions: [&'static str; 13],
    /// AI Journal: what left for the model.
    pub aj_sent: &'static str,
    /// AI Journal: what came of an action.
    pub aj_came: &'static str,
    /// AI Journal: an action failed.
    pub aj_failed: &'static str,
    /// AI Journal: the agent asks for the leave to do this.
    pub aj_asks: &'static str,
    /// AI Journal: the agent reached a limit.
    pub aj_asks_more: &'static str,
    /// AI Journal: an agent that does not ask before it acts.
    pub aj_asks_free: &'static str,
    /// AI Journal: the person agreed.
    pub aj_yes: &'static str,
    /// AI Journal: the person agreed, for the next times too.
    pub aj_yes_always: &'static str,
    /// AI Journal: the person did not agree.
    pub aj_no: &'static str,
    /// AI Journal: held: the folder is not trusted.
    pub aj_held_trust: &'static str,
    /// AI Journal: held: the project was left.
    pub aj_held_left: &'static str,
    /// AI Journal: held: no copy could be made.
    pub aj_held_copy: &'static str,
    /// AI Journal: held: no container could be made for the copy.
    pub aj_held_twin: &'static str,
    /// AI Journal: held: nobody answered.
    pub aj_held_answer: &'static str,
    /// AI Journal: held for another reason.
    pub aj_held: &'static str,
    /// AI Journal: files the agent changed.
    pub aj_changed: &'static str,
    /// AI Journal: the same, in its copy of the project.
    pub aj_changed_copy: &'static str,
    /// AI Journal: the person accepted changes.
    pub aj_accepted: &'static str,
    /// AI Journal: the person accepted a part of the changes.
    pub aj_accepted_part: &'static str,
    /// AI Journal: the person kept changes already written.
    pub aj_kept: &'static str,
    /// AI Journal: the person refused changes.
    pub aj_refused: &'static str,
    /// AI Journal: the person undid changes.
    pub aj_undone: &'static str,
    /// AI Journal: a task ended well.
    pub aj_ended: &'static str,
    /// A mission was done, and its tests prove it.
    pub aj_ended_proved: &'static str,
    /// A mission was done, and no test proves it.
    pub aj_ended_unproved: &'static str,
    /// AI Journal: a question was answered.
    pub aj_answered: &'static str,
    /// AI Journal: a task was stopped.
    pub aj_stopped: &'static str,
    /// AI Journal: a task reached its limit.
    pub aj_limit: &'static str,
    /// AI Journal: a task failed.
    pub aj_ended_badly: &'static str,
    /// AI Journal: a line of the journal: it was erased, of how many lines.
    pub aj_erased: &'static str,
    /// AI Journal: a line of the journal: the file was damaged.
    pub aj_restarted: &'static str,
    /// AI Journal: a line of the journal: lines were not there any more.
    pub aj_broken: &'static str,
    /// Files the agent touched: The title of the window.
    pub fk_title: &'static str,
    /// Files the agent touched: What is kept, under the title.
    pub fk_intro: &'static str,
    /// Files the agent touched: The search field.
    pub fk_search: &'static str,
    /// Files the agent touched: The copies of the folder open.
    pub fk_here: &'static str,
    /// Files the agent touched: The copies of the other folders.
    pub fk_elsewhere: &'static str,
    /// Files the agent touched: Nothing to find in this folder.
    pub fk_empty: &'static str,
    /// Files the agent touched: There are copies, and nothing left to put back.
    pub fk_as_before: &'static str,
    /// Files the agent touched: The copies, or some of them, could not be read.
    pub fk_unread: &'static str,
    /// Files the agent touched: The copies are being read.
    pub fk_loading: &'static str,
    /// Files the agent touched: What the agent did to a file: deleted.
    pub fk_deleted: &'static str,
    /// Files the agent touched: What the agent did to a file: changed.
    pub fk_changed: &'static str,
    /// Files the agent touched: What the agent did to a file: made, there is nothing to put back.
    pub fk_made: &'static str,
    /// Files the agent touched: What was done to a file: a command of the agent touched it.
    pub fk_by_command: &'static str,
    /// Files the agent touched: What was done to a file: it was copied, nobody knows what came next.
    pub fk_perhaps: &'static str,
    /// Files the agent touched: What was done to a file: it was replaced when another one was put back.
    pub fk_replaced: &'static str,
    /// Files the agent touched: Puts a file back in the project.
    pub fk_put_back: &'static str,
    /// Files the agent touched: Opens the text of a copy in a new tab.
    pub fk_look: &'static str,
    /// Files the agent touched: Saves a copy in a place the person picks.
    pub fk_save_as: &'static str,
    /// Files the agent touched: Asked before a file that changed ({}) is replaced by its copy.
    pub fk_replace: &'static str,
    /// Files the agent touched: Asked before a copy of another project ({}) goes in the folder open.
    pub fk_other_folder: &'static str,
    /// Files the agent touched: No folder is open to put a file back in.
    pub fk_no_folder: &'static str,
    /// Files the agent touched: A file ({}) is open with changes not saved: it is not replaced.
    pub fk_unsaved: &'static str,
    /// Files the agent touched: The place of a copy ({}) is not in the folder open.
    pub fk_outside: &'static str,
    /// Files the agent touched: A file ({}) was put back.
    pub fk_done: &'static str,
    /// Files the agent touched: A file ({}) was not put back: why ({}).
    pub fk_not_done: &'static str,
    /// Files the agent touched: The bytes of a copy are not the ones that were kept.
    pub fk_damaged: &'static str,
    /// Files the agent touched: Copies written by a newer VYRON.
    pub fk_newer: &'static str,
    /// Files the agent touched: The space the copies shown take ({}).
    pub fk_room: &'static str,
    /// Files the agent touched: Deletes copies.
    pub fk_forget: &'static str,
    /// Files the agent touched: Asked before copies are deleted.
    pub fk_forget_sure: &'static str,
    /// Files the agent touched: The copies of a task at work are deleted when it is done.
    pub fk_forget_later: &'static str,
    /// Files the agent touched: Under the files of a task, opens the window of the copies.
    pub fk_find_again: &'static str,
    /// Files the agent touched: Under a command that waits for a yes: what is copied first.
    pub fk_command: &'static str,
    /// Files the agent touched: Under a command that waits for a yes: what is not copied ({}).
    pub fk_command_not: &'static str,
    /// Files the agent touched: The last of the names not copied: how many more files ({}).
    pub fk_beyond: &'static str,
    /// Files the agent touched: Asked after a yes, when files ({}) could not be copied, and why ({}).
    pub fk_command_failed: &'static str,
    /// Files the agent touched: Under a command that waits for a yes: nothing can be copied.
    pub fk_command_unknown: &'static str,
    /// Another computer (SSH): The title of the topic of the guide.
    pub ss_card: &'static str,
    /// Another computer (SSH): The guide.
    pub ss_guide: &'static str,
    /// Another computer (SSH): Above the field of the address.
    pub ss_address: &'static str,
    /// Another computer (SSH): Under the field of the address.
    pub ss_help: &'static str,
    /// Another computer (SSH): The button that opens the folder.
    pub ss_open: &'static str,
    /// Another computer (SSH): Above the computers of the settings of ssh.
    pub ss_hosts: &'static str,
    /// Another computer (SSH): The title of the folders opened before.
    pub ss_copies: &'static str,
    /// Another computer (SSH): One file is not there yet.
    pub ss_left_one: &'static str,
    /// Another computer (SSH): Files ({}) are not there yet.
    pub ss_left: &'static str,
    /// Another computer (SSH): An address without a computer.
    pub ss_w_no_host: &'static str,
    /// Another computer (SSH): An address with a wrong name.
    pub ss_w_name: &'static str,
    /// Another computer (SSH): An address with a wrong port.
    pub ss_w_port: &'static str,
    /// Another computer (SSH): An address with a wrong folder.
    pub ss_w_folder: &'static str,
    /// Another computer (SSH): Connecting to a computer ({}).
    pub ss_connecting: &'static str,
    /// Another computer (SSH): Reading the names of the files on a computer ({}).
    pub ss_reading: &'static str,
    /// Another computer (SSH): A computer ({}) was never met: its question.
    pub ss_unknown: &'static str,
    /// Another computer (SSH): Above the fingerprint of a computer.
    pub ss_fingerprint: &'static str,
    /// Another computer (SSH): Under the fingerprint of a computer.
    pub ss_compare_it: &'static str,
    /// Another computer (SSH): The button: it is the right computer.
    pub ss_right_one: &'static str,
    /// Another computer (SSH): A computer ({}), or ssh for it, asks something.
    pub ss_asked: &'static str,
    /// Another computer (SSH): A key is to be touched, for a computer ({}).
    pub ss_touch: &'static str,
    /// Another computer (SSH): The name of the field of the answer.
    pub ss_answer: &'static str,
    /// Another computer (SSH): Under the field of the answer.
    pub ss_kept_until: &'static str,
    /// Another computer (SSH): The button: yes.
    pub ss_yes: &'static str,
    /// Another computer (SSH): The button that sends the answer.
    pub ss_go_on: &'static str,
    /// Another computer (SSH): This computer has no ssh.
    pub ss_no_program: &'static str,
    /// Another computer (SSH): The same on Windows.
    pub ss_no_program_windows: &'static str,
    /// Another computer (SSH): ssh did not start, and why ({}).
    pub ss_not_started: &'static str,
    /// Another computer (SSH): A computer ({}) was not said to be the right one.
    pub ss_not_known: &'static str,
    /// Another computer (SSH): A computer ({}) has another key.
    pub ss_another_key: &'static str,
    /// Another computer (SSH): A computer ({}) refused the person.
    pub ss_refused: &'static str,
    /// Another computer (SSH): No computer has this name ({}).
    pub ss_no_host: &'static str,
    /// Another computer (SSH): A computer ({}) does not answer.
    pub ss_silent: &'static str,
    /// Another computer (SSH): A computer ({}) gives no files.
    pub ss_no_sftp: &'static str,
    /// Another computer (SSH): A computer ({}) and what ssh or it says ({}).
    pub ss_failed: &'static str,
    /// Another computer (SSH): The folder on a computer ({}) is not for the person.
    pub ss_denied_folder: &'static str,
    /// Another computer (SSH): A computer ({}) has no such folder.
    pub ss_no_folder: &'static str,
    /// Another computer (SSH): On a computer ({}), it is not a folder.
    pub ss_not_folder: &'static str,
    /// Another computer (SSH): The folder holds more files than the most ({}).
    pub ss_too_many: &'static str,
    /// Another computer (SSH): This computer could not write, and why ({}).
    pub ss_disk: &'static str,
    /// Another computer (SSH): The copy is of a newer VYRON.
    pub ss_newer: &'static str,
    /// Another computer (SSH): The copy is of another folder.
    pub ss_other_copy: &'static str,
    /// Another computer (SSH): Another window uses the copy.
    pub ss_busy: &'static str,
    /// Another computer (SSH): A computer ({}) asks something, and VYRON connects by itself.
    pub ss_asks: &'static str,
    /// Another computer (SSH): There is no connection with a computer ({}).
    pub ss_offline: &'static str,
    /// Another computer (SSH): The connection with a computer ({}) fell.
    pub ss_lost: &'static str,
    /// Another computer (SSH): The same, one file waiting.
    pub ss_lost_one: &'static str,
    /// Another computer (SSH): The connection with a computer ({}) fell, files ({}) waiting.
    pub ss_lost_files: &'static str,
    /// Another computer (SSH): A computer ({}) is back.
    pub ss_back: &'static str,
    /// Another computer (SSH): A computer ({}) is back, one file leaves.
    pub ss_back_one: &'static str,
    /// Another computer (SSH): A computer ({}) is back, files ({}) leave.
    pub ss_back_files: &'static str,
    /// Another computer (SSH): Why a file does not come: it is gone.
    pub ss_f_missing: &'static str,
    /// Another computer (SSH): Why not: no right.
    pub ss_f_denied: &'static str,
    /// Another computer (SSH): Why not: it is no plain file.
    pub ss_f_not_file: &'static str,
    /// Another computer (SSH): Why not: larger than megabytes ({}).
    pub ss_f_too_much: &'static str,
    /// Another computer (SSH): Why not: the connection.
    pub ss_f_lost: &'static str,
    /// Another computer (SSH): Why not: no reason was given.
    pub ss_f_unknown: &'static str,
    /// Another computer (SSH): Why not: it changes all the time.
    pub ss_f_moving: &'static str,
    /// Another computer (SSH): Why not: a link leads out of the folder.
    pub ss_f_leads: &'static str,
    /// Another computer (SSH): A file ({}) changed on a computer ({}).
    pub ss_moved: &'static str,
    /// Another computer (SSH): A file ({}) is no more on a computer ({}).
    pub ss_gone: &'static str,
    /// Another computer (SSH): A file ({}) of a computer ({}) is a link that leads out.
    pub ss_leads: &'static str,
    /// Another computer (SSH): A file ({}) can only be written over on a computer ({}).
    pub ss_in_place: &'static str,
    /// Another computer (SSH): A file ({}) did not go to a computer ({}), and why ({}).
    pub ss_not_sent: &'static str,
    /// Another computer (SSH): The button: compare both versions.
    pub ss_compare: &'static str,
    /// Another computer (SSH): The button: the version of the person.
    pub ss_mine: &'static str,
    /// Another computer (SSH): The button: the version of a computer ({}).
    pub ss_theirs: &'static str,
    /// Another computer (SSH): The button: send the file again.
    pub ss_put_back: &'static str,
    /// Another computer (SSH): The button: write over the old one.
    pub ss_write_in_place: &'static str,
    /// Another computer (SSH): The button: write where the link leads.
    pub ss_send_there: &'static str,
    /// Another computer (SSH): The button: try again.
    pub ss_retry: &'static str,
    /// Another computer (SSH): The button: what happens.
    pub ss_look: &'static str,
    /// Another computer (SSH): A file ({}) as it is on a computer ({}).
    pub ss_name_there: &'static str,
    /// Another computer (SSH): A file ({}) could not be given up.
    pub ss_not_taken: &'static str,
    /// Another computer (SSH): A file ({}) comes from a computer ({}).
    pub ss_coming: &'static str,
    /// Another computer (SSH): A file ({}) is only on a computer ({}), without a connection.
    pub ss_not_now: &'static str,
    /// Another computer (SSH): Files are only on a computer ({}), without a connection.
    pub ss_later: &'static str,
    /// Another computer (SSH): A file ({}) did not come, and why ({}).
    pub ss_not_come: &'static str,
    /// Another computer (SSH): Files ({}) came from a computer ({}).
    pub ss_came: &'static str,
    /// Another computer (SSH): A file that is not here.
    pub ss_only_there: &'static str,
    /// Another computer (SSH): A folder that is not here.
    pub ss_only_there_folder: &'static str,
    /// Another computer (SSH): The live preview, on a page ({}) that is not here.
    pub ss_live: &'static str,
    /// Another computer (SSH): Something ({}) is there already, on a computer ({}).
    pub ss_exists: &'static str,
    /// Another computer (SSH): The list of a computer ({}) is not known.
    pub ss_not_yet: &'static str,
    /// Another computer (SSH): Renaming, moving, copying or deleting, on a computer ({}).
    pub ss_delete: &'static str,
    pub ss_delete_menu: &'static str,
    pub ss_delete_ask: &'static str,
    pub ss_delete_file: &'static str,
    pub ss_delete_folder: &'static str,
    pub ss_is_moving: &'static str,
    pub ss_needs_line: &'static str,
    pub ss_not_whole: &'static str,
    pub ss_crosses: &'static str,
    pub ss_renaming: &'static str,
    pub ss_renamed: &'static str,
    pub ss_deleting: &'static str,
    pub ss_deleted: &'static str,
    pub ss_some_left: &'static str,
    pub ss_folder_left: &'static str,
    pub ss_n_changed: &'static str,
    pub ss_n_waits: &'static str,
    pub ss_n_taken: &'static str,
    pub ss_n_leads: &'static str,
    pub ss_n_gone: &'static str,
    pub ss_n_failed: &'static str,
    pub ss_names_cut: &'static str,
    pub ss_new_folder: &'static str,
    pub ss_forget: &'static str,
    pub ss_forget_ask: &'static str,
    pub ss_forget_text: &'static str,
    pub ss_forget_waits_one: &'static str,
    pub ss_forget_waits: &'static str,
    pub ss_forget_yes: &'static str,
    pub ss_forget_anyway: &'static str,
    pub ss_forget_open: &'static str,
    pub ss_forget_texts: &'static str,
    pub ss_forgotten: &'static str,
    pub ss_kept_days: &'static str,
    /// Another computer (SSH): Nothing runs in the project of a computer ({}).
    pub ss_no_run: &'static str,
    /// Another computer (SSH): Nothing runs for a file of another computer.
    pub ss_not_run: &'static str,
    /// Another computer (SSH): A file ({}) is saved here, and goes to a computer ({}).
    pub ss_saved: &'static str,
    /// Another computer (SSH): A file ({}) is saved here, for a computer ({}).
    pub ss_saved_here: &'static str,
    /// Another computer (SSH): On a computer ({}), a file ({}) is saved.
    pub ss_there: &'static str,
    /// Another computer (SSH): On a computer ({}), files ({}) are saved.
    pub ss_there_files: &'static str,
    /// Another computer (SSH): One file is not on a computer ({}) yet.
    pub ss_kept_one: &'static str,
    /// Another computer (SSH): Files ({}) are not on a computer ({}) yet.
    pub ss_kept: &'static str,
    /// Another computer (SSH): The window waits for the last files.
    pub ss_closing: &'static str,
    /// Another computer (SSH): Above the button that closes.
    pub ss_close_help: &'static str,
    /// Another computer (SSH): The button that closes VYRON.
    pub ss_close: &'static str,
    /// Another computer (SSH): No project of another computer is open.
    pub ss_none_open: &'static str,
    /// Another computer (SSH): A computer ({}) runs no command for this account.
    pub ss_no_commands: &'static str,
    /// Another computer (SSH): The button that searches on a computer ({}) too.
    pub ss_search_there: &'static str,
    /// Another computer (SSH): What that button does.
    pub ss_search_help: &'static str,
    /// Another computer (SSH): The question before a program runs on a computer ({}).
    pub ss_run_ask: &'static str,
    /// Another computer (SSH): Which programs, and in which folder ({}).
    pub ss_run_what: &'static str,
    /// Another computer (SSH): The button that lets programs run.
    pub ss_allow: &'static str,
    /// Another computer (SSH): The button that takes it back.
    pub ss_forbid: &'static str,
    /// Another computer (SSH): Programs may run on a computer ({}).
    pub ss_may_run: &'static str,
    /// Another computer (SSH): A search runs on a computer ({}).
    pub ss_searching: &'static str,
    /// Another computer (SSH): The search on a computer ({}) is over, and what it found is here.
    pub ss_searched: &'static str,
    /// Another computer (SSH): Files ({}) found there are on their way.
    pub ss_found_coming: &'static str,
    /// Another computer (SSH): On a computer ({}) stay files ({}) that may hold the text.
    pub ss_found_more: &'static str,
    /// Another computer (SSH): The button that brings them.
    pub ss_found_bring: &'static str,
    /// Another computer (SSH): The search on a computer ({}) failed, and why ({}).
    pub ss_not_searched: &'static str,
    /// Another computer (SSH): The menu entry of a new terminal on a computer ({}).
    pub ss_term_on: &'static str,
    /// Another computer (SSH): What a terminal of another computer is, before the person's yes: its folder ({}).
    pub ss_term_what: &'static str,
    /// Another computer (SSH): The connection of a terminal with a computer ({}) ended.
    pub ss_term_lost: &'static str,
    /// Another computer (SSH): The folder of a terminal of another computer is not open any more.
    pub ss_term_closed: &'static str,
    /// Another computer (SSH): What a yes gives to Git, in a folder ({}) of another computer.
    pub ss_git_what: &'static str,
    /// Another computer (SSH): Git waits for the person to allow programs on a computer ({}).
    pub ss_git_asks: &'static str,
    /// Another computer (SSH): A computer ({}) has no Git.
    pub ss_git_missing: &'static str,
    /// Another computer (SSH): The person closed the question of the connection of Git with a computer ({}).
    pub ss_git_stopped: &'static str,
    /// Another computer (SSH): A tool that needs Git, in a folder of another computer ({}).
    pub ss_git_not_here: &'static str,
    /// Another computer (SSH): A command of Git was not run: the folder of a computer ({}) was closed, or its connection fell.
    pub ss_git_left: &'static str,
    /// Another computer (SSH): A command of Git is not run: files ({}) saved here are not on the computer ({}).
    pub ss_git_stuck: &'static str,
    /// Another computer (SSH): An interactive rebase is not made on another computer ({}).
    pub ss_git_rebase: &'static str,
    /// Another computer (SSH): The computer ({}) in the status bar.
    pub ss_status: &'static str,
    /// Another computer (SSH): The status bar: no connection.
    pub ss_s_lost: &'static str,
    /// Another computer (SSH): The status bar: it connects.
    pub ss_s_connecting: &'static str,
    /// Another computer (SSH): A computer ({}) is there.
    pub ss_connected: &'static str,
    /// Another computer (SSH): No connection with a computer ({}).
    pub ss_not_connected: &'static str,
    /// Another computer (SSH): One file goes to a computer ({}).
    pub ss_sending_one: &'static str,
    /// Another computer (SSH): Files ({}) go to a computer ({}).
    pub ss_sending: &'static str,
    /// Another computer (SSH): One file comes from a computer ({}).
    pub ss_bringing_one: &'static str,
    /// Another computer (SSH): Files that came ({} of {}) from a computer ({}).
    pub ss_bringing: &'static str,
    /// Another computer (SSH): Everything is on a computer ({}).
    pub ss_all_there: &'static str,
    /// Another computer (SSH): Above the files that go to a computer ({}).
    pub ss_waits: &'static str,
    /// Another computer (SSH): More files ({}) than those named.
    pub ss_more: &'static str,
    /// Another computer (SSH): Folders ({}) the account may not read, and their names ({}).
    pub ss_closed: &'static str,
    /// Another computer (SSH): Things ({}) that cannot be opened here, and their names ({}).
    pub ss_odd: &'static str,
    /// The line of the workflow file where something is wrong, and what.
    pub wf_line: &'static str,
    /// A text of the workflows.
    pub wf_unreadable: &'static str,
    /// A text of the workflows.
    pub wf_no_word: &'static str,
    /// A text of the workflows.
    pub wf_missing: &'static str,
    /// A text of the workflows.
    pub wf_bad_value: &'static str,
    /// A text of the workflows.
    pub wf_only_command: &'static str,
    /// A text of the workflows.
    pub wf_waits_nobody: &'static str,
    /// A text of the workflows.
    pub wf_no_format: &'static str,
    /// A text of the workflows.
    pub wf_format: &'static str,
    /// A text of the workflows.
    pub wf_empty: &'static str,
    /// A text of the workflows.
    pub wf_no_step: &'static str,
    /// A text of the workflows.
    pub wf_too_many: &'static str,
    /// A text of the workflows.
    pub wf_bad_id: &'static str,
    /// A text of the workflows.
    pub wf_same_id: &'static str,
    /// A text of the workflows.
    pub wf_not_one_act: &'static str,
    /// A text of the workflows.
    pub wf_no_task: &'static str,
    /// A text of the workflows.
    pub wf_no_check: &'static str,
    /// A step names what cannot be a command of an extension.
    pub wf_bad_extension: &'static str,
    /// A text of the workflows.
    pub wf_no_need: &'static str,
    /// A text of the workflows.
    pub wf_circle: &'static str,
    /// The first line of a first workflow file.
    pub wf_starter: &'static str,
    /// A text of the workflows.
    pub wf_starter_name: &'static str,
    /// A text of the workflows.
    pub wf_format_step: &'static str,
    /// A text of the workflows.
    pub wf_analysis_step: &'static str,
    /// A text of the workflows.
    pub wf_secrets_step: &'static str,
    /// A text of the workflows.
    pub wf_tests_step: &'static str,
    /// A text of the workflows.
    pub wf_build_step: &'static str,
    /// The window of the workflows.
    pub wf_title: &'static str,
    /// A text of the workflows.
    pub wf_no_folder: &'static str,
    /// A text of the workflows.
    pub wf_intro: &'static str,
    /// The button that writes the first file.
    pub wf_create: &'static str,
    /// A text of the workflows.
    pub wf_created: &'static str,
    /// Over the faults of the file.
    pub wf_faults: &'static str,
    /// A text of the workflows.
    pub wf_open_file: &'static str,
    /// A text of the workflows.
    pub wf_unsaved: &'static str,
    /// A text of the workflows.
    pub wf_changed: &'static str,
    /// A text of the workflows.
    pub wf_run: &'static str,
    /// A workflow that runs: the step, its number, how many there are, how long.
    pub wf_going: &'static str,
    /// A text of the workflows.
    pub wf_done: &'static str,
    /// A text of the workflows.
    pub wf_broken: &'static str,
    /// A text of the workflows.
    pub wf_stopped: &'static str,
    /// A text of the workflows.
    pub wf_h_passed: &'static str,
    /// A text of the workflows.
    pub wf_h_failed: &'static str,
    /// A text of the workflows.
    pub wf_h_failed_no_code: &'static str,
    /// A text of the workflows.
    pub wf_h_found_one: &'static str,
    /// A text of the workflows.
    pub wf_h_found: &'static str,
    /// A text of the workflows.
    pub wf_h_not_all: &'static str,
    /// A text of the workflows.
    pub wf_h_stopped: &'static str,
    /// A text of the workflows.
    pub wf_h_not_started: &'static str,
    /// A text of the workflows.
    pub wf_h_lost: &'static str,
    /// A text of the workflows.
    pub wf_h_skipped: &'static str,
    /// A text of the workflows.
    pub wf_h_going: &'static str,
    /// How long a workflow takes most often.
    pub wl_usual: &'static str,
    /// How long is left of a workflow that runs.
    pub wl_left: &'static str,
    /// The link to the lessons of a workflow.
    pub wl_lessons: &'static str,
    /// The title of the lessons of a workflow.
    pub wl_title: &'static str,
    /// Where the lessons come from.
    pub wl_about: &'static str,
    /// Opens the settings of a step as they could be.
    pub wl_settle: &'static str,
    /// Shows the step of a lesson.
    pub wl_look: &'static str,
    /// A step that runs: its state, since when, and how long it takes.
    pub wl_usually: &'static str,
    /// The same, when it takes far too long.
    pub wl_too_long: &'static str,
    /// A lesson: two steps could go together.
    pub wl_alongside: &'static str,
    /// A lesson: a step is done each time.
    pub wl_always: &'static str,
    /// A lesson: a step passes or fails on the same files.
    pub wl_unsteady: &'static str,
    /// A lesson: a step often passes only when it is tried again.
    pub wl_again: &'static str,
    /// A lesson: trying a step again never helps.
    pub wl_in_vain: &'static str,
    /// A lesson: the limit of a step is too short.
    pub wl_short: &'static str,
    /// A lesson: a step should have a limit.
    pub wl_endless: &'static str,
    /// A lesson: a step often stops the workflow.
    pub wl_breaks: &'static str,
    /// What a check does, under its name.
    pub wf_check_secrets: &'static str,
    /// A text of the workflows.
    pub wf_check_security: &'static str,
    /// A text of the workflows.
    pub wf_found_more: &'static str,
    /// A text of the workflows.
    pub wf_no_output: &'static str,
    /// A text of the workflows.
    pub wf_cut: &'static str,
    /// A text of the workflows.
    pub wf_history: &'static str,
    /// A text of the workflows.
    pub wf_no_history: &'static str,
    /// A text of the workflows.
    pub wf_was_cut: &'static str,
    /// A text of the workflows.
    pub wf_cut_changed: &'static str,
    /// A text of the workflows.
    pub wf_resume: &'static str,
    /// A text of the workflows.
    pub wf_taken: &'static str,
    /// A text of the workflows.
    pub wf_unkept: &'static str,
    /// A text of the workflows.
    pub wf_interrupted: &'static str,
    /// A text of the workflows.
    pub wf_h_interrupted: &'static str,
    /// A text of the workflows.
    pub wf_elsewhere: &'static str,
    /// A text of the workflows.
    pub wf_p_interrupted: &'static str,
    /// A text of the workflows.
    pub wf_p_passed: &'static str,
    /// A text of the workflows.
    pub wf_p_stopped: &'static str,
    /// A text of the workflows.
    pub wf_p_broken: &'static str,
    /// A text of the workflows.
    pub wf_forget: &'static str,
    /// A text of the workflows.
    pub wf_forget_sure: &'static str,
    /// A text of the workflows.
    pub wf_forgotten: &'static str,
    /// A text of the workflows.
    pub wf_unforgotten: &'static str,
    /// A text of the workflows.
    pub wf_bad_key: &'static str,
    /// A text of the workflows.
    pub wf_h_refused: &'static str,
    /// A text of the workflows.
    pub wf_h_no_key: &'static str,
    /// The extension of a step says nothing: why.
    pub wf_h_unable: &'static str,
    /// No extension can run here.
    pub wf_x_nobody: &'static str,
    /// A step gives too many files to an extension.
    pub wf_x_too_many: &'static str,
    /// The extension of a step is not installed.
    pub wf_x_absent: &'static str,
    /// The extension of a step is turned off.
    pub wf_x_off: &'static str,
    /// The extension does not have this command.
    pub wf_x_no_command: &'static str,
    /// No file of the step could be given to the extension.
    pub wf_x_nothing: &'static str,
    /// A file is not given to an extension: it keeps secrets.
    pub wf_x_private: &'static str,
    /// A file is not given to an extension: it is not text.
    pub wf_x_not_text: &'static str,
    /// A file is not given to an extension: it is too large.
    pub wf_x_too_big: &'static str,
    /// An extension found so much that the other files are not looked at.
    pub wf_x_enough: &'static str,
    /// What a command would write, which a step never does.
    pub wf_x_changes: &'static str,
    /// What a step does: the extension, its command.
    pub wf_x_does: &'static str,
    /// What an extension found that is not shown.
    pub wf_x_more: &'static str,
    /// A text of the workflows.
    pub wf_h_asks: &'static str,
    /// A text of the workflows.
    pub wf_t_ask: &'static str,
    /// A text of the workflows.
    pub wf_t_keys: &'static str,
    /// A text of the workflows.
    pub wf_asks_now: &'static str,
    /// A text of the workflows.
    pub wf_asks_why: &'static str,
    /// A text of the workflows.
    pub wf_agree: &'static str,
    /// A text of the workflows.
    pub wf_refuse: &'static str,
    /// A text of the workflows.
    pub wf_keys: &'static str,
    /// A text of the workflows.
    pub wf_keys_title: &'static str,
    /// A text of the workflows.
    pub wf_keys_why: &'static str,
    /// A text of the workflows.
    pub wf_key_for: &'static str,
    /// A text of the workflows.
    pub wf_key_new: &'static str,
    /// A text of the workflows.
    pub wf_key_kept: &'static str,
    /// A text of the workflows.
    pub wf_key_asked: &'static str,
    /// A text of the workflows.
    pub wf_key_forget: &'static str,
    /// A text of the workflows.
    pub wf_give: &'static str,
    /// A text of the workflows.
    pub wf_keys_reading: &'static str,
    /// A text of the workflows.
    pub wf_keys_locked: &'static str,
    /// A text of the workflows.
    pub wf_keys_none: &'static str,
    /// A text of the workflows.
    pub wf_key_unkept: &'static str,
    /// A text of the workflows.
    pub wf_key_still: &'static str,
    /// A text of the workflows.
    pub wf_alone: &'static str,
    /// A text of the workflows.
    pub wf_on_save: &'static str,
    /// A text of the workflows.
    pub wf_on_commit: &'static str,
    /// A text of the workflows.
    pub wf_alone_why: &'static str,
    /// A text of the workflows.
    pub wf_alone_changed: &'static str,
    /// A text of the workflows.
    pub wf_alone_held: &'static str,
    /// A text of the workflows.
    pub wf_alone_key: &'static str,
    /// A text of the workflows.
    pub wf_alone_unkept: &'static str,
    /// A text of the workflows.
    pub wf_each_time: &'static str,
    /// A text of the workflows.
    pub wf_h_unchanged: &'static str,
    /// A text of the workflows.
    pub wf_unchanged_why: &'static str,
    /// A text of the workflows.
    pub wf_redo: &'static str,
    /// A text of the workflows.
    pub wf_redo_why: &'static str,
    /// A text of the workflows.
    pub wf_t_files: &'static str,
    /// A text of the workflows.
    pub wf_d_nothing: &'static str,
    /// A text of the workflows.
    pub wf_d_unread: &'static str,
    /// A text of the workflows.
    pub wf_d_too_much: &'static str,
    /// A text of the workflows.
    pub wf_d_moved: &'static str,
    /// A text of the workflows.
    pub wf_t_wall: &'static str,
    /// A text of the workflows.
    pub wf_t_wall_still: &'static str,
    /// A text of the workflows.
    pub wf_t_internet: &'static str,
    /// A text of the workflows.
    pub wf_h_no_wall: &'static str,
    /// A text of the workflows.
    pub wf_h_old_kernel: &'static str,
    /// A text of the workflows.
    pub wf_h_no_wall_there: &'static str,
    /// A text of the workflows.
    pub wf_wall_why: &'static str,
    /// A text of the workflows.
    pub wf_h_timed_out: &'static str,
    /// A text of the workflows.
    pub wf_h_elsewhere: &'static str,
    /// A text of the workflows.
    pub wf_h_no_failure: &'static str,
    /// A text of the workflows.
    pub wf_h_tries: &'static str,
    /// A text of the workflows.
    pub wf_again: &'static str,
    /// A text of the workflows.
    pub wf_t_start: &'static str,
    /// A text of the workflows.
    pub wf_t_after: &'static str,
    /// A text of the workflows.
    pub wf_t_failed: &'static str,
    /// A text of the workflows.
    pub wf_t_always: &'static str,
    /// A text of the workflows.
    pub wf_t_on: &'static str,
    /// A text of the workflows.
    pub wf_t_limit: &'static str,
    /// A text of the workflows.
    pub wf_t_tries: &'static str,
    /// Workflows: What a step keeps ({}).
    pub wf_t_keep: &'static str,
    /// Workflows: Beside how a step ended: what it made is kept.
    pub wf_h_kept: &'static str,
    /// Workflows: A step passed, but what it made is not kept, and why ({}).
    pub wf_h_unkept: &'static str,
    /// Workflows: What became of the step whose files could not be kept.
    pub wf_unkept_why: &'static str,
    /// Workflows: The button that shows the files kept.
    pub wf_see_kept: &'static str,
    /// Workflows: The button that draws the steps.
    pub wf_drawn: &'static str,
    /// Workflows: The button that shows the steps in a list.
    pub wf_listed: &'static str,
    /// Changes the step shown.
    pub wf_c_change: &'static str,
    /// Adds a step after the one shown.
    pub wf_c_add: &'static str,
    /// The title of the form of a new step.
    pub wf_c_new: &'static str,
    /// The title of the form of a step: its name.
    pub wf_c_of: &'static str,
    /// Setting of a step: its name.
    pub wf_c_name: &'static str,
    /// Setting of a step: what it does.
    pub wf_c_does: &'static str,
    /// It runs a command.
    pub wf_c_run: &'static str,
    /// Hint of the field of the command.
    pub wf_c_run_hint: &'static str,
    /// It runs a task of the project.
    pub wf_c_task: &'static str,
    /// It is a check that VYRON does.
    pub wf_c_check: &'static str,
    /// It is a command of an extension.
    pub wf_c_extension: &'static str,
    /// No extension has a command to give.
    pub wf_c_no_extension: &'static str,
    /// Setting of a step: those it waits for.
    pub wf_c_waits: &'static str,
    /// How to link the steps.
    pub wf_c_waits_hint: &'static str,
    /// Why a step cannot be waited for: its name.
    pub wf_c_round: &'static str,
    /// Setting of a step: when it runs.
    pub wf_c_when: &'static str,
    /// It runs when those it waits for passed.
    pub wf_c_passed: &'static str,
    /// Setting of a step: the systems it is for.
    pub wf_c_on: &'static str,
    /// Setting of a step: the longest it lasts.
    pub wf_c_limit: &'static str,
    /// Setting of a step: how many tries.
    pub wf_c_tries: &'static str,
    /// Setting of a step: what the person agrees to.
    pub wf_c_ask: &'static str,
    /// Hint of the question of a step.
    pub wf_c_ask_hint: &'static str,
    /// Setting of a step: the files it reads.
    pub wf_c_files: &'static str,
    /// Setting of a step: the files an extension looks at.
    pub wf_c_looks_at: &'static str,
    /// Setting of a step: what it makes.
    pub wf_c_makes: &'static str,
    /// Setting of a step: what is kept.
    pub wf_c_keep: &'static str,
    /// Setting of a step: its keys.
    pub wf_c_keys: &'static str,
    /// Setting of a step: its wall.
    pub wf_c_wall: &'static str,
    /// Puts the step behind a wall.
    pub wf_c_wall_box: &'static str,
    /// Whether it reaches the Internet from behind its wall.
    pub wf_c_internet: &'static str,
    /// Takes the step away.
    pub wf_c_remove: &'static str,
    /// What removing a step does.
    pub wf_c_remove_why: &'static str,
    /// Said once the file is written: its name.
    pub wf_c_written: &'static str,
    /// Said when the file could not be written: its name.
    pub wf_c_unwritten: &'static str,
    /// Said when the file is not the one shown any more.
    pub wf_c_moved: &'static str,
    /// Said when the file has a form that is not changed here: its name.
    pub wf_c_by_hand: &'static str,
    /// Puts back what the last change replaced.
    pub wf_c_undo: &'static str,
    /// Said once the change is undone.
    pub wf_c_back: &'static str,
    /// Workflows: the step in the form does nothing yet.
    pub wf_c_nothing: &'static str,
    /// Workflows: changes the name and the starts of a workflow.
    pub wf_w_change: &'static str,
    /// Workflows: adds a workflow to the file.
    pub wf_w_add: &'static str,
    /// Workflows: the title of the form of one more workflow.
    pub wf_w_new: &'static str,
    /// Workflows: over the first step of a new workflow.
    pub wf_w_first: &'static str,
    /// Workflows: its name.
    pub wf_w_name: &'static str,
    /// Workflows: an example of a name.
    pub wf_w_name_hint: &'static str,
    /// Workflows: what starts it by itself.
    pub wf_w_start: &'static str,
    /// Workflows: the person still agrees.
    pub wf_w_start_hint: &'static str,
    /// Workflows: how many steps go at once.
    pub wf_w_at_once: &'static str,
    /// Workflows: VYRON chooses how many steps go at once.
    pub wf_w_auto: &'static str,
    /// Workflows: takes the workflow out of the file.
    pub wf_w_remove: &'static str,
    /// Workflows: before a workflow is taken away; its name.
    pub wf_w_remove_sure: &'static str,
    /// A workflow that puts the project somewhere, and starts by itself.
    pub wf_never_alone: &'static str,
    /// {}: the id that `back` names.
    pub wf_bad_back: &'static str,
    /// Button: shows what would go to the target of a workflow.
    pub dp_deliver: &'static str,
    /// The deployments of a project, and the button that shows them.
    pub dp_list: &'static str,
    /// {}: the name of a target.
    pub dp_target: &'static str,
    /// What a target holds: a version, and since when.
    pub dp_there: &'static str,
    /// Nothing went to this target from here.
    pub dp_nothing: &'static str,
    /// A version, and how many files that are in no commit went with it.
    pub dp_with: &'static str,
    /// Something else was started there since, and did not end well: what, and how it ended.
    pub dp_doubt: &'static str,
    /// A version that is in no commit.
    pub dp_unknown: &'static str,
    /// Button: opens the address of a target.
    pub dp_see: &'static str,
    /// The question before a deployment: the version, and the target.
    pub dp_ask: &'static str,
    /// The question before going back: the version, and the target.
    pub dp_ask_back: &'static str,
    /// Button: deploys now.
    pub dp_yes: &'static str,
    /// Button: goes back now.
    pub dp_yes_back: &'static str,
    /// {}: how many files are in no commit.
    pub dp_apart: &'static str,
    /// A project without a commit.
    pub dp_no_commit: &'static str,
    /// What would go is there already.
    pub dp_same: &'static str,
    /// {}: how many commits go that are not there yet; they follow.
    pub dp_more: &'static str,
    /// {}: how many commits that are there would not be any more.
    pub dp_less: &'static str,
    /// {}: the names of the steps that will run.
    pub dp_steps: &'static str,
    /// The project changed after the question.
    pub dp_moved: &'static str,
    /// {}: the target another window deploys to.
    pub dp_taken: &'static str,
    /// The deployment could not be noted before it started.
    pub dp_unwritten: &'static str,
    /// The end of a deployment could not be noted.
    pub dp_unended: &'static str,
    /// The past deployments could not be read.
    pub dp_unread: &'static str,
    /// What the list is made of.
    pub dp_here: &'static str,
    /// Beside the deployment that is in place.
    pub dp_is_there: &'static str,
    /// Button: shows what going back to this version would do.
    pub dp_back_to: &'static str,
    /// Beside a deployment that went back to an older version.
    pub dp_went_back: &'static str,
    /// How a deployment ended: how long it took.
    pub dp_e_done: &'static str,
    /// How a deployment ended: after how long.
    pub dp_e_failed: &'static str,
    /// How a deployment ended.
    pub dp_e_stopped: &'static str,
    /// A deployment that is not over.
    pub dp_e_goes: &'static str,
    /// How a deployment ended: nobody saw it.
    pub dp_e_cut: &'static str,
    /// {}: the file of the workflows.
    pub dp_back_how: &'static str,
    /// Over a workflow that goes back.
    pub dp_only_back: &'static str,
    /// The question before the deployments are forgotten.
    pub dp_forget_sure: &'static str,
    /// The name of a workflow that delivers with a service. `{}`: the service.
    pub dp_on: &'static str,
    /// The name of a workflow that goes back with a service. `{}`: the service.
    pub dp_off: &'static str,
    /// A comment of the file, over the key a program can take. `{}`: the program.
    pub dp_key_line: &'static str,
    /// The button that shows the deliveries ready to be added.
    pub dp_add: &'static str,
    /// The title of the deliveries ready to be added.
    pub dp_add_title: &'static str,
    /// What adding one does. `{}`: the file.
    pub dp_add_why: &'static str,
    /// The button that adds the one shown. `{}`: the file.
    pub dp_add_yes: &'static str,
    /// It was added. `{}`: its name, the file.
    pub dp_added: &'static str,
    /// Why a service is shown first. `{}`: its file.
    pub dp_seen: &'static str,
    /// The program of a service is not there. `{}`: the program.
    pub dp_absent: &'static str,
    /// The file cannot be completed by VYRON. `{}`: the file.
    pub dp_no_add: &'static str,
    /// Files kept: Nothing has this name ({}).
    pub kf_nothing: &'static str,
    /// Files kept: This file ({}) cannot be read, or is a link.
    pub kf_unread: &'static str,
    /// Files kept: This file ({}) changed while it was copied.
    pub kf_moved: &'static str,
    /// Files kept: More than so many files ({}), or than this size ({}).
    pub kf_too_much: &'static str,
    /// Files kept: VYRON has no folder of its own.
    pub kf_no_place: &'static str,
    /// Files kept: The title, and the button that opens it.
    pub kf_title: &'static str,
    /// Files kept: There is none; how to have some.
    pub kf_none: &'static str,
    /// Files kept: How many versions ({}), and their size ({}).
    pub kf_all: &'static str,
    /// Files kept: How many files ({}) in a version, and their size ({}).
    pub kf_files: &'static str,
    /// Files kept: What names a version ({}).
    pub kf_print: &'static str,
    /// Files kept: How many times a version was made ({}), and when it first was ({}).
    pub kf_made: &'static str,
    /// Files kept: The box that keeps a version whatever comes.
    pub kf_hold: &'static str,
    /// Files kept: What that box does.
    pub kf_hold_why: &'static str,
    /// Files kept: Beside a version the person keeps.
    pub kf_held: &'static str,
    /// Files kept: The button that saves a copy.
    pub kf_copy: &'static str,
    /// Files kept: The button that checks a version.
    pub kf_check: &'static str,
    /// Files kept: The button that deletes a version.
    pub kf_delete: &'static str,
    /// Files kept: The question before a version is deleted.
    pub kf_delete_sure: &'static str,
    /// Files kept: The button that cleans.
    pub kf_clean: &'static str,
    /// Files kept: The question before a cleaning.
    pub kf_clean_sure: &'static str,
    /// Files kept: How many versions ({}) went away, and the room ({}) they took.
    pub kf_cleaned: &'static str,
    /// Files kept: A version is what was made.
    pub kf_sound: &'static str,
    /// Files kept: How the files of the project stand beside a version: the same ({}), changed ({}), not there ({}).
    pub kf_project: &'static str,
    /// Files kept: A version is refused: the content of a file ({}) changed.
    pub kf_altered: &'static str,
    /// Files kept: A version is refused: the content of a file ({}) is gone.
    pub kf_gone: &'static str,
    /// Files kept: The version is not there any more.
    pub kf_not_there: &'static str,
    /// Files kept: A copy was saved there ({}).
    pub kf_given: &'static str,
    /// Files kept: Something has that name ({}).
    pub kf_exists: &'static str,
    /// Files kept: The disk refused, and why ({}).
    pub kf_failed: &'static str,
    /// Files kept: How many versions ({}) cannot be recognised.
    pub kf_damaged: &'static str,
    /// Files kept: The button that deletes them.
    pub kf_drop: &'static str,
    /// Files kept: The list of the versions to compare with.
    pub kf_against: &'static str,
    /// Files kept: There is no version to compare with.
    pub kf_first: &'static str,
    /// Files kept: No file changed between two versions.
    pub kf_same: &'static str,
    /// Files kept: A file that is new, and its size ({}).
    pub kf_added: &'static str,
    /// Files kept: A file that is not there any more, and its size ({}).
    pub kf_removed: &'static str,
    /// Files kept: A file that changed: its size before ({}) and now ({}).
    pub kf_changed: &'static str,
    /// Files kept: A file whose content changed, but not its size ({}).
    pub kf_changed_inside: &'static str,
    /// Files kept: A file that can be run now.
    pub kf_runs: &'static str,
    /// Files kept: A file that cannot be run any more.
    pub kf_runs_not: &'static str,
    pub kf_from: &'static str,
    pub kf_commit: &'static str,
    pub kf_commit_and: &'static str,
    pub kf_no_commit: &'static str,
    pub kf_no_origin: &'static str,
    pub kf_commands: &'static str,
    pub kf_tools: &'static str,
    pub kf_unknown: &'static str,
    pub kf_system: &'static str,
    pub kf_again: &'static str,
    pub kf_again_why: &'static str,
    pub kf_copies: &'static str,
    pub kf_remade_same: &'static str,
    pub kf_remade_other: &'static str,
    pub kf_others: &'static str,
    pub kf_o_nothing: &'static str,
    pub kf_o_unsaved: &'static str,
    pub kf_o_command: &'static str,
    pub kf_o_not_run: &'static str,
    pub kf_o_tool: &'static str,
    pub kf_o_system: &'static str,
    pub kf_more: &'static str,
    pub kf_more_why: &'static str,
    pub kf_n_commit: &'static str,
    pub kf_n_gone: &'static str,
    pub kf_n_busy: &'static str,
    pub kf_n_copy: &'static str,
    pub kf_n_file: &'static str,
    pub kf_n_step: &'static str,
    pub kf_n_asks: &'static str,
    /// A text of the files kept.
    pub kf_n_elsewhere: &'static str,
    pub kf_n_key: &'static str,
    pub kf_n_broke: &'static str,
    /// What the window of the commands of the person is for.
    pub own_help: &'static str,
    /// The person made none yet.
    pub own_none: &'static str,
    /// Makes one.
    pub own_new: &'static str,
    /// Makes one of the macro; {} its keys.
    pub own_from_macro: &'static str,
    /// Runs one.
    pub own_run: &'static str,
    /// Opens the form of one.
    pub own_change: &'static str,
    /// Takes one away.
    pub own_remove: &'static str,
    /// Before one is taken away; {} its name.
    pub own_remove_sure: &'static str,
    /// How many steps one has.
    pub own_steps: &'static str,
    /// The form of one; {} its name.
    pub own_of: &'static str,
    /// Its name.
    pub own_name: &'static str,
    /// An example of a name.
    pub own_name_hint: &'static str,
    /// Its shortcut.
    pub own_keys: &'static str,
    /// Listens to the keys pressed.
    pub own_press: &'static str,
    /// While it listens.
    pub own_listens: &'static str,
    /// Takes the shortcut away.
    pub own_no_keys: &'static str,
    /// Above the steps.
    pub own_order: &'static str,
    /// The field that finds what to add.
    pub own_add: &'static str,
    /// Nothing has the name typed.
    pub own_nothing: &'static str,
    /// Adds a text.
    pub own_add_text: &'static str,
    /// Adds keys.
    pub own_add_keys: &'static str,
    /// In the field of a text.
    pub own_text_hint: &'static str,
    /// The text is written.
    pub own_text_done: &'static str,
    /// Kind of a step: a text.
    pub own_text: &'static str,
    /// Kind of a step: keys.
    pub own_pressed: &'static str,
    /// Kind of a step: a task.
    pub own_task: &'static str,
    /// Kind of a step: one this version does not know.
    pub own_unknown: &'static str,
    /// Moves a step up.
    pub own_up: &'static str,
    /// Moves a step down.
    pub own_down: &'static str,
    /// Takes a step away.
    pub own_take: &'static str,
    /// Its name is missing, or that of another.
    pub own_bad_name: &'static str,
    /// Its shortcut does something else; {} what.
    pub own_bad_keys: &'static str,
    /// Its shortcut would keep a key from being typed.
    pub own_bad_alone: &'static str,
    /// It has no step.
    pub own_bad_steps: &'static str,
    /// Keys of the macro no step can say.
    pub own_lost: &'static str,
    /// There is no macro to keep; {} what records one.
    pub own_no_macro: &'static str,
    /// While one runs: its name, the step, how many.
    pub own_running: &'static str,
    /// While it waits for a task: its name, and that of the task.
    pub own_waits: &'static str,
    /// Stops it.
    pub own_stop: &'static str,
    /// On what is said of it while it runs.
    pub own_stop_help: &'static str,
    /// One stopped: its name, the step, how many, and why.
    pub own_stopped: &'static str,
    /// The person stopped it; {} its name.
    pub own_given_up: &'static str,
    /// Why: a step this version does not know.
    pub own_w_unknown: &'static str,
    /// Why: a window waits for an answer.
    pub own_w_window: &'static str,
    /// Why: keys or a text, and nowhere to write.
    pub own_w_editor: &'static str,
    /// Why: the project has no such task.
    pub own_w_no_task: &'static str,
    /// Why: the task did not start.
    pub own_w_not_started: &'static str,
    /// Why: the task did not succeed.
    pub own_w_failed: &'static str,
    /// Why: nobody knows how the task ends.
    pub own_w_unseen: &'static str,
    /// Why: the extension is not there; {} what was asked.
    pub own_w_extension: &'static str,
    /// Another one runs; {} its name.
    pub own_busy: &'static str,
    /// A macro is being recorded.
    pub own_recording: &'static str,
    /// The guide's page about them.
    pub gi_own: &'static str,
    /// The guide's page about workflows.
    pub gi_workflows: &'static str,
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

    /// A size, for a person: `512 B`, `2.2 KB`, `293 MB`; `2,2 Ko` in
    /// French. Every size shown is written here.
    pub fn size(&self, bytes: u64) -> String {
        self.scaled(bytes as f64, 1024.0)
    }

    /// The same by thousands, as the sites that give models write their size
    /// and the makers of graphics cards their memory.
    pub fn size_by_thousands(&self, bytes: f64) -> String {
        self.scaled(bytes, 1000.0)
    }

    fn scaled(&self, bytes: f64, step: f64) -> String {
        const PREFIXES: [&str; 5] = ["", "K", "M", "G", "T"];
        // From here on, it is written without a decimal.
        const WHOLE: f64 = 99.95;
        let (mut value, mut prefix) = (bytes, 0);
        // Not `1024 KB`, once rounded, for what is a hair under 1 MB.
        while value.round() >= step && prefix + 1 < PREFIXES.len() {
            value /= step;
            prefix += 1;
        }
        let places = usize::from(prefix > 0 && value < WHOLE);
        let number = format!("{value:.places$}").replace('.', self.ai_decimal);
        format!("{number} {}{}", PREFIXES[prefix], self.byte_letter)
    }
}

// The statics `FR`, `EN` and `ES`, written by `build.rs` from
// `locales/fr.toml`, `locales/en.toml` and `locales/es.toml`.
include!(concat!(env!("OUT_DIR"), "/locales.rs"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_holes_in_order() {
        assert_eq!(fill("Ln {}, Col {}", &[&3, &14]), "Ln 3, Col 14");
        assert_eq!(fill("{} and {}", &[&"a"]), "a and {}");
        assert_eq!(fill("none", &[&1]), "none");
        // Braces that are no hole stay.
        assert_eq!(fill("{ a } {} {", &[&1]), "{ a } 1 {");
        assert_eq!(
            fill("a{2,3} {\"x\": [1|2]} {}", &[&1]),
            "a{2,3} {\"x\": [1|2]} 1"
        );
        // What a value holds is not read.
        assert_eq!(fill("{} {}", &[&"{a|b} {}", &2]), "{a|b} {} 2");
    }

    #[test]
    fn a_word_takes_the_form_of_its_count() {
        let said = |t: &Strings, n: usize, files: usize| {
            fill(t.search_results, &[&t.count(n), &t.count(files)])
        };
        assert_eq!(said(&EN, 0, 1), "0 results in 1 file");
        assert_eq!(said(&EN, 1, 21), "1 result in 21 files");
        assert_eq!(said(&FR, 0, 1), "0 résultat dans 1 fichier");
        assert_eq!(
            said(&FR, 2, 20_000),
            "2 résultats dans 20\u{a0}000 fichiers"
        );
        assert_eq!(said(&ES, 0, 1), "0 resultados en 1 archivo");
        assert_eq!(said(&ES, 1, 2), "1 resultado en 2 archivos");
        // Not a number: as for several.
        assert_eq!(fill("{} file{|s}", &[&"9 of 1"]), "9 of 1 files");
        assert_eq!(fill("{} file{|s}", &[]), "{} files");
    }

    #[test]
    fn a_count_is_written_as_in_the_language() {
        assert_eq!(FR.count(9_999), "9999");
        assert_eq!(FR.count(15_369), "15\u{a0}369");
        assert_eq!(EN.count(15_369), "15,369");
        assert_eq!(ES.count(100_000), "100\u{a0}000");
        assert_eq!(EN.count(1_234_567), "1,234,567");
    }

    #[test]
    fn a_size_is_written_as_in_the_language() {
        assert_eq!(FR.size(2253), "2,2 Ko");
        assert_eq!(EN.size(2253), "2.2 KB");
        assert_eq!(ES.size(2253), "2,2 KB");
        assert_eq!(FR.size(0), "0 o");
        assert_eq!(EN.size(12), "12 B");
        assert_eq!(EN.size(512), "512 B");
        assert_eq!(EN.size(2048), "2.0 KB");
        assert_eq!(EN.size(5 * 1024 * 1024 + 1), "5.0 MB");
        assert_eq!(EN.size(3_565_158), "3.4 MB");
        assert_eq!(EN.size(52_428_800), "50.0 MB");
        assert_eq!(EN.size(1_288_490_189), "1.2 GB");
        assert_eq!(EN.size(1023), "1023 B");
        assert_eq!(EN.size(1024), "1.0 KB");
        assert_eq!(FR.size(5 * 1024 * 1024 + 1), "5,0 Mo");
        assert_eq!(FR.size(300 * 1024), "300 Ko");
        assert_eq!(FR.size(3 << 40), "3,0 To");
        assert_eq!(EN.size(5000 << 40), "5000 TB");
        // Rounded, it changes of unit rather than reach the next one.
        assert_eq!(EN.size(1024 * 1024 - 1), "1.0 MB");
        assert_eq!(EN.size(102_390), "100 KB");
        assert_eq!(FR.size_by_thousands(4.5e9), "4,5 Go");
        assert_eq!(EN.size_by_thousands(4.5e9), "4.5 GB");
        assert_eq!(EN.size_by_thousands(227_358.0), "227 KB");
        assert_eq!(EN.size_by_thousands(350e6), "350 MB");
        assert_eq!(EN.size_by_thousands(999_999.0), "1.0 MB");
    }

    #[test]
    fn reads_locale_tags() {
        assert_eq!(Locale::from_tag("fr_FR.UTF-8"), Some(Locale::Fr));
        assert_eq!(Locale::from_tag("es-ES"), Some(Locale::Es));
        assert_eq!(Locale::from_tag("en"), Some(Locale::En));
        assert_eq!(Locale::from_tag("de_DE"), None);
        // Old French is not French.
        assert_eq!(Locale::from_tag("fro"), None);
        assert_eq!(Locale::from_tag(""), None);
    }

    #[test]
    fn takes_the_first_language_it_speaks_among_those_of_the_system() {
        let of = |tags: &[&str]| Locale::preferred(tags.iter().map(|t| (*t).to_owned()));
        assert_eq!(of(&["fr-FR", "en-US"]), Locale::Fr);
        assert_eq!(of(&["de-DE", "es-419", "en"]), Locale::Es);
        assert_eq!(of(&["de-DE"]), Locale::En);
        assert_eq!(of(&["C"]), Locale::En);
        assert_eq!(of(&[]), Locale::En);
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

    #[test]
    fn texts_read_from_the_files_keep_quotes_and_backslashes() {
        assert_eq!(
            EN.json_f_bad_escape,
            "Invalid escape in the string (only \\\" \\\\ \\/ \\b \\f \\n \\r \\t \\uXXXX exist)."
        );
        assert_eq!(FR.menu_file, "Fichier");
        assert!(
            Locale::ALL
                .iter()
                .all(|l| l.strings().commands.len() == CommandId::ALL.len())
        );
    }
}
