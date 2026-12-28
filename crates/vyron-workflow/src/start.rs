//! A first file for a project that has none.

use crate::file::{Check, FORMAT};
use std::fmt::Write;
use vyron_core::Strings;
use vyron_filesystem::tasks::{Group, Source, Task, default_for};

/// The text of a first file, made of what the project already does: its
/// format, its analysis, its secrets, its tests, its build. The person reads
/// it before anything runs.
pub fn starter(tasks: &[Task], t: &Strings) -> String {
    // Those of the projects inside are for the person to add.
    let own = || (tasks.iter()).filter(|task| task.folder.as_os_str().is_empty());
    let named = |name: &str| own().find(|task| task.name == name);
    let cargo = own().any(|task| task.source == Source::Cargo);
    let mut out = format!(
        "# {}\n\nformat = {FORMAT}\n\n[[workflow]]\nid = \"verify\"\nname = {}\n",
        t.wf_starter,
        text(t.wf_starter_name)
    );
    let mut step = |id: &str, name: &str, act: &str, what: &str| {
        let (name, what) = (text(name), text(what));
        let _ = write!(
            out,
            "\n[[workflow.step]]\nid = \"{id}\"\nname = {name}\n{act} = {what}\n"
        );
    };
    // As they are, the tasks of Cargo change the files, and pass with
    // warnings.
    if cargo {
        step("format", t.wf_format_step, "run", "cargo fmt --all --check");
        let clippy = "cargo clippy --workspace --all-targets -- -D warnings";
        step("analysis", t.wf_analysis_step, "run", clippy);
    } else if let Some(lint) = named("lint").or_else(|| named("vet")) {
        step("analysis", t.wf_analysis_step, "task", &lint.title());
    }
    let secrets = Check::Secrets.word();
    step("secrets", t.wf_secrets_step, "check", secrets);
    for (id, name, group) in [
        ("tests", t.wf_tests_step, Group::Test),
        ("build", t.wf_build_step, Group::Build),
    ] {
        if let Some(task) = default_for(tasks, group) {
            step(id, name, "task", &task.title());
        }
    }
    out
}

/// A text as TOML writes it.
fn text(text: &str) -> String {
    toml::Value::from(text).to_string()
}
