//! The external agents VYRON knows how to start, to fill the form of one that
//! is found on the computer: data, and nothing of the engine depends on it.

use std::path::PathBuf;

/// An agent VYRON knows. How it asks is not here: the person chooses among
/// the modes it offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownAgent {
    /// Its name, for the person.
    pub name: &'static str,
    /// The names its program has: the first one found is taken.
    pub programs: &'static [&'static str],
    /// The arguments that make it speak the protocol.
    pub args: &'static [&'static str],
    /// The variables that hold its key: their names, never a value.
    pub keep: &'static [&'static str],
    /// The page of its makers that says all this.
    pub source: &'static str,
    /// The day that page was read: `2026-12-23`.
    pub checked: &'static str,
}

/// The agents offered when they are on the computer: those that led a whole
/// mission in VYRON, as their makers publish them. For any other, the person
/// types the program.
pub const KNOWN_AGENTS: &[KnownAgent] = &[
    KnownAgent {
        name: "OpenCode",
        programs: &["opencode"],
        args: &["acp"],
        // It keeps its own accounts: `opencode auth login`.
        keep: &[],
        source: "https://opencode.ai/docs/acp/",
        checked: "2026-12-29",
    },
    KnownAgent {
        name: "Gemini CLI",
        programs: &["gemini"],
        // The copy is a folder it never saw: it would not take the tools VYRON
        // lends it. The person trusted the project already.
        args: &["--acp", "--skip-trust"],
        keep: &["GEMINI_API_KEY"],
        source: "https://geminicli.com/docs/cli/acp-mode/",
        checked: "2026-12-29",
    },
];

/// Those of `list` that are on the computer, with the full path of their
/// program. `which` finds a program by its name:
/// [`vyron_core::process::which`]. Nothing is started.
pub fn found(
    list: &[KnownAgent],
    which: impl Fn(&str) -> Option<PathBuf>,
) -> Vec<(&KnownAgent, PathBuf)> {
    let place = |agent: &KnownAgent| agent.programs.iter().find_map(|name| which(name));
    list.iter()
        .filter_map(|agent| Some((agent, place(agent)?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_first_program_found_is_taken() {
        let agent = |name, programs| KnownAgent {
            name,
            programs,
            args: &["--talk"],
            keep: &["NORA_KEY"],
            source: "https://example.com/agent",
            checked: "2026-12-23",
        };
        let list = [
            agent("Agent of Nora", &["nora", "nora-agent", "nora-old"]),
            agent("Another one", &["another"]),
        ];
        let which = |name: &str| {
            let there = ["nora-agent", "nora-old"].contains(&name);
            there.then(|| PathBuf::from("/tools").join(name))
        };
        let expected = [(&list[0], PathBuf::from("/tools/nora-agent"))];
        assert_eq!(found(&list, which), expected);
        assert_eq!(found(&[], which), []);
    }

    #[test]
    fn a_known_agent_says_where_it_was_read() {
        let mut names = HashSet::new();
        for agent in KNOWN_AGENTS {
            assert!(names.insert(agent.name.to_lowercase()), "{}", agent.name);
            assert!(!agent.programs.is_empty(), "{}", agent.name);
            assert!(agent.source.starts_with("https://"), "{}", agent.name);
            let day: Vec<_> = agent.checked.split('-').map(str::len).collect();
            assert_eq!(day, [4, 2, 2], "{}", agent.name);
        }
    }
}
