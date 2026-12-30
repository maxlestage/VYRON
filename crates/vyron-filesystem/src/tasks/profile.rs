//! How a project is built: as it is written, or optimised as for those who
//! will use it. The same choice for all the tools that have it.

use super::{Group, Task};
use crate::made_of::{Source, manifest};
use std::path::Path;

/// Whether a tool of a project has the choice.
pub fn has_release(tool: Source) -> bool {
    matches!(
        tool,
        Source::Cargo | Source::CMake | Source::DotNet | Source::Swift | Source::Zig
    )
}

/// Where CMake builds the optimised program: it keeps what it was told in
/// the folder it builds in, and must not mix both.
const CMAKE: &str = "build/release";

impl Task {
    /// The same task, optimised: as it is when its tool has no such choice,
    /// or when it builds nothing. `root` is that of the open project.
    pub fn in_release(&self, root: &Path) -> Task {
        let command = match (self.source, self.group) {
            (Source::Cargo, Group::Build | Group::Test | Group::Run)
                if !self.command.contains("--release") =>
            {
                format!("{} --release", self.command)
            }
            (Source::DotNet, _)
                if matches!(self.name.as_str(), "build" | "test" | "run" | "clean") =>
            {
                format!("{} -c Release", self.command)
            }
            // Its tests need what only the other way of building leaves.
            (Source::Swift, Group::Build | Group::Run) => format!("{} -c release", self.command),
            // The project says whether it lets the person choose.
            (Source::Zig, _) if zig_lets(&root.join(&self.folder)) => {
                format!("{} -Doptimize=ReleaseSafe", self.command)
            }
            // A preset says how it is built.
            (Source::CMake, _) if self.commands().any(|c| c.contains("--preset ")) => {
                return self.clone();
            }
            (Source::CMake, _) => return self.cmake_release(),
            _ => return self.clone(),
        };
        self.renamed(command, self.first.clone())
    }

    fn renamed(&self, command: String, first: Vec<String>) -> Task {
        Task {
            name: format!("{} · release", self.name),
            command,
            first,
            ..self.clone()
        }
    }

    fn cmake_release(&self) -> Task {
        let change = |command: &String| {
            let there = command
                .replace(
                    "-B build",
                    &format!("-B {CMAKE} -DCMAKE_BUILD_TYPE=Release"),
                )
                .replace(
                    "--build build",
                    &format!("--build {CMAKE} --config Release"),
                )
                .replace("--test-dir build", &format!("--test-dir {CMAKE}"));
            there.replace("-C Debug", "-C Release")
        };
        let first = self.first.iter().map(change).collect();
        self.renamed(change(&self.command), first)
    }
}

fn zig_lets(folder: &Path) -> bool {
    let file = manifest(folder, Source::Zig).and_then(|path| std::fs::read_to_string(path).ok());
    file.is_some_and(|text| text.contains("standardOptimizeOption"))
}
