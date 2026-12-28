//! What it takes to debug a file of JavaScript or TypeScript: Node, new
//! enough, and for what it does not run as it is, the tool of the project
//! that does.

use crate::adapters::{Adapter, Kind, Plan, Problem, launch_arguments, root_with};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use vyron_core::process::{no_window, which};

/// The first Node that runs TypeScript, when asked to.
const TYPED: (u32, u32) = (22, 6);
/// How its command says it.
const ASKED: &str = "--experimental-strip-types";

/// Gets ready to debug a file: its program is Node.
pub(crate) fn prepare(file: &Path, top: Option<&Path>, args: &[String]) -> Result<Plan, Problem> {
    let program = which("node").ok_or_else(|| Problem::Missing {
        adapter: Kind::Node.name(),
        install: "https://nodejs.org/".to_owned(),
    })?;
    let folder = file.parent().unwrap_or(file).to_path_buf();
    let cwd = top.map_or(folder, Path::to_path_buf);
    let extension = file.extension().and_then(|e| e.to_str());
    let extension = extension.unwrap_or_default().to_ascii_lowercase();
    let mixed = matches!(extension.as_str(), "jsx" | "tsx");
    let plan = |launch: Value, cwd: PathBuf| Plan {
        launch,
        adapter: Adapter {
            kind: Kind::Node,
            program: program.clone(),
            args: Vec::new(),
        },
        cwd,
        built: None,
        attached: false,
        there: None,
    };
    if let Some((tool, runner)) = tests_with(file, top) {
        // As in a terminal of the package.
        let cwd = root_with(file, "package.json", top).unwrap_or(cwd);
        let mut all = tool.arguments(file.strip_prefix(&cwd).unwrap_or(file));
        all.extend_from_slice(args);
        let mut launch = launch_arguments(Kind::Node, &runner, &all, &cwd);
        launch["beside"] = json!(tool == Tests::Vitest);
        return Ok(plan(launch, cwd));
    }
    let mut options = Vec::new();
    if mixed || matches!(extension.as_str(), "ts" | "mts" | "cts") {
        if let Some(loader) = loader(file, top) {
            options = vec!["--import".to_owned(), address(&loader)];
        } else if mixed {
            return Err(Problem::NodeNeeds {
                tool: "tsx",
                install: adds(file, top, "tsx"),
            });
        } else {
            let has = ask_version(&program);
            match has.as_deref().and_then(version) {
                Some(numbers) if numbers < TYPED => {
                    return Err(Problem::OldNode {
                        has: has.unwrap_or_default(),
                        needs: "22.18",
                    });
                }
                Some(numbers) if !by_itself(numbers) => options.push(ASKED.to_owned()),
                _ => {}
            }
        }
    }
    let mut launch = launch_arguments(Kind::Node, file, args, &cwd);
    launch["nodeArgs"] = json!(options);
    Ok(plan(launch, cwd))
}

/// The tools whose tests Node does not run by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tests {
    Vitest,
    Jest,
    Mocha,
}

impl Tests {
    const ALL: [Tests; 3] = [Tests::Vitest, Tests::Jest, Tests::Mocha];

