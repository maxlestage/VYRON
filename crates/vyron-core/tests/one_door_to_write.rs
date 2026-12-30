//! What VYRON writes in a project goes through one door, `Door` of
//! `vyron-filesystem`: it checks the place, keeps the versions, and says what
//! was done, to be told once. This test reads the sources: whatever writes a
//! file in another way fails here, or is in a list below with its reason.
//!
//! It failed on your change? A tool with one file calls
//! `host.write(root, path, bytes)`. With many, it opens `host.door(root)`,
//! writes, and gives `door.close()` to `host.changed`. The window opens
//! `Door::of_project` and gives what it did to `files_changed`. Then name the
//! function in [`WAYS`], with the test that goes through it. Only what writes
//! in the folders of VYRON, and never in a project, goes in [`KNOWN`].
//!
//! It sees what is forgotten, not what is hidden: a program that is started,
//! a library written in another language and a macro are not read.

mod reading;

use reading::{Function, bare, find, functions, in_import, is_word, places, sources};
use std::collections::BTreeSet;
use std::path::Path;

/// What writes: the ways of Rust, then the functions of the workspace that
/// do, as the other files call them.
const WRITES: &[&str] = &[
    "fs::write",
    "fs::rename",
    "fs::copy",
    "fs::remove_file",
    "fs::remove_dir",
    "fs::remove_dir_all",
    "fs::create_dir",
    "fs::create_dir_all",
    "fs::hard_link",
    "fs::set_permissions",
    // Whole words: `symlink_metadata` only reads.
    "symlink(",
    "symlink_file(",
    "symlink_dir(",
    "File::create",
    "File::create_new",
    "File::options",
    "OpenOptions",
    "DirBuilder",
    // The pictures; what else has a `save` is in OWN_SAVES.
    ".save(",
    "save_with_format",
    "save_buffer",
    "trash::delete",
    // The files of VYRON.
    "safe_file::write",
    "safe_file::write_both",
    "safe_file::append_line",
    "safe_file::create",
    "safe_file::rename",
    "safe_file::set_aside",
    "safe_file::keep_private",
    "safe_file::lock",
    // What the door is made of.
    "write_atomic",
    "write_waiting",
    "replace_waiting",
    "replace_link",
    "make_link",
    "inside::remove",
    "copy_all",
    "ops::to_trash",
    "ops::delete_for_good",
    "ops::create_file",
    "ops::create_folder",
    "ops::rename",
    "history::record",
    "history::record_at",
    "history::record_soon",
];

/// The modules whose functions are looked for above with their name: under
/// another one, they would not be seen.
const MODULES: &[&str] = &["fs", "File", "safe_file", "inside", "ops", "history"];

/// The types that write, wherever they are named.
const TYPES: &[&str] = &["File", "OpenOptions", "DirBuilder"];

/// The names under which something else than a picture is asked to `save`: a
/// document, the settings, the memory. This test sees where that is written.
const OWN_SAVES: &[&str] = &["self", "door", "form", "user", "memory"];

/// The types that are looked for by their name: under another one, a door
/// would be opened, or what was written thrown away, without being seen.
const OWN_NAMES: &[&str] = &["Door", "Changes"];

/// What Git does to the files of the project, as the window asks it: only in
/// what is given to [`GIT_TELLS`], or nobody would be told.
const GIT_WRITES: &[&str] = &[
    ".cherry_pick(",
    ".discard(",
    ".operation_abort(",
    ".operation_continue(",
    ".operation_skip(",
    ".pull(",
    ".rebase_interactive(",
    ".revert(",
    ".stash_apply(",
    ".stash_push(",
    ".switch(",
];

/// The functions of the window that run what they are given, then tell it.
const GIT_TELLS: &[&str] = &["git_action", "git_run"];

/// Who gives Git something to do, with what it touches: one starts it, the
/// other takes it back with its project.
const GIT_STARTS: (&str, &[&str]) = ("vyron-ui/src/git.rs", &["git_action", "git_enter"]);

/// What opens a door, or tells what was written: each function that does is
/// one of the [`WAYS`].
const DOORS: &[&str] = &[
    "Door::of_project(",
    "Door::of_person(",
    ".door(",
    // Those of the window, ready with what it knows of the project.
    ".explorer_door(",
    ".links_door(",
    ".notes_door(",
    ".tool_door(",
    // The window, as a tool names it and as a studio does.
    "host.write(",
    "host.changed(",
    "app.write(",
    "app.changed(",
    // A file that a tool adds to, with what `host.write` gives.
    "rewrite_file(",
    ".files_changed(",
    ".all_changed(",
    "self.bring(",
];

/// The crates that write only in the folders of VYRON, or that cannot see the
/// door.
const CRATES: &[(&str, &str)] = &[
    ("vyron-app", "its log, and the report of a crash"),
    (
        "vyron-container",
        "what Docker reads to add tools to an image, in a folder of its own",
    ),
    ("vyron-core", "how the files of VYRON are written"),
    ("vyron-dap", "the debuggers it downloads"),
    ("vyron-extensions", "the extensions installed"),
    ("vyron-git", "below the door; the window tells what Git did"),
    (
        "vyron-sandbox",
        "the empty folders of a command behind the wall, and the wall itself",
    ),
    (
        "vyron-server",
        "the folder of a server, on the computer that serves",
    ),
    (
        "vyron-worker",
        "its own folder, on the computer that works for a team",
    ),
    ("vyron-settings", "the settings and the state of the person"),
    ("vyron-update", "the update it downloads"),
];

/// Functions that write in another way, and why they may.
struct Known {
    /// The file, from `crates/`.
    file: &'static str,
    functions: &'static [&'static str],
    /// Whoever calls them writes nothing in a project; if not, the public
    /// functions that lead to them are writers too, to be in [`WRITES`].
    settled: bool,
    why: &'static str,
}

