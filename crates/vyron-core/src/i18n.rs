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
    pub commands: [&'static str; 29],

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

    // Neovim.
    pub nvim_not_found: &'static str,
    pub nvim_started: &'static str,
    pub nvim_exited: &'static str,
    pub nvim_error: &'static str,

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
    pub welcome_tips: &'static str,
    pub tip_palette: &'static str,
    pub tip_settings: &'static str,
    pub tip_neovim: &'static str,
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
    pub l_nvim_enabled: &'static str,
    pub d_nvim_enabled: &'static str,
    pub l_nvim_path: &'static str,
    pub d_nvim_path: &'static str,
    pub l_nvim_args: &'static str,
    pub d_nvim_args: &'static str,
    pub l_neovide: &'static str,
    pub d_neovide: &'static str,
    pub l_vscode: &'static str,
    pub d_vscode: &'static str,
    pub d_shortcuts: &'static str,
    pub found: &'static str,
    pub not_found: &'static str,
    pub sources: &'static str,
    pub open_vscode_settings: &'static str,
    pub welcome_tools: &'static str,
    pub welcome_neovim_found: &'static str,
    pub welcome_neovim_missing: &'static str,
    pub welcome_vscode_found: &'static str,
    pub welcome_vscode_none: &'static str,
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
        "Mode Neovim",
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
    nvim_not_found: "Neovim est introuvable : installez-le, ou donnez son chemin dans [neovim] path.",
    nvim_started: "Neovim {} : votre configuration et vos plugins, les mêmes que dans Neovide.",
    nvim_exited: "Neovim s'est arrêté ; retour à l'éditeur de VYRON.",
    nvim_error: "Neovim : {}",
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
    welcome_tips: "Astuces",
    tip_palette: "Tout est dans la palette : tapez ce que vous cherchez.",
    tip_settings: "Chaque réglage a une description, et la recherche trouve tout.",
    tip_neovim: "Votre Neovim et vos plugins s'ouvrent ici d'un clic.",
    d_large_file: "Au-delà, un fichier n'est pas ouvert comme du texte.",
    d_final_newline: "Termine le fichier par un saut de ligne à l'enregistrement.",
    d_trim: "Retire les espaces en fin de ligne à l'enregistrement.",
    d_exclude: "Noms cachés dans l'explorateur, un par ligne ; * et ? sont des jokers.",
    l_nesting: "Imbrication des fichiers",
    d_nesting: "Range les fichiers liés sous leur parent : Cargo.lock sous Cargo.toml, main.js sous main.ts.",
    l_nesting_expand: "Déplier les fichiers imbriqués",
    d_nesting_expand: "Montre les fichiers imbriqués dès qu'un dossier s'ouvre.",
    l_patterns: "Règles d'imbrication",
    d_patterns: "Le parent (un * au plus) et ses enfants, séparés par des virgules, avec ${capture}, ${basename}, ${extname}, ${dirname} : les règles de explorer.fileNesting.patterns de VS Code.",
    add_rule: "Ajouter une règle",
    reset: "Rétablir",
    l_nvim_enabled: "Éditer avec Neovim",
    d_nvim_enabled: "Un vrai Neovim dans VYRON, avec votre configuration et vos plugins : les mêmes que dans Neovide et le terminal.",
    l_nvim_path: "Programme Neovim",
    d_nvim_path: "Vide : $NEOVIM_BIN, le neovim-bin de Neovide, puis le PATH.",
    l_nvim_args: "Arguments",
    d_nvim_args: "Ajoutés après --embed, séparés par des espaces (par exemple --clean).",
    l_neovide: "Compatible Neovide",
    d_neovide: "Définit g:neovide : les réglages Neovide de votre configuration s'appliquent (guifont, neovide_scale_factor, neovide_padding_*, neovide_cursor_animation_length…).",
    l_vscode: "Lire les réglages de VS Code",
    d_vscode: "Le settings.json de l'utilisateur et le .vscode/settings.json du projet, sous les réglages de VYRON.",
    d_shortcuts: "Mod est Cmd sur macOS, Ctrl ailleurs. Vide : aucun raccourci.",
    found: "Trouvé : {}",
    not_found: "Introuvable",
    sources: "Fichiers lus",
    open_vscode_settings: "Ouvrir le settings.json de VS Code",
    welcome_tools: "Votre environnement",
    welcome_neovim_found: "Neovim trouvé : votre configuration et vos plugins, comme dans Neovide.",
    welcome_neovim_missing: "Installez Neovim pour éditer avec votre configuration et vos plugins.",
    welcome_vscode_found: "Réglages de VS Code repris.",
    welcome_vscode_none: "Aucun settings.json de VS Code : les réglages de VYRON suffisent.",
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
        "Neovim Mode",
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
    nvim_not_found: "Neovim was not found: install it, or give its path in [neovim] path.",
    nvim_started: "Neovim {}: your configuration and your plugins, the same as in Neovide.",
    nvim_exited: "Neovim has exited; back to the VYRON editor.",
    nvim_error: "Neovim: {}",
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
    welcome_tips: "Tips",
    tip_palette: "Everything is in the palette: type what you are looking for.",
    tip_settings: "Each setting has a description, and the search finds them all.",
    tip_neovim: "Your Neovim and its plugins open here in one click.",
    d_large_file: "Larger files are not opened as text.",
    d_final_newline: "Ends the file with a line break on save.",
    d_trim: "Removes the spaces at the end of lines on save.",
    d_exclude: "Names hidden from the explorer, one per line; * and ? are wildcards.",
    l_nesting: "File nesting",
    d_nesting: "Puts related files under their parent: Cargo.lock under Cargo.toml, main.js under main.ts.",
    l_nesting_expand: "Expand nested files",
    d_nesting_expand: "Shows nested files as soon as a folder opens.",
    l_patterns: "Nesting patterns",
    d_patterns: "The parent (one * at most) and its children, separated by commas, with ${capture}, ${basename}, ${extname}, ${dirname}: the rules of VS Code's explorer.fileNesting.patterns.",
    add_rule: "Add a rule",
    reset: "Reset",
    l_nvim_enabled: "Edit with Neovim",
    d_nvim_enabled: "A real Neovim inside VYRON, with your configuration and your plugins: the same as in Neovide and the terminal.",
    l_nvim_path: "Neovim program",
    d_nvim_path: "Empty: $NEOVIM_BIN, Neovide's neovim-bin, then the PATH.",
    l_nvim_args: "Arguments",
    d_nvim_args: "Added after --embed, separated by spaces (for example --clean).",
    l_neovide: "Neovide compatible",
    d_neovide: "Sets g:neovide: the Neovide settings of your configuration apply (guifont, neovide_scale_factor, neovide_padding_*, neovide_cursor_animation_length…).",
    l_vscode: "Read VS Code's settings",
    d_vscode: "The user's settings.json and the project's .vscode/settings.json, under VYRON's settings.",
    d_shortcuts: "Mod is Cmd on macOS, Ctrl elsewhere. Empty: no shortcut.",
    found: "Found: {}",
    not_found: "Not found",
    sources: "Files read",
    open_vscode_settings: "Open VS Code's settings.json",
    welcome_tools: "Your environment",
    welcome_neovim_found: "Neovim found: your configuration and your plugins, as in Neovide.",
    welcome_neovim_missing: "Install Neovim to edit with your configuration and your plugins.",
    welcome_vscode_found: "VS Code settings applied.",
    welcome_vscode_none: "No VS Code settings.json: VYRON's settings are enough.",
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
        "Modo Neovim",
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
    nvim_not_found: "No se encuentra Neovim: instálalo o indica su ruta en [neovim] path.",
    nvim_started: "Neovim {}: tu configuración y tus plugins, los mismos que en Neovide.",
    nvim_exited: "Neovim se ha cerrado; vuelta al editor de VYRON.",
    nvim_error: "Neovim: {}",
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
    welcome_tips: "Consejos",
    tip_palette: "Todo está en la paleta: escriba lo que busca.",
    tip_settings: "Cada ajuste tiene una descripción, y la búsqueda los encuentra todos.",
    tip_neovim: "Su Neovim y sus plugins se abren aquí con un clic.",
    d_large_file: "Por encima, un archivo no se abre como texto.",
    d_final_newline: "Termina el archivo con un salto de línea al guardar.",
    d_trim: "Quita los espacios al final de las líneas al guardar.",
    d_exclude: "Nombres ocultos en el explorador, uno por línea; * y ? son comodines.",
    l_nesting: "Anidamiento de archivos",
    d_nesting: "Coloca los archivos relacionados bajo su padre: Cargo.lock bajo Cargo.toml, main.js bajo main.ts.",
    l_nesting_expand: "Desplegar los archivos anidados",
    d_nesting_expand: "Muestra los archivos anidados en cuanto se abre una carpeta.",
    l_patterns: "Reglas de anidamiento",
    d_patterns: "El padre (un * como máximo) y sus hijos, separados por comas, con ${capture}, ${basename}, ${extname}, ${dirname}: las reglas de explorer.fileNesting.patterns de VS Code.",
    add_rule: "Añadir una regla",
    reset: "Restablecer",
    l_nvim_enabled: "Editar con Neovim",
    d_nvim_enabled: "Un Neovim de verdad dentro de VYRON, con tu configuración y tus plugins: los mismos que en Neovide y el terminal.",
    l_nvim_path: "Programa Neovim",
    d_nvim_path: "Vacío: $NEOVIM_BIN, el neovim-bin de Neovide y luego el PATH.",
    l_nvim_args: "Argumentos",
    d_nvim_args: "Añadidos tras --embed, separados por espacios (por ejemplo --clean).",
    l_neovide: "Compatible con Neovide",
    d_neovide: "Define g:neovide: se aplican los ajustes de Neovide de tu configuración (guifont, neovide_scale_factor, neovide_padding_*, neovide_cursor_animation_length…).",
    l_vscode: "Leer los ajustes de VS Code",
    d_vscode: "El settings.json del usuario y el .vscode/settings.json del proyecto, bajo los ajustes de VYRON.",
    d_shortcuts: "Mod es Cmd en macOS y Ctrl en los demás. Vacío: sin atajo.",
    found: "Encontrado: {}",
    not_found: "No encontrado",
    sources: "Archivos leídos",
    open_vscode_settings: "Abrir el settings.json de VS Code",
    welcome_tools: "Tu entorno",
    welcome_neovim_found: "Neovim encontrado: tu configuración y tus plugins, como en Neovide.",
    welcome_neovim_missing: "Instala Neovim para editar con tu configuración y tus plugins.",
    welcome_vscode_found: "Ajustes de VS Code aplicados.",
    welcome_vscode_none: "Ningún settings.json de VS Code: bastan los ajustes de VYRON.",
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