    /// Its program, in a project that has it.
    fn program(self) -> &'static str {
        match self {
            Tests::Vitest => "node_modules/vitest/vitest.mjs",
            Tests::Jest => "node_modules/jest/bin/jest.js",
            Tests::Mocha => "node_modules/mocha/bin/mocha.js",
        }
    }

    /// What a file of its tests imports; the others know it without a word.
    fn imported(self) -> &'static str {
        match self {
            Tests::Vitest => "vitest",
            Tests::Jest => "@jest/globals",
            Tests::Mocha => "mocha",
        }
    }

    /// Whether a `package.json` says its tests use it.
    fn is_of(self, package: &Value) -> bool {
        let name = match self {
            Tests::Vitest => "vitest",
            Tests::Jest => "jest",
            Tests::Mocha => "mocha",
        };
        let script = package["scripts"]["test"].as_str().unwrap_or_default();
        ["devDependencies", "dependencies"]
            .iter()
            .any(|list| package[*list][name].is_string())
            || script.split_whitespace().any(|word| word == name)
    }

    /// Runs the tests of one file, one after the other, without a limit of
    /// time: a stop lasts as long as the person looks.
    fn arguments(self, file: &Path) -> Vec<String> {
        let file = file.to_string_lossy().into_owned();
        let (options, file): (&[&str], _) = match self {
            Tests::Vitest => (
                &[
                    "run",
                    "--pool=threads",
                    "--no-file-parallelism",
                    "--testTimeout=0",
                    "--hookTimeout=0",
                    "--coverage.enabled=false",
                ],
                // It looks for this in the names it knows, written with `/`.
                file.replace('\\', "/"),
            ),
            // No limit of its own: the longest it takes, some days.
            Tests::Jest => (
                &[
                    "--runInBand",
                    "--coverage=false",
                    "--testTimeout=1000000000",
                    "--runTestsByPath",
                ],
                file,
            ),
            Tests::Mocha => (&["--timeout=0"], file),
        };
        let options = options.iter().map(|o| (*o).to_owned());
        options.chain([file]).collect()
    }
}

/// The tool that runs the tests of a file, and its program: the one it
/// imports, else the one of the project. None when the file has no tests, or those of
/// Node itself.
fn tests_with(file: &Path, top: Option<&Path>) -> Option<(Tests, PathBuf)> {
    let name = file.file_name()?.to_string_lossy().into_owned();
    let mut folders = file.parent()?.iter().filter_map(|f| f.to_str());
    let is_named = name.contains(".test.")
        || name.contains(".spec.")
        || folders.any(|f| matches!(f, "test" | "tests" | "__tests__" | "spec"));
    if !is_named {
        return None;
    }
    let text = std::fs::read_to_string(file).ok()?;
    let imports = |module: &str| {
        let quotes = ['"', '\''];
        quotes
            .iter()
            .any(|q| text.contains(&format!("{q}{module}{q}")))
    };
    let has = |call: &str| {
        text.lines().any(|line| {
            let rest = line.trim_start().strip_prefix(call);
            rest.is_some_and(|rest| rest.starts_with(['(', '.']))
        })
    };
    if imports("node:test") || !["test", "it", "describe", "suite"].into_iter().any(has) {
        return None;
    }
    let found = |tool: Tests| {
        let root = root_with(file, tool.program(), top)?;
        Some((tool, root.join(tool.program())))
    };
    if let Some(tool) = Tests::ALL.into_iter().find(|t| imports(t.imported())) {
        return found(tool);
    }
    // Several may be there: the one the project says it uses.
    let mut folder = file.parent();
    while let Some(here) = folder {
        let text = std::fs::read_to_string(here.join("package.json")).unwrap_or_default();
        let package = serde_json::from_str(&text).unwrap_or(Value::Null);
        if let Some(tool) = Tests::ALL.into_iter().find(|t| t.is_of(&package)) {
            return found(tool);
        }
        folder = here.parent().filter(|_| Some(here) != top);
    }
    Tests::ALL.into_iter().find_map(found)
}

/// Whether this Node runs TypeScript without being asked.
fn by_itself((major, minor): (u32, u32)) -> bool {
    match major {
        22 => minor >= 18,
        23 => minor >= 6,
        _ => major > 23,
    }
}

/// The two first numbers of `v22.18.0`.
fn version(text: &str) -> Option<(u32, u32)> {
    let mut numbers = text.trim().trim_start_matches('v').split('.');
    Some((numbers.next()?.parse().ok()?, numbers.next()?.parse().ok()?))
}

fn ask_version(node: &Path) -> Option<String> {
    let said = no_window(&mut Command::new(node))
        .arg("--version")
        .env_remove("NODE_OPTIONS")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let said = String::from_utf8_lossy(&said.stdout);
    Some(said.trim().trim_start_matches('v').to_owned())
}