/// Every exception. It leaves the list with the need for it.
const KNOWN: &[Known] = &[
    Known {
        file: "vyron-agent/src/public.rs",
        functions: &[
            "install",
            "startable",
            "bring",
            "download",
            "by_npm",
            "sweep",
        ],
        settled: true,
        why: "the agents installed from the public list, in a folder of VYRON: never in a \
              project",
    },
    Known {
        file: "vyron-filesystem/src/door.rs",
        functions: &[
            "create",
            "folder",
            "link",
            "make_way",
            // It opens the file, to know whether the system lets it.
            "may_be_written",
            "put_bytes",
            "remove",
            "rename",
            "copy",
            "replace_link",
            "trash",
            "delete_for_good",
            "keep",
        ],
        settled: true,
        why: "the door itself",
    },
    Known {
        file: "vyron-filesystem/src/io.rs",
        functions: &["write_atomic", "write_waiting", "replace_waiting", "sweep"],
        settled: false,
        why: "how the door writes a file whole",
    },
    Known {
        file: "vyron-filesystem/src/inside.rs",
        functions: &["write_waiting", "replace_link", "remove", "make_link"],
        settled: false,
        why: "how the door stays in the project",
    },
    Known {
        file: "vyron-filesystem/src/ops.rs",
        functions: &[
            "create_file",
            "create_folder",
            "rename",
            "to_trash",
            "delete_for_good",
            "copy_all",
            "copy_one",
        ],
        settled: false,
        why: "what the door does for the explorer",
    },
    Known {
        file: "vyron-filesystem/src/history.rs",
        functions: &["record_with", "forget"],
        settled: false,
        why: "the versions kept on this computer",
    },
    Known {
        file: "vyron-filesystem/src/copies.rs",
        functions: &[
            "make_private",
            "append",
            "copy",
            "give_up",
            "for_command",
            "open",
            "copy_bytes",
            "remove",
            "clean",
            "forget",
        ],
        settled: true,
        why: "the copies kept on this computer of what the agent changes",
    },
    Known {
        file: "vyron-filesystem/src/projects.rs",
        functions: &["write"],
        settled: true,
        why: "the register of the projects",
    },
    Known {
        file: "vyron-filesystem/src/projects/keep.rs",
        functions: &["copy", "forget_vectors"],
        settled: true,
        why: "what VYRON keeps of a project that moved",
    },
    Known {
        file: "vyron-agent/src/aside.rs",
        functions: &[
            "make_within",
            "fill",
            "catch_up",
            "drop",
            "make_outside",
            "sweep",
            "lock_new",
            "private_folder",
            "keep_executable",
            "remove",
        ],
        settled: true,
        why: "the copy of a project where an external agent works",
    },
    Known {
        file: "vyron-agent/src/index.rs",
        functions: &["write"],
        settled: true,
        why: "which files of a project define each name: made again when lost",
    },
    Known {
        file: "vyron-agent/src/lend.rs",
        functions: &["beside"],
        settled: true,
        why: "what an external agent may ask of the project: beside its copy, and gone with it",
    },
    Known {
        file: "vyron-agent/src/semantic.rs",
        functions: &["save"],
        settled: true,
        why: "the index of the search by meaning",
    },
    Known {
        file: "vyron-agent/src/tools.rs",
        functions: &["clear"],
        settled: true,
        why: "takes away folders that hold no file, for a file to take their place",
    },
    Known {
        file: "vyron-panels/src/changes.rs",
        functions: &["keep_before"],
        settled: true,
        why: "keeps what a file held before the person accepts another, and says if it could",
    },
    Known {
        file: "vyron-panels/src/debug_launch.rs",
        functions: &["change"],
        settled: true,
        why: "the programs debugged, kept beside the state",
    },
    Known {
        file: "vyron-tools/src/code_playground.rs",
        functions: &["keep_snippet"],
        settled: true,
        why: "a snippet kept in the folder of VYRON",
    },
    Known {
        file: "vyron-tools/src/playground.rs",
        functions: &["execute_in"],
        settled: true,
        why: "the temporary folder where a snippet runs",
    },
    Known {
        file: "vyron-journal/src/book.rs",
        functions: &["open", "ready", "erase", "write_end"],
        settled: true,
        why: "the journal of the AI, and the mark of its last line",
    },
    Known {
        file: "vyron-workflow/src/history.rs",
        functions: &["start", "write", "over", "forget"],
        settled: true,
        why: "the runs of the workflows, kept in the folder of VYRON",
    },
    Known {
        file: "vyron-artifacts/src/shelf.rs",
        functions: &[
            "forget",
            "drop_damaged",
            "clean_held",
            "sweep",
            "takes",
            "lock",
            "write",
            "receive",
            "receives",
            "old_ones",
        ],
        settled: true,
        why: "what the steps made, version by version, in the folder of VYRON",
    },
    Known {
        file: "vyron-artifacts/src/shelf.rs",
        functions: &["give", "gives"],
        settled: true,
        why: "the copy the person saves, where the window of their system says",
    },
    Known {
        file: "vyron-workflow/src/again.rs",
        functions: &["drop", "copies"],
        settled: true,
        why: "the project as it was, copied in the folder of VYRON and taken away after",
    },
    Known {
        file: "vyron-workflow/src/walled.rs",
        functions: &["drop", "made", "private_folder"],
        settled: true,
        why: "the empty folders of a step behind its wall, and those its file names",
    },
    Known {
        file: "vyron-workflow/src/alone.rs",
        functions: &["say"],
        settled: true,
        why: "the workflows the person lets start by themselves, beside their runs",
    },
    Known {
        file: "vyron-workflow/src/delivery.rs",
        functions: &["change"],
        settled: true,
        why: "what went to the targets of a project, beside its runs",
    },
    Known {
        file: "vyron-ssh/src/mirror.rs",
        functions: &["open", "private_folder", "keep_list", "write"],
        settled: true,
        why: "the folder of a copy of another computer, and what is known of it",
    },
    Known {
        file: "vyron-ssh/src/mirror/forget.rs",
        functions: &["lock_of", "forget", "forget_old"],
        settled: true,
        why: "a copy that goes away, and its lock; nothing of the project there",
    },
    Known {
        file: "vyron-understand/src/covered.rs",
        functions: &["write", "clear"],
        settled: true,
        why: "the lines the tests ran, kept in the folder of VYRON",
    },
    Known {
        file: "vyron-understand/src/test_radar/shots.rs",
        functions: &["keep", "make_room", "clear"],
        settled: true,
        why: "the pictures of the tests that failed, kept in the folder of VYRON",
    },
    Known {
        file: "vyron-understand/src/journal.rs",
        functions: &["append", "forget"],
        settled: true,
        why: "the Work Journal",
    },
    Known {
        file: "vyron-understand/src/builds.rs",
        functions: &["clear"],
        settled: true,
        why: "the builds kept of a project, in the folder of VYRON",
    },
    Known {
        file: "vyron-understand/src/costs.rs",
        functions: &["new", "drop", "record"],
        settled: true,
        why: "a recording, in the folder of VYRON, gone once it is read",
    },
    Known {
        file: "vyron-understand/src/signing.rs",
        functions: &["sign"],
        settled: true,
        why: "a list to sign, in a temporary folder, gone once it is signed",
    },
    Known {
        file: "vyron-understand/src/aside.rs",
        functions: &["new", "drop", "sweep"],
        settled: true,
        why: "a temporary folder of VYRON, for the person alone, and gone after",
    },
    Known {
        file: "vyron-understand/src/publishing.rs",
        functions: &["make_ready"],
        settled: true,
        why: "a folder for the archives of a package, in the temporary one",
    },
    Known {
        file: "vyron-understand/src/speeds.rs",
        functions: &["clear"],
        settled: true,
        why: "what the runs of a project took, in the folder of VYRON",
    },
    Known {
        file: "vyron-understand/src/last_check.rs",
        functions: &["keep"],
        settled: true,
        why: "the last results shown by the health of the project",
    },
    Known {
        file: "vyron-understand/src/lines.rs",
        functions: &["write"],
        settled: true,
        why: "lists kept in the folder of VYRON",
    },
    Known {
        file: "vyron-tools/src/team.rs",
        functions: &["is_done"],
        settled: true,
        why: "the place of the person on the server of their team, in the folder of VYRON",
    },
    Known {
        file: "vyron-tools/src/measured.rs",
        functions: &["brought"],
        settled: true,
        why: "the report of a build of the container, in the temporary folder",
    },
    Known {
        file: "vyron-understand/src/test_radar.rs",
        functions: &["drop", "clear"],
        settled: true,
        why: "the results of the tests, in the temporary folder",
    },
    Known {
        file: "vyron-understand/src/test_radar/reports.rs",
        functions: &["of", "drop"],
        settled: true,
        why: "where a tool writes its report, in the temporary folder",
    },
    Known {
        file: "vyron-ui/src/domains/online.rs",
        functions: &["online_bring"],
        settled: true,
        why: "puts in the trash the copy of an online project left half made",
    },
    Known {
        file: "vyron-ui/src/domains/online/shelf.rs",
        functions: &["online_remove"],
        settled: true,
        why: "puts in the trash a copy that VYRON made",
    },
    Known {
        file: "vyron-ui/src/hot_exit.rs",
        functions: &["drop", "done", "write", "take"],
        settled: true,
        why: "the texts not saved, kept for the next launch",
    },
    Known {
        file: "vyron-ui/src/spell.rs",
        functions: &["keep_word"],
        settled: true,
        why: "the words of the person",
    },
    Known {
        file: "vyron-ui/src/talk.rs",
        functions: &["drop", "erase", "forget_old", "read", "write"],
        settled: true,
        why: "the conversations with the assistant, in the folder of VYRON",
    },
    Known {
        file: "vyron-ui/src/trust.rs",
        functions: &["write"],
        settled: true,
        why: "the folders the person trusts",
    },
];

