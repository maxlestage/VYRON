//! The versions a project asks for, and those of this computer.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use vyron_filesystem::tasks::{Task, detect};
use vyron_filesystem::toolchain::{Asked, By, Fit, Here, Kit, look, needs};

/// A folder of files, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn with(files: &[(&str, &str)]) -> Folder {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("vyron-toolchain-{}-{n}", std::process::id());
        let folder = Folder(std::env::temp_dir().join(name));
        std::fs::create_dir_all(&folder.0).unwrap();
        for (path, text) in files {
            folder.write(path, text);
        }
        folder
    }

    fn write(&self, path: &str, text: &str) -> PathBuf {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// What a project says, as it is shown, with its file.
fn said(folder: &Folder, inside: &str, kit: Kit) -> Vec<(String, String)> {
    let all = needs(&folder.0.join(inside), &folder.0, kit);
    all.iter()
        .map(|need| {
            let file = need.file.to_string_lossy().replace('\\', "/");
            (need.shown(), file)
        })
        .collect()
}

fn here(version: &str) -> Here {
    Here {
        version: Some(version.to_owned()),
        ..Here::default()
    }
}

/// Whether what a project of one file asks for fits a version.
fn fits(file: &str, text: &str, kit: Kit, version: &str) -> Fit {
    let folder = Folder::with(&[(file, text)]);
    let all = needs(&folder.0, &folder.0, kit);
    assert_eq!(all.len(), 1, "{file}: {text}");
    all[0].fits(&here(version))
}

#[test]
fn each_file_that_asks_for_a_version_is_read() {
    use Fit::{No, Unknown, Yes};
    let node = |v: &str| format!("{{\"engines\": {{\"node\": \"{v}\"}}}}");
    let python = |v: &str| format!("[project]\nname = \"shop\"\nrequires-python = \"{v}\"\n");
    for (kit, file, text, version, fit) in [
        (
            Kit::Rust,
            "rust-toolchain.toml",
            "[toolchain]\nchannel = \"1.85.0\"\n",
            "1.85.1",
            Yes,
        ),
        (Kit::Rust, "rust-toolchain", "1.85.0\n", "1.100.1", No),
        (Kit::Rust, "rust-toolchain", "nightly\n", "1.100.1", Unknown),
        (
            Kit::Rust,
            "Cargo.toml",
            "[package]\nrust-version = \"1.92\"\n",
            "1.100.1",
            Yes,
        ),
        (
            Kit::Rust,
            "Cargo.toml",
            "[workspace.package]\nrust-version = \"1.101\"\n",
            "1.100.1",
            No,
        ),
        (Kit::Node, ".nvmrc", "v22.3.0\n", "22.11.0", Yes),
        (Kit::Node, ".nvmrc", "v22.3.0\n", "22.2.0", No),
        (Kit::Node, ".nvmrc", "lts/iron\n", "18.0.0", Unknown),
        (Kit::Node, ".node-version", "# ours\n20\n", "22.0.0", No),
        (
            Kit::Node,
            "package.json",
            &node("^20.9 || >=22"),
            "21.0.0",
            No,
        ),
        (
            Kit::Node,
            "package.json",
            &node("^20.9 || >=22"),
            "24.1.0",
            Yes,
        ),
        (
            Kit::Python,
            ".python-version",
            "3.12.4\n3.11\n",
            "3.11.9",
            Yes,
        ),
        (Kit::Python, ".python-version", "3.12.4\n", "3.12.9", Yes),
        (
            Kit::Python,
            "pyproject.toml",
            &python(">=3.13"),
            "3.12.3",
            No,
        ),
        (
            Kit::Python,
            "pyproject.toml",
            "[tool.poetry.dependencies]\npython = \"^3.10\"\n",
            "3.12.3",
            Yes,
        ),
        (
            Kit::Go,
            "go.mod",
            "module shop\n\ngo 1.25 // since May\n",
            "1.24.7",
            No,
        ),
        (
            Kit::Go,
            "go.mod",
            "module shop\n\ngo 1.21\n\ntoolchain go1.24.2\n",
            "1.24.7",
            Yes,
        ),
        (
            Kit::Go,
            ".tool-versions",
            "nodejs 22\ngolang 1.25.1 # ours\n",
            "1.24.7",
            No,
        ),
    ] {
        assert_eq!(
            fits(file, text, kit, version),
            fit,
            "{file}: {text} ({version})"
        );
    }
}

#[test]
fn a_project_that_asks_for_nothing_is_left_alone() {
    let folder = Folder::with(&[
        (
            "Cargo.toml",
            "[package]\nname = \"shop\"\nrust-version.workspace = true\n",
        ),
        ("package.json", "{\"name\": \"shop\"}"),
        ("pyproject.toml", "not = [closed"),
        ("go.mod", "module shop\n"),
        (".tool-versions", "terraform 1.9\n"),
        (".nvmrc", "\n"),
    ]);
    for kit in [Kit::Rust, Kit::Node, Kit::Python, Kit::Go] {
        assert_eq!(said(&folder, "", kit), []);
    }
}

#[test]
fn a_project_inside_asks_first() {
    let folder = Folder::with(&[
        ("rust-toolchain.toml", "[toolchain]\nchannel = \"1.99.0\"\n"),
        (
            "Cargo.toml",
            "[workspace.package]\nrust-version = \"1.92\"\n",
        ),
        ("api/Cargo.toml", "[package]\nrust-version = \"1.95\"\n"),
        (".nvmrc", "20\n"),
        ("site/.nvmrc", "22\n"),
        ("go.mod", "module all\ngo 1.21\n"),
        ("tool/go.mod", "module tool\ngo 1.24\n"),
    ]);
    let own = |list: &[(&str, &str)]| -> Vec<(String, String)> {
        let own = |(a, b): &(&str, &str)| ((*a).to_owned(), (*b).to_owned());
        list.iter().map(own).collect()
    };
    assert_eq!(
        said(&folder, "api", Kit::Rust),
        own(&[
            ("≥ 1.95", "api/Cargo.toml"),
            ("1.99.0", "rust-toolchain.toml")
        ])
    );
    assert_eq!(
        said(&folder, "site", Kit::Node),
        own(&[("22", "site/.nvmrc")])
    );
    assert_eq!(
        said(&folder, "tool", Kit::Go),
        own(&[("≥ 1.24", "tool/go.mod")])
    );
    // Nothing above the open project is read.
    let all = needs(&folder.0.join("api"), &folder.0.join("api"), Kit::Rust);
    assert_eq!(all.len(), 1);
}

#[test]
fn what_brings_a_version_is_offered_only_when_it_would_help() {
    let install = |file: &str, text: &str, kit: Kit, by: By| {
        let folder = Folder::with(&[(file, text)]);
        let need = needs(&folder.0, &folder.0, kit).remove(0);
        let here = Here {
            by: Some(by),
            ..here("1.0.0")
        };
        (need.install(&here), need.comes_alone(&here))
    };
    let node = "{\"engines\": {\"node\": \">=22\"}}";
    let python = "[project]\nrequires-python = \">=3.13\"\n";
    let old = "[package]\nrust-version = \"1.101\"\n";
    for (file, text, kit, by, command, alone) in [
        (
            "rust-toolchain",
            "1.85.0",
            Kit::Rust,
            By::Rustup,
            Some("rustup toolchain install 1.85.0"),
            Some("rustup"),
        ),
        (
            "Cargo.toml",
            old,
            Kit::Rust,
            By::Rustup,
            Some("rustup update"),
            None,
        ),
        (
            "package.json",
            node,
            Kit::Node,
            By::Volta,
            Some("volta install node@22"),
            None,
        ),
        ("package.json", node, Kit::Node, By::Mise, None, None),
        (
            ".tool-versions",
            "nodejs 22.1.0",
            Kit::Node,
            By::Mise,
            Some("mise install node@22.1.0"),
            None,
        ),
        (
            ".python-version",
            "3.13.1",
            Kit::Python,
            By::Pyenv,
            Some("pyenv install 3.13.1"),
            None,
        ),
        ("pyproject.toml", python, Kit::Python, By::Pyenv, None, None),
        (
            "go.mod",
            "module a\ngo 1.99\n",
            Kit::Go,
            By::GoItself,
            None,
            Some("Go"),
        ),
        // The text of a project never becomes a command.
        (
            "rust-toolchain",
            "1.85;echo${IFS}hi",
            Kit::Rust,
            By::Rustup,
            None,
            Some("rustup"),
        ),
        (
            "rust-toolchain",
            "--help",
            Kit::Rust,
            By::Rustup,
            None,
            Some("rustup"),
        ),
        (
            ".tool-versions",
            "nodejs 22 20",
            Kit::Node,
            By::Mise,
            None,
            None,
        ),
    ] {
        let expected = (command.map(str::to_owned), alone);
        assert_eq!(install(file, text, kit, by), expected, "{file}: {text}");
    }
}

/// Looks for what a project asks, in the usual shell only.
fn seen(folder: &Path, kit: Kit, in_shell: &dyn Fn(&str) -> Option<String>) -> (Here, Fit) {
    let needs = needs(folder, folder, kit);
    let asked = Asked {
        folder,
        root: folder,
        kit,
        needs: &needs,
        in_shell,
    };
    let here = look(&asked, &AtomicBool::new(false), &|| true);
    let fit = needs[0].fits(&here);
    (here, fit)
}

#[test]
fn the_rust_of_this_computer_is_asked() {
    let old = Folder::with(&[("Cargo.toml", "[package]\nrust-version = \"1.50\"\n")]);
    let (here, fit) = seen(&old.0, Kit::Rust, &|_| None);
    assert_eq!(fit, Fit::Yes, "{here:?}");
    let next = Folder::with(&[("Cargo.toml", "[package]\nrust-version = \"99.0\"\n")]);
    let (here, fit) = seen(&next.0, Kit::Rust, &|_| None);
    assert_eq!(fit, Fit::No, "{here:?}");
    assert!(here.version.is_some_and(|v| v.starts_with("1.")));
}

#[test]
fn a_command_written_by_the_person_has_its_language() {
    assert_eq!(Kit::of_command("cargo run -p shop"), Some(Kit::Rust));
    assert_eq!(Kit::of_command("pnpm dev"), Some(Kit::Node));
    assert_eq!(Kit::of_command("make cargo"), None);
    assert_eq!(Kit::of_command(""), None);
}

#[test]
fn nothing_starts_once_the_leave_is_taken_back() {
    let folder = Folder::with(&[("Cargo.toml", "[package]\nrust-version = \"99.0\"\n")]);
    let needs = needs(&folder.0, &folder.0, Kit::Rust);
    let asked = Asked {
        folder: &folder.0,
        root: &folder.0,
        kit: Kit::Rust,
        needs: &needs,
        in_shell: &|_| None,
    };
    let here = look(&asked, &AtomicBool::new(false), &|| false);
    assert_eq!(
        (here.version.clone(), needs[0].fits(&here)),
        (None, Fit::Unknown)
    );
}

/// Managers of versions made for the test, on a computer that has nothing
/// else: only a program started apart can be given another `PATH`.
#[cfg(unix)]
mod managers {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const ROLE: &str = "VYRON_TEST_ROLE";

    /// Runs the test `name` again, as `role`, with only these programs.
    fn again(name: &str, role: &str, programs: &Folder, more: &[(&str, &Path)]) {
        for program in ["sh", "cat", "echo", "touch"] {
            let real = vyron_core::process::which(program).unwrap();
            std::os::unix::fs::symlink(real, programs.0.join("bin").join(program)).ok();
        }
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", name, "--nocapture"])
            .env(ROLE, role)
            .env("PATH", programs.0.join("bin"))
            .env("HOME", &programs.0)
            .env_remove("RUSTUP_TOOLCHAIN")
            .env_remove("RUSTUP_HOME")
            .env_remove("CARGO_HOME");
        for (name, value) in more {
            child.env(name, value);
        }
        let done = child.output().unwrap();
        let text = String::from_utf8_lossy(&done.stdout);
        let errors = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{role}\n{text}\n{errors}");
        assert!(text.contains("1 passed"), "{role}: nothing ran\n{text}");
    }

    fn program(folder: &Folder, path: &str, text: &str) {
        let path = folder.write(path, &format!("#!/bin/sh\n{text}\n"));
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn a_version_to_download_is_told_and_never_brought() {
        let Ok(role) = std::env::var(ROLE) else {
            let made = Folder::with(&[]);
            // What rustup and Go do by themselves when they start there.
            program(&made, "bin/rustup", "exit 1");
            program(
                &made,
                "bin/rustc",
                "touch \"$HOME/downloaded\"; echo 'rustc 1.85.0 (x)'",
            );
            made.write(".rustup/toolchains/1.99.0-some-computer/x", "");
            again(
                "managers::a_version_to_download_is_told_and_never_brought",
                "rust",
                &made,
                &[],
            );
            assert!(!made.0.join("downloaded").exists());
            let go = Folder::with(&[]);
            program(
                &go,
                "bin/go",
                "[ \"$GOTOOLCHAIN\" = local ] && echo 'go version go1.24.7 linux/amd64' && exit\n\
                 [ \"$GOPROXY\" = off ] || touch \"$HOME/downloaded\"\nexit 1",
            );
            again(
                "managers::a_version_to_download_is_told_and_never_brought",
                "go",
                &go,
                &[],
            );
            assert!(!go.0.join("downloaded").exists());
            return;
        };
        if role == "rust" {
            let folder = Folder::with(&[("rust-toolchain", "1.85.0\n")]);
            let (here, fit) = seen(&folder.0, Kit::Rust, &|_| panic!("asked in a shell"));
            assert_eq!((fit, here.by), (Fit::No, Some(By::Rustup)), "{here:?}");
        } else {
            let folder = Folder::with(&[("go.mod", "module a\n\ngo 1.99\n")]);
            let (here, fit) = seen(&folder.0, Kit::Go, &|_| panic!("asked in a shell"));
            assert_eq!((fit, here.by), (Fit::No, Some(By::GoItself)), "{here:?}");
            assert_eq!(here.version.as_deref(), Some("1.24.7"));
        }
    }

    #[test]
    fn the_shell_of_the_person_has_the_last_word() {
        let name = "managers::the_shell_of_the_person_has_the_last_word";
        if std::env::var(ROLE).is_err() {
            let made = Folder::with(&[]);
            program(&made, "bin/node", "echo v18.2.0");
            program(&made, "other/node", "echo v22.4.0");
            return again(name, "node", &made, &[]);
        }
        let folder = Folder::with(&[(".nvmrc", "22\n")]);
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let shell = |command: &str| {
            let path = home.join("other");
            Some(format!(
                "echo 'v2 of my profile'; PATH={}:$PATH {command}",
                path.display()
            ))
        };
        let (here, fit) = seen(&folder.0, Kit::Node, &shell);
        assert_eq!((here.version.as_deref(), fit), (Some("22.4.0"), Fit::Yes));
        // Another shell adds nothing: what was found stays.
        let (here, fit) = seen(&folder.0, Kit::Node, &|_| None);
        assert_eq!((here.version.as_deref(), fit), (Some("18.2.0"), Fit::No));
        // Nothing there at all, or no answer: only the first is an alarm.
        let need = needs(&folder.0, &folder.0, Kit::Node).remove(0);
        let absent = Here {
            absent: true,
            ..Here::default()
        };
        assert_eq!(need.fits(&absent), Fit::No);
        assert_eq!(need.fits(&Here::default()), Fit::Unknown);
    }
}

/// The lines of a task, as a project of these files has it.
fn lines(files: &[(&str, &str)], name: &str, release: bool) -> Vec<String> {
    let folder = Folder::with(files);
    let (tasks, _) = detect(&folder.0);
    let task = tasks.iter().find(|t| t.name == name).unwrap();
    let task = if release {
        task.in_release(&folder.0)
    } else {
        task.clone()
    };
    task.commands().map(str::to_owned).collect()
}

#[test]
fn a_task_is_built_as_chosen() {
    let c = "project(shop C)\nenable_testing()\n";
    let zig = "const o = b.standardOptimizeOption(.{});\nb.step(\"run\", \"\");\n";
    for (file, text, name, expected) in [
        ("Cargo.toml", "", "build", &["cargo build --release"][..]),
        (
            "Cargo.toml",
            "",
            "build --release",
            &["cargo build --release"],
        ),
        ("Cargo.toml", "", "fmt", &["cargo fmt"]),
        (
            "CMakeLists.txt",
            c,
            "test",
            &[
                "cmake -S . -B build/release -DCMAKE_BUILD_TYPE=Release",
                "cmake --build build/release --config Release",
                "ctest --test-dir build/release --output-on-failure -C Release",
            ],
        ),
        (
            "CMakeLists.txt",
            c,
            "clean",
            &["cmake --build build/release --config Release --target clean"],
        ),
        (
            "shop.csproj",
            "<OutputType>Exe</OutputType>",
            "run",
            &["dotnet run -c Release"],
        ),
        ("shop.csproj", "", "format", &["dotnet format"]),
        ("Package.swift", "", "test", &["swift test"]),
        ("Package.swift", "", "build", &["swift build -c release"]),
        (
            "build.zig",
            zig,
            "run",
            &["zig build run -Doptimize=ReleaseSafe"],
        ),
        ("build.zig", "", "build", &["zig build"]),
        ("go.mod", "module a\n", "build", &["go build ./..."]),
    ] {
        assert_eq!(
            lines(&[(file, text)], name, true),
            expected,
            "{file} {name}"
        );
    }
    assert_eq!(
        lines(&[("Cargo.toml", "")], "build", false),
        ["cargo build"]
    );
}

#[test]
fn a_chosen_task_says_it() {
    let folder = Folder::with(&[
        ("Cargo.toml", ""),
        ("package.json", "{\"scripts\": {\"build\": \"x\"}}"),
    ]);
    let (tasks, _) = detect(&folder.0);
    let title = |source: &str, name: &str| {
        let task: &Task = tasks
            .iter()
            .find(|t| t.title() == format!("{source}: {name}"))
            .unwrap();
        task.in_release(&folder.0).title()
    };
    assert_eq!(title("cargo", "build"), "cargo: build · release");
    assert_eq!(title("npm", "build"), "npm: build");
}