/// `tsx`, when the project has it: it runs what Node alone does not, and
/// says in source maps what it made. Never one of outside the folder open.
fn loader(file: &Path, top: Option<&Path>) -> Option<PathBuf> {
    let within = "node_modules/tsx/dist/loader.mjs";
    root_with(file, within, top).map(|root| root.join(within))
}

/// The address of a file, that `--import` wants.
fn address(file: &Path) -> String {
    let mut out = String::from("file://");
    let text = file.to_string_lossy();
    if cfg!(windows) {
        out.push('/');
    }
    for byte in text.bytes() {
        match byte {
            b'\\' if cfg!(windows) => out.push('/'),
            b'/' | b'-' | b'_' | b'.' | b'~' | b':' => out.push(char::from(byte)),
            _ if byte.is_ascii_alphanumeric() => out.push(char::from(byte)),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The command that adds a tool to the project, with what it is managed by.
fn adds(file: &Path, top: Option<&Path>, tool: &str) -> String {
    let locked = [
        ("pnpm-lock.yaml", "pnpm add -D"),
        ("yarn.lock", "yarn add -D"),
        ("bun.lock", "bun add -d"),
        ("bun.lockb", "bun add -d"),
    ];
    let with = locked
        .iter()
        .find(|(lock, _)| root_with(file, lock, top).is_some());
    format!("{} {tool}", with.map_or("npm install -D", |(_, with)| with))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_runs_typescript_by_itself_or_not() {
        for (text, itself, asked) in [
            ("v20.19.1", false, false),
            ("22.6.0", false, true),
            ("v22.17.9", false, true),
            ("v22.18.0", true, true),
            ("23.5.0", false, true),
            ("v23.6.0", true, true),
            ("v26.0.0", true, true),
        ] {
            let has = version(text).unwrap();
            assert_eq!((by_itself(has), has >= TYPED), (itself, asked), "{text}");
        }
        assert_eq!(version("unknown"), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn the_address_of_a_file_keeps_its_letters() {
        assert_eq!(
            address(Path::new("/a b/é#.mjs")),
            "file:///a%20b/%C3%A9%23.mjs"
        );
    }

    #[test]
    fn the_tests_of_a_file_run_with_the_tool_of_the_project() {
        let folder = std::env::temp_dir().join(format!("vyron-tested-{}", std::process::id()));
        let write = |path: &str, text: &str| {
            let path = folder.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        };
        for tool in Tests::ALL {
            write(tool.program(), "");
        }
        let with = |file: &Path| tests_with(file, Some(&folder)).map(|(tool, _)| tool);
        let globals = "describe(\"half\", () => {\n  it(\"halves\", () => {});\n});\n";
        let file = write("api/src/half.test.ts", globals);
        for (package, tool) in [
            (r#"{"devDependencies": {"mocha": "^12"}}"#, Tests::Mocha),
            (r#"{"devDependencies": {"jest": "^30"}}"#, Tests::Jest),
            (r#"{"scripts": {"test": "vitest run"}}"#, Tests::Vitest),
        ] {
            write("package.json", package);
            assert_eq!(with(&file), Some(tool), "{package}");
        }
        // What the file imports comes first, and Node runs its own tests.
        let file = write(
            "a.spec.js",
            "import { it } from '@jest/globals';\nit('a', b);\n",
        );
        assert_eq!(with(&file), Some(Tests::Jest));
        let file = write(
            "b.test.js",
            "import test from \"node:test\";\ntest(\"a\", b);\n",
        );
        assert_eq!(with(&file), None);
        // A program that is no test, though its folder says so.
        let file = write("test/serve.js", "console.log(\"ready\");\n");
        assert_eq!(with(&file), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_missing_tool_is_added_with_the_manager_of_the_project() {
        let folder = std::env::temp_dir().join(format!("vyron-adds-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("src")).unwrap();
        let file = folder.join("src/a.tsx");
        assert_eq!(adds(&file, Some(&folder), "tsx"), "npm install -D tsx");
        std::fs::write(folder.join("pnpm-lock.yaml"), "").unwrap();
        assert_eq!(adds(&file, Some(&folder), "tsx"), "pnpm add -D tsx");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