/// Who may write where the person chose, out of a project too. It is never
/// for a text that comes from a model.
const OF_PERSON: &[(&str, &str, &str)] = &[
    (
        "vyron-filesystem/src/worker.rs",
        "handle",
        "the person saves a document",
    ),
    (
        "vyron-game-studio/src/lib.rs",
        "create_game",
        "a new game, in the folder of the person's games",
    ),
    (
        "vyron-model-studio/src/lib.rs",
        "create_model_project",
        "a new project, when none is open",
    ),
    (
        "vyron-tools/src/agent_files.rs",
        "save_as",
        "a copy found again, saved elsewhere",
    ),
    (
        "vyron-ui/src/files.rs",
        "explorer_door",
        "what the person does in the explorer, a file of another folder too",
    ),
];

/// A function that opens a door or tells what was written, and the test that
/// goes through it: that it really does is for who reads the change.
struct Way {
    file: &'static str,
    function: &'static str,
    /// Its file from `crates/`, and its name.
    test: (&'static str, &'static str),
}

/// Every way to write.
const WAYS: &[Way] = &[
    Way {
        file: "vyron-agent/src/solutions.rs",
        function: "make",
        test: (
            "vyron-agent/src/solutions/tests.rs",
            "only_the_pieces_accepted_are_tried",
        ),
    },
    Way {
        file: "vyron-agent/src/tools.rs",
        function: "put",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_agent_does_is_told_and_kept",
        ),
    },
    Way {
        file: "vyron-database-studio/src/lib.rs",
        function: "tell_file",
        test: (
            "vyron-database-studio/src/lib.rs",
            "a_database_that_is_written_is_told",
        ),
    },
    Way {
        file: "vyron-filesystem/src/worker.rs",
        function: "handle",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "a_save_is_told_whatever_the_document_becomes",
        ),
    },
    Way {
        file: "vyron-ssh/src/mirror.rs",
        function: "bring",
        test: (
            "vyron-ssh/tests/server.rs",
            "a_whole_project_comes_and_goes_on_without_the_server",
        ),
    },
    Way {
        file: "vyron-game-studio/src/lib.rs",
        function: "create_game",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_studios_make_is_told_and_shown",
        ),
    },
    Way {
        file: "vyron-game-studio/src/lib.rs",
        function: "save_mechanic",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_studios_make_is_told_and_shown",
        ),
    },
    Way {
        file: "vyron-model-studio/src/lib.rs",
        function: "create_model_project",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_studios_make_is_told_and_shown",
        ),
    },
    Way {
        file: "vyron-panel/src/fake.rs",
        function: "door",
        test: (
            "vyron-tools/src/rewrite.rs",
            "a_file_keeps_its_encoding_and_its_line_endings",
        ),
    },
    Way {
        file: "vyron-panel/src/host.rs",
        function: "write",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_other_tools_write_is_told_and_shown",
        ),
    },
    Way {
        file: "vyron-panels/src/writing.rs",
        function: "work",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_is_accepted_is_told_and_kept",
        ),
    },
    Way {
        file: "vyron-tools/src/agent_files.rs",
        function: "done",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_is_found_again_is_told",
        ),
    },
    Way {
        file: "vyron-tools/src/agent_files.rs",
        function: "poll",
        test: (
            "vyron-tools/src/agent_files/tests.rs",
            "a_file_put_back_by_a_work_that_was_lost_is_looked_for",
        ),
    },
    Way {
        file: "vyron-tools/src/agent_files.rs",
        function: "save_as",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_is_found_again_is_told",
        ),
    },
    Way {
        file: "vyron-tools/src/agent_files.rs",
        function: "write_back",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_is_found_again_is_told",
        ),
    },
    Way {
        file: "vyron-tools/src/changelog_writer.rs",
        function: "write_changelog",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_other_tools_write_is_told_and_shown",
        ),
    },
    Way {
        file: "vyron-tools/src/changelog_writer/release.rs",
        function: "go",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "a_release_is_told_and_shown_in_the_tabs",
        ),
    },
    Way {
        file: "vyron-tools/src/changelog_writer/release.rs",
        function: "made",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "a_release_is_told_and_shown_in_the_tabs",
        ),
    },
    Way {
        file: "vyron-tools/src/env_inspector.rs",
        function: "write_env_file",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_env_inspector_writes_is_told_and_its_secrets_not_kept",
        ),
    },
    Way {
        file: "vyron-tools/src/guardian.rs",
        function: "export_sbom",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_other_tools_write_is_told_and_shown",
        ),
    },
    Way {
        file: "vyron-tools/src/rewrite.rs",
        function: "is_over",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_unicode_guard_and_color_studio_write_is_told_and_kept",
        ),
    },
    Way {
        file: "vyron-tools/src/rewrite.rs",
        function: "rewrite_file",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_env_inspector_writes_is_told_and_its_secrets_not_kept",
        ),
    },
    Way {
        file: "vyron-tools/src/rewrite.rs",
        function: "start",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_unicode_guard_and_color_studio_write_is_told_and_kept",
        ),
    },
    Way {
        file: "vyron-tools/src/security_scanner.rs",
        function: "apply_security_fix",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_other_tools_write_is_told_and_shown",
        ),
    },
    Way {
        file: "vyron-tools/src/security_scanner.rs",
        function: "save_sarif",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_other_tools_write_is_told_and_shown",
        ),
    },
    Way {
        file: "vyron-tools/src/threat_model.rs",
        function: "save_threat_model",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_other_tools_write_is_told_and_shown",
        ),
    },
    Way {
        file: "vyron-tools/src/project_graph/parts.rs",
        function: "write_rules",
        test: (
            "vyron-tools/src/project_graph/parts/tests.rs",
            "the_first_rules_are_written_on_a_click",
        ),
    },
    Way {
        file: "vyron-tools/src/workflows.rs",
        function: "create",
        test: (
            "vyron-tools/src/workflows/tests.rs",
            "a_first_file_is_offered_written_once_asked_and_can_run",
        ),
    },
    Way {
        file: "vyron-tools/src/workflows.rs",
        function: "puts",
        test: (
            "vyron-tools/src/workflows/tests/changed.rs",
            "a_step_is_changed_and_put_back_without_touching_the_rest",
        ),
    },
    Way {
        file: "vyron-ui/src/agent.rs",
        function: "agent_poll",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_agent_does_is_told_and_kept",
        ),
    },
    Way {
        file: "vyron-ui/src/domains/online/take.rs",
        function: "online_free",
        test: (
            "vyron-ui/tests/workbench/online_take.rs",
            "an_open_document_is_read_again_and_cannot_be_typed_in_meanwhile",
        ),
    },
    Way {
        file: "vyron-ui/src/external.rs",
        function: "external_settle",
        test: (
            "vyron-ui/tests/fake_external_agent.rs",
            "from_the_request_to_the_changes_accepted",
        ),
    },
    Way {
        file: "vyron-ssh/src/mirror/news.rs",
        function: "follow_gone",
        test: (
            "vyron-ssh/tests/server.rs",
            "what_changes_there_is_seen_here",
        ),
    },
    Way {
        file: "vyron-ui/src/domains/ssh.rs",
        function: "ssh_enter",
        test: (
            "vyron-ui/tests/other_computer.rs",
            "what_went_there_meanwhile_goes_from_here",
        ),
    },
    Way {
        file: "vyron-ui/src/domains/ssh.rs",
        function: "ssh_connecting_poll",
        test: (
            "vyron-ui/tests/other_computer.rs",
            "what_went_there_meanwhile_goes_from_here",
        ),
    },
    Way {
        file: "vyron-ui/src/domains/ssh/daily.rs",
        function: "ssh_deleted",
        test: (
            "vyron-ui/tests/other_computer.rs",
            "what_is_deleted_there_is_asked_and_goes_from_here",
        ),
    },
    Way {
        file: "vyron-ui/src/domains/ssh/daily.rs",
        function: "ssh_looked",
        test: (
            "vyron-ui/tests/other_computer.rs",
            "what_changes_there_is_seen_here",
        ),
    },
    Way {
        file: "vyron-ui/src/domains/ssh/daily.rs",
        function: "ssh_renewed",
        test: (
            "vyron-ui/tests/other_computer.rs",
            "what_changes_there_is_seen_here",
        ),
    },
    Way {
        file: "vyron-ui/src/domains/ssh/line.rs",
        function: "begin",
        test: (
            "vyron-ui/tests/other_computer.rs",
            "a_name_changes_there_and_the_tabs_follow",
        ),
    },
    Way {
        file: "vyron-ui/src/domains/ssh/line.rs",
        function: "goes_here",
        test: (
            "vyron-ui/tests/other_computer.rs",
            "what_is_deleted_there_is_asked_and_goes_from_here",
        ),
    },
    Way {
        file: "vyron-ui/src/files.rs",
        function: "renamed",
        test: (
            "vyron-ui/tests/other_computer.rs",
            "a_name_changes_there_and_the_tabs_follow",
        ),
    },
    Way {
        file: "vyron-ui/src/domains/ssh.rs",
        function: "ssh_brought",
        test: (
            "vyron-ui/tests/other_computer.rs",
            "a_file_that_changed_there_waits_for_the_person",
        ),
    },
    Way {
        file: "vyron-ui/src/files.rs",
        function: "copied",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_is_done_in_the_explorer_is_told",
        ),
    },
    Way {
        file: "vyron-ui/src/files.rs",
        function: "explorer_door",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_is_done_in_the_explorer_is_told",
        ),
    },
    Way {
        file: "vyron-ui/src/files.rs",
        function: "file_job",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_is_done_in_the_explorer_is_told",
        ),
    },
    Way {
        file: "vyron-ui/src/files.rs",
        function: "file_job_lost",
        test: ("vyron-ui/src/files.rs", "a_copy_that_is_lost_is_told"),
    },
    Way {
        file: "vyron-ui/src/files.rs",
        function: "file_job_over",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_is_done_in_the_explorer_is_told",
        ),
    },
    Way {
        file: "vyron-ui/src/files.rs",
        function: "finish_naming",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_is_done_in_the_explorer_is_told",
        ),
    },
    Way {
        file: "vyron-ui/src/files.rs",
        function: "rename_and_tell",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_is_done_in_the_explorer_is_told",
        ),
    },
    Way {
        file: "vyron-ui/src/files.rs",
        function: "tool_door",
        test: (
            "vyron-ui/tests/fake_language_server.rs",
            "a_name_changed_everywhere_is_told_with_what_was_left",
        ),
    },
    Way {
        file: "vyron-ui/src/files.rs",
        function: "gone",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_is_done_in_the_explorer_is_told",
        ),
    },
    Way {
        file: "vyron-ui/src/git.rs",
        function: "git_discard",
        test: (
            "vyron-ui/src/told/tests.rs",
            "what_git_does_is_told_when_it_changes_files",
        ),
    },
    Way {
        file: "vyron-ui/src/git.rs",
        function: "git_elsewhere_poll",
        test: (
            "vyron-ui/src/told/tests.rs",
            "what_git_does_is_told_when_it_changes_files",
        ),
    },
    Way {
        file: "vyron-ui/src/git.rs",
        function: "git_poll",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_a_pull_brings_is_there_at_once",
        ),
    },
    Way {
        file: "vyron-ui/src/lsp/writing.rs",
        function: "lsp_change_file",
        test: (
            "vyron-ui/tests/fake_language_server.rs",
            "a_name_changed_everywhere_is_told_with_what_was_left",
        ),
    },
    Way {
        file: "vyron-ui/src/lsp/writing.rs",
        function: "lsp_finish_writing",
        test: (
            "vyron-ui/tests/fake_language_server.rs",
            "a_name_changed_everywhere_is_told_with_what_was_left",
        ),
    },
    Way {
        file: "vyron-ui/src/markdown_images.rs",
        function: "markdown_pasted_images",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "a_picture_pasted_is_told_and_shown",
        ),
    },
    Way {
        file: "vyron-ui/src/markdown_links.rs",
        function: "links_door",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_links_of_the_notes_change_is_told_and_kept",
        ),
    },
    Way {
        file: "vyron-ui/src/markdown_links.rs",
        function: "markdown_link_fix",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_links_of_the_notes_change_is_told_and_kept",
        ),
    },
    Way {
        file: "vyron-ui/src/markdown_links.rs",
        function: "markdown_links_follow",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_links_of_the_notes_change_is_told_and_kept",
        ),
    },
    Way {
        file: "vyron-ui/src/markdown_links.rs",
        function: "markdown_links_followed",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_links_of_the_notes_change_is_told_and_kept",
        ),
    },
    Way {
        file: "vyron-ui/src/markdown_links.rs",
        function: "markdown_rename_title",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_links_of_the_notes_change_is_told_and_kept",
        ),
    },
    Way {
        file: "vyron-ui/src/memory.rs",
        function: "memory_put",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_memory_and_the_tours_write_is_told",
        ),
    },
    Way {
        file: "vyron-ui/src/memory.rs",
        function: "memory_write",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_memory_and_the_tours_write_is_told",
        ),
    },
    Way {
        file: "vyron-ui/src/memory.rs",
        function: "notes_door",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_memory_and_the_tours_write_is_told",
        ),
    },
    Way {
        file: "vyron-ui/src/project.rs",
        function: "replace_in_project",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_is_replaced_in_the_project_is_told_and_kept",
        ),
    },
    Way {
        file: "vyron-ui/src/project.rs",
        function: "replaced_on_disk",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_is_replaced_in_the_project_is_told_and_kept",
        ),
    },
    Way {
        file: "vyron-ui/src/told.rs",
        function: "all_changed",
        test: ("vyron-ui/src/told/tests.rs", "many_files_are_told_as_one"),
    },
    Way {
        file: "vyron-ui/src/told.rs",
        function: "tell_brought",
        test: ("vyron-ui/src/told/tests.rs", "what_is_left_is_told_later"),
    },
    Way {
        file: "vyron-ui/src/tool_host.rs",
        function: "changed",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_other_tools_write_is_told_and_shown",
        ),
    },
    Way {
        file: "vyron-ui/src/tool_host.rs",
        function: "door",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_other_tools_write_is_told_and_shown",
        ),
    },
    Way {
        file: "vyron-ui/src/tours.rs",
        function: "tour_put",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "what_the_memory_and_the_tours_write_is_told",
        ),
    },
    Way {
        file: "vyron-ui/src/workbench.rs",
        function: "on_response",
        test: (
            "vyron-ui/tests/workbench/door.rs",
            "a_save_is_told_whatever_the_document_becomes",
        ),
    },
];

/// The crates that write files in ways this test does not see, or that watch
/// them: VYRON reads again what it was told of.
const WRITERS: &[&str] = &["atomicwrites", "fs-err", "fs_extra", "notify", "tempfile"];

/// What the lists say of a file.
#[derive(Default)]
struct Rules<'a> {
    known: Vec<&'a Known>,
    /// The functions that may open the door of the person.
    of_person: Vec<&'a str>,
    ways: Vec<&'a str>,
}

/// What a file has of the lists: all of them must still be needed.
#[derive(Default)]
struct Seen {
    known: BTreeSet<String>,
    of_person: BTreeSet<String>,
    ways: BTreeSet<String>,
}

/// The paths a `use` brings, one by one: `use std::{fs, io::Read};` brings
/// `std::fs` and `std::io::Read`.
fn imports(text: &[char]) -> Vec<(usize, String)> {
    fn open(before: &str, tree: &str, found: &mut Vec<String>) {
        let Some((head, rest)) = tree.split_once('{') else {
            return found.push(format!("{before}{}", tree.trim()));
        };
        let inner = rest.rsplit_once('}').map_or(rest, |(inner, _)| inner);
        let before = format!("{before}{}", head.trim());
        let (mut depth, mut from) = (0, 0);
        for (i, c) in inner.char_indices() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                ',' if depth == 0 => {
                    open(&before, &inner[from..i], found);
                    from = i + 1;
                }
                _ => {}
            }
        }
        open(&before, &inner[from..], found);
    }
    let mut all = Vec::new();
    for at in places(text, "use ") {
        if !in_import(text, at + 4) {
            continue;
        }
        let tree: String = text[at + 4..].iter().take_while(|&&c| c != ';').collect();
        let mut found = Vec::new();
        open("", &tree, &mut found);
        all.extend(found.into_iter().map(|path| (at, path)));
    }
    all
}

/// Whether a text ends with this whole word.
fn ends_with_word(text: &[char], word: &str) -> bool {
    let word: Vec<char> = word.chars().collect();
    let before = text.strip_suffix(&*word);
    before.is_some_and(|before| before.last().is_none_or(|&c| !is_word(c)))
}

/// Whether a place is in what is given to one of these functions.
fn is_given_to(text: &[char], at: usize, functions: &[&str]) -> bool {
    let mut closed = 0;
    (0..at).rev().any(|i| match text[i] {
        ')' => {
            closed += 1;
            false
        }
        '(' if closed > 0 => {
            closed -= 1;
            false
        }
        '(' => functions.iter().any(|f| ends_with_word(&text[..i], f)),
        _ => false,
    })
}

/// Why a path cannot be brought by a `use`: what it writes would not be seen.
fn hides(path: &str) -> bool {
    let (path, other) = match path.split_once(" as ") {
        Some((path, _)) => (path.trim(), true),
        None => (path, false),
    };
    // `use std::fs::{self as disk}`.
    let path = path.strip_suffix("::self").unwrap_or(path);
    let mut parts = path.rsplit("::");
    let (last, module) = (parts.next().unwrap_or(path), parts.next().unwrap_or(""));
    let named = MODULES.contains(&last) || TYPES.contains(&last);
    let writes = WRITES.contains(&format!("{module}::{last}").as_str());
    // A `trash` of its own, a `write_atomic` under another name.
    let alone = other && WRITES.iter().any(|w| w.trim_end_matches('(') == last);
    // `fs::*` brings them all; `ops::*` too.
    let ours = other && OWN_NAMES.contains(&last);
    writes || alone || ours || (other && named) || (last == "*" && MODULES.contains(&module))
}

/// The functions that lead to one of `starting`, themselves included: by a
/// call to a function of this file.
fn leading<'a>(
    text: &[char],
    all: &'a [Function],
    mut starting: BTreeSet<&'a str>,
) -> BTreeSet<&'a str> {
    loop {
        let before = starting.len();
        for f in all {
            let body = &text[f.body.clone()];
            let calls = |name: &&str| {
                // Not a method of something else, nor of another module.
                places(body, &format!("{name}(")).into_iter().any(|at| {
                    let head: String = body[at.saturating_sub(6)..at].iter().collect();
                    head.ends_with("self.")
                        || head.ends_with("Self::")
                        || !head.ends_with(['.', ':'])
                })
            };
            if starting.iter().any(calls) {
                starting.insert(&f.name);
            }
        }
        if starting.len() == before {
            return starting;
        }
    }
}

/// What is wrong in a file.
fn faults(file: &str, source: &str, rules: &Rules, seen: &mut Seen) -> Vec<String> {
    let bare: Vec<char> = bare(source).chars().collect();
    let all = functions(&bare);
    let mut wrong = Vec::new();
    let line = |at: usize| bare[..at].iter().filter(|&&c| c == '\n').count() + 1;
    // The innermost function that holds a place.
    let holds = |at: usize| {
        let inner = all.iter().filter(|f| f.body.contains(&at));
        inner.min_by_key(|f| f.body.len()).map(|f| f.name.as_str())
    };
    for (at, path) in imports(&bare) {
        if hides(&path) {
            wrong.push(format!(
                "{file}:{}: `{path}` is imported: call it by its module, to be seen here",
                line(at)
            ));
        }
    }
    let mut starting: BTreeSet<&str> = BTreeSet::new();
    for write in WRITES {
        for at in places(&bare, write) {
            // Where it is written, or brought: not where it is called.
            if bare[..at].ends_with(&['f', 'n', ' ']) || in_import(&bare, at) {
                continue;
            }
            // The one of the door, which has this name too.
            let before: String = bare[at.saturating_sub(5)..at].iter().collect();
            if before == "door." {
                continue;
            }
            let of_its_own = |name: &&str| ends_with_word(&bare[..at], name);
            if *write == ".save(" && OWN_SAVES.iter().any(of_its_own) {
                continue;
            }
            let Some(name) = holds(at) else {
                wrong.push(format!("{file}:{}: `{write}` out of a function", line(at)));
                continue;
            };
            let known = rules.known.iter().find(|k| k.functions.contains(&name));
            match known {
                Some(k) => {
                    seen.known.insert(name.to_owned());
                    if !k.settled {
                        starting.insert(name);
                    }
                }
                None => wrong.push(format!(
                    "{file}:{}: `{name}` writes (`{write}`) without the door: see the top of \
                     this test",
                    line(at)
                )),
            }
        }
    }
    // What another file can call to reach them writes too, by the name of the
    // file or of its type.
    let starting = leading(&bare, &all, starting);
    for f in all.iter().filter(|f| f.public) {
        let named = |w: &&str| w.trim_end_matches('(').rsplit("::").next() == Some(&f.name);
        if starting.contains(f.name.as_str()) && !WRITES.iter().any(named) {
            wrong.push(format!(
                "{file}:{}: `{name}` is public and writes: add it to WRITES as it is called \
                 (`module::{name}`), so that its callers are seen",
                line(f.body.start),
                name = f.name,
            ));
        }
    }
    for door in DOORS {
        for at in places(&bare, door) {
            if bare[..at].ends_with(&['f', 'n', ' ']) {
                continue;
            }
            let Some(name) = holds(at) else {
                wrong.push(format!("{file}:{}: `{door}` out of a function", line(at)));
                continue;
            };
            if *door == "Door::of_person(" && !rules.of_person.contains(&name) {
                wrong.push(format!(
                    "{file}:{}: `{name}` opens the door of the person: use the one of the \
                     project, that nothing leaves",
                    line(at)
                ));
            } else if *door == "Door::of_person(" {
                seen.of_person.insert(name.to_owned());
            }
            match rules.ways.contains(&name) {
                true => drop(seen.ways.insert(name.to_owned())),
                false => wrong.push(format!(
                    "{file}:{}: `{name}` writes or tells it (`{door}`): add it to WAYS, with the \
                     test that goes through it",
                    line(at)
                )),
            }
        }
    }
    // Thrown away, what was written is told to nobody. `_told` is what the
    // compiler proposes for a name that nobody uses.
    for thrown in ["let _", "drop("] {
        let mut from = 0;
        while let Some(at) = find(&bare, thrown, from) {
            let end = (at..bare.len()).find(|&i| bare[i] == ';');
            let end = end.unwrap_or(bare.len());
            from = at + 1;
            if at > 0 && is_word(bare[at - 1]) {
                continue;
            }
            // Sent to somebody, it is theirs to tell.
            let kept = |t: &&str| {
                let place = find(&bare[..end], t, at);
                place.is_some_and(|place| !is_given_to(&bare[at..], place - at, &["send"]))
            };
            let told = ["door.close()", "files_changed(", "Changes::", ".door("];
            if told.iter().any(kept) {
                wrong.push(format!(
                    "{file}:{}: what was written is thrown away: tell it",
                    line(at)
                ));
            }
        }
    }
    // What Git writes is told by the one way to run it.
    for git in GIT_WRITES {
        for at in places(&bare, git) {
            if !is_given_to(&bare, at, GIT_TELLS) {
                wrong.push(format!(
                    "{file}:{}: `{git}` changes files without telling it: give it to `git_run`",
                    line(at)
                ));
            }
        }
    }
    for at in places(&bare, ".action = Some(") {
        let (its, starts) = GIT_STARTS;
        if file != its || !holds(at).is_some_and(|name| starts.contains(&name)) {
            wrong.push(format!(
                "{file}:{}: only `git_action` gives Git something to do: it tells what it touches",
                line(at)
            ));
        }
    }
    // Another name would hide it.
    for at in places(&bare, "type ") {
        let name: String = bare[at..].iter().take_while(|&&c| c != ';').collect();
        let hidden = |t: &&str| {
            let end = name.trim_end().strip_suffix(*t);
            end.is_some_and(|head| head.ends_with([':', ' ']) && head.contains('='))
        };
        if TYPES.iter().chain(OWN_NAMES).any(hidden) {
            wrong.push(format!("{file}:{}: a writer under another name", line(at)));
        }
    }
    wrong
}

/// The crate of a file.
fn crate_of(file: &str) -> &str {
    file.split('/').next().unwrap_or(file)
}

/// Whether a file has this test.
fn has_test(file: &str, name: &str) -> bool {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(file);
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let its = format!("fn {name}(");
    // Some run from a list of their own, by their name.
    let listed = format!("\"{name}\",");
    let mut lists = text.split("tests![").skip(1);
    let is_listed = lines.contains(&&*listed)
        || lists.any(|list| {
            let list = list.split(']').next().unwrap_or_default();
            list.split(',').any(|known| known.trim() == name)
        });
    if is_listed && lines.iter().any(|line| line.starts_with(&its)) {
        return true;
    }
    let is_attribute = |line: &&&str| line.starts_with("#[");
    lines.iter().enumerate().any(|(i, line)| {
        let mut above = lines[..i].iter().rev().take_while(is_attribute);
        line.starts_with(&its) && above.any(|a| *a == "#[test]")
    })
}

#[test]
fn whatever_writes_goes_through_the_door() {
    let files = sources();
    assert!(files.len() > 300, "the sources are read: {}", files.len());
    let mut wrong = Vec::new();
    for (file, source) in &files {
        if CRATES.iter().any(|(name, _)| *name == crate_of(file)) {
            continue;
        }
        let person = OF_PERSON.iter().filter(|(f, _, _)| f == file);
        let rules = Rules {
            known: KNOWN.iter().filter(|k| k.file == file).collect(),
            of_person: person.map(|(_, function, _)| *function).collect(),
            ways: (WAYS.iter().filter(|w| w.file == file))
                .map(|w| w.function)
                .collect(),
        };
        let mut seen = Seen::default();
        wrong.extend(faults(file, source, &rules, &mut seen));
        // The lists stay short: what is not needed any more leaves them.
        let known = rules.known.iter().flat_map(|k| k.functions);
        for (list, names, seen) in [
            ("KNOWN", known.copied().collect(), &seen.known),
            ("OF_PERSON", rules.of_person, &seen.of_person),
            ("WAYS", rules.ways, &seen.ways),
        ] {
            let names: Vec<&str> = names;
            for name in names.iter().filter(|name| !seen.contains(**name)) {
                wrong.push(format!("{file}: `{name}` does not need to be in {list}"));
            }
        }
    }
    let listed = KNOWN.iter().map(|k| (k.file, k.why));
    let listed = listed.chain(OF_PERSON.iter().map(|(file, _, why)| (*file, *why)));
    for (file, why) in listed.chain(WAYS.iter().map(|w| (w.file, w.function))) {
        if !files.iter().any(|(known, _)| known == file) {
            wrong.push(format!("{file}: no such file ({why})"));
        }
    }
    for way in WAYS {
        let (file, name) = way.test;
        if !has_test(file, name) {
            wrong.push(format!("{file}: no test `{name}`, for `{}`", way.function));
        }
    }
    assert!(wrong.is_empty(), "\n{}\n", wrong.join("\n"));
}

/// Who writes without waiting for the disk after each file: works on many
/// files that the person does by a gesture in the code. After a power cut, a
/// file of theirs can be cut short: what is not in this list waits.
const IN_BATCH: &[&str] = &[
    "vyron-tools/src/rewrite.rs",
    "vyron-ui/src/lsp/writing.rs",
    "vyron-ui/src/markdown_links.rs",
];

#[test]
fn only_some_do_not_wait_for_the_disk() {
    let files = sources();
    let batches = files.iter().filter(|(_, source)| {
        let text: Vec<char> = bare(source).chars().collect();
        !places(&text, ".in_batch(").is_empty()
    });
    let names: Vec<&str> = batches.map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, IN_BATCH);
}

/// A crate that writes nothing any more has no exception to keep.
#[test]
fn each_crate_left_out_still_writes() {
    let files = sources();
    for (name, why) in CRATES {
        let writes = files.iter().filter(|(file, _)| crate_of(file) == *name);
        let mut writes = writes.map(|(_, source)| bare(source).chars().collect::<Vec<_>>());
        let writes = writes.any(|text| WRITES.iter().any(|w| !places(&text, w).is_empty()));
        assert!(
            writes,
            "{name} writes nothing: take it out of CRATES ({why})"
        );
    }
}

/// What `vyron-core` lends to the others to write is in the list.
#[test]
fn the_files_of_vyron_are_written_by_names_that_are_seen() {
    let files = sources();
    let file = "vyron-core/src/safe_file.rs";
    let (_, source) = files.iter().find(|(name, _)| name == file).unwrap();
    let text: Vec<char> = bare(source).chars().collect();
    let all = functions(&text);
    let writes = |f: &&Function| {
        let body = &text[f.body.clone()];
        WRITES.iter().any(|w| !places(body, w).is_empty())
    };
    let starting = all.iter().filter(writes).map(|f| f.name.as_str()).collect();
    let starting = leading(&text, &all, starting);
    for f in all.iter().filter(|f| f.public) {
        let named = format!("safe_file::{}", f.name);
        // It reads, and puts aside what cannot be read.
        let known = f.name == "read" || WRITES.contains(&named.as_str());
        let writes = starting.contains(f.name.as_str());
        assert!(known || !writes, "`{named}` writes: add it to WRITES");
    }
}

#[test]
fn no_crate_writes_in_another_way() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut manifests = vec![crates.join("../Cargo.toml")];
    for entry in std::fs::read_dir(crates).unwrap().flatten() {
        manifests.push(entry.path().join("Cargo.toml"));
    }
    for manifest in manifests {
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        for line in text.lines() {
            let name = line.split(['=', '.', ' ']).next().unwrap_or_default();
            assert!(
                !WRITERS.contains(&name),
                "{}: {name} writes where this test does not look",
                manifest.display()
            );
        }
    }
}

/// What this test says of a file that is not in the lists.
fn said(source: &str) -> Vec<String> {
    faults("tool.rs", source, &Rules::default(), &mut Seen::default())
}

#[test]
fn a_tool_that_forgets_is_caught() {
    for source in [
        "fn go() { std::fs::write(&path, text); }",
        "fn go() { let done = fs::create_dir_all(dir).and_then(|()| save()); }",
        "fn go() { let write = std::fs::write; }",
        "fn go() { File::create(&path); }",
        "fn go() { std::fs::OpenOptions::new().append(true).open(&path); }",
        "fn go() { std::os::unix::fs::symlink(target, link); }",
        "fn go() { image::save_buffer(&path, &bytes, w, h, color); }",
        "fn go() { vyron_filesystem::write_atomic(&path, &bytes); }",
        "fn go() { ops::rename(&from, &to); }",
        "fn go() { vyron_core::safe_file::write(&path, bytes, how, good); }",
        "fn go() { history::record(&dir, &path, text, Origin::Agent); }",
        "static CLEAN: fn() = || { std::fs::remove_file(\"a\"); };",
        // Hidden by the way it is brought.
        "use std::fs::write;",
        "use std::fs::{File, write};",
        "use std::{fs::{read, remove_file}, io};",
        "use std::fs::*;",
        "use std::fs as disk;",
        "use std::fs::{self as disk, File};",
        "use std::fs::File as Paper;",
        "use vyron_filesystem::{Door, ops as files};",
        "use vyron_filesystem::write_atomic as put;",
        "type Paper = std::fs::File;",
        // A door that is not in the lists, or is thrown away.
        "fn go(host: &mut dyn Host) { host.write(&root, &path, b\"\"); }",
        "fn go(&mut self) { self.files_changed(changes); }",
        "fn go(mut door: Door) { let _ = door.close(); }",
        "fn go(mut door: Door) { drop(door.close()); }",
        "fn go() { let _ = Changes::one(By::Tool, path, What::Written); }",
        // As the compiler proposes for what is not used.
        "fn go(mut door: Door) { let _told = door.close(); }",
        "fn go(mut door: Door) { let _: Changes = door.close(); }",
        "fn go() { image.save(&path).ok(); }",
        "fn go() { RgbaImage::new(4, 3).save(&path).unwrap(); }",
        "use vyron_filesystem::Door as Gate;\nfn go() { Gate::of_person(None); }",
        "use vyron_filesystem::{By, Changes as Done};",
        "type Gate = vyron_filesystem::Door;",
        // Git, asked by another way than the one that tells what it did.
        "fn go(repo: &Repo) { repo.discard(&paths); }",
        "fn go(repo: Repo) { let done = Job::start(move |_| repo.pull(), wake); }",
        "fn go(&mut self) { self.git.state.action = Some(Job::start(work, wake)); }",
    ] {
        assert_eq!(said(source).len(), 1, "{source}\n{:?}", said(source));
    }
    // Neither of the two is allowed.
    let person = said("fn go() { let door = Door::of_person(None); }");
    assert_eq!(person.len(), 2, "{person:?}");
}

#[test]
fn a_tool_that_writes_nothing_is_left_alone() {
    for source in [
        "// fs::write\nfn go() { let l = \"fs::write\"; std::fs::read(&path); }",
        "fn go() { let link = std::fs::symlink_metadata(&path); path.symlink_metadata(); }",
        "fn go() { let to = ops::moved(&path, &from, &to); ops::new_path(dir, name); }",
        "use std::fs::{File, Metadata};\nuse std::fs;\nuse std::{fs::File, io::Write};",
        "use vyron_filesystem::{Door, history::{Origin, versions}, inside, ops};",
        "use vyron_core::safe_file::{self, Held};",
        "#[cfg(test)]\nmod tests { fn go() { std::fs::write(&path, text); } }",
        "type Files = Vec<File>;\nfn go(socket: Socket) { let _ = socket.close(); }",
        // Handed on, it is told by who takes it.
        "fn go() { let _ = tx.send(Changes::new(By::Git)); }",
        "fn go() { let _sent = tx.send((id, door.close())); }",
        "fn go(&self) { self.save(); let _held = lock(); }",
        "fn go(&mut self) { self.git_run(move |r| match how { How::All => r.pull() }); }",
    ] {
        assert_eq!(said(source), [""; 0], "{source}");
    }
}

#[test]
fn an_engine_shows_its_writers() {
    let engine = "fn put(path: &Path) { std::fs::write(path, b\"\"); }\n\
                  impl Kit { fn go(&self) { put(&self.0); } pub fn twice(&self) { self.go(); } }\n\
                  pub fn other(kit: &Bell) { kit.put(); }";
    let mut known = Known {
        file: "engine.rs",
        functions: &["put"],
        settled: false,
        why: "a test",
    };
    let wrong = |known: &Known| {
        let rules = Rules {
            known: vec![known],
            ..Rules::default()
        };
        let mut seen = Seen::default();
        let wrong = faults("engine.rs", engine, &rules, &mut seen);
        assert!(seen.known.contains("put"));
        wrong
    };
    let said = wrong(&known);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("`twice` is public"), "{said:?}");
    known.settled = true;
    assert_eq!(wrong(&known), [""; 0]);
}

#[test]
fn a_way_that_is_listed_is_let_through() {
    let tool = "fn go(&self) { let mut door = Door::of_person(None); }";
    let rules = Rules {
        of_person: vec!["go"],
        ways: vec!["go"],
        ..Rules::default()
    };
    let mut seen = Seen::default();
    assert_eq!(faults("tool.rs", tool, &rules, &mut seen), [""; 0]);
    assert!(seen.ways.contains("go") && seen.of_person.contains("go"));
    // The test it names must be one.
    let here = "vyron-core/tests/one_door_to_write.rs";
    assert!(has_test(here, "a_way_that_is_listed_is_let_through"));
    assert!(!has_test(here, "faults") && !has_test(here, "nothing_like_it"));
}
