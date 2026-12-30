//! One typical project for each language: what VYRON finds in it, and, with
//! the real tools (`--ignored`), that what it found works.

use std::path::{Path, PathBuf};
use vyron_core::process::which;
use vyron_filesystem::made_of::{self, Source};
use vyron_filesystem::tasks::{self, Group, Likely, Task};

/// A folder of files, gone with the test.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str, files: &[(&str, &str)]) -> Folder {
        let dir = std::env::temp_dir().join(format!("vyron-typical-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Folder(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A project as the people who use its language make it, and what VYRON does
/// for its build, its tests and its start.
struct Typical {
    name: &'static str,
    files: &'static [(&'static str, &'static str)],
    build: Option<&'static str>,
    test: Option<&'static str>,
    run: Option<&'static str>,
}

const RUST: Typical = Typical {
    name: "rust",
    files: &[
        (
            "Cargo.toml",
            "[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n",
        ),
        (
            "src/main.rs",
            "fn main() {}\n\n#[test]\nfn adds() {\n    assert_eq!(1 + 1, 2);\n}\n",
        ),
    ],
    build: Some("cargo build"),
    test: Some("cargo test"),
    run: Some("cargo run"),
};

const NODE: Typical = Typical {
    name: "node",
    files: &[
        (
            "package.json",
            r#"{"name":"shop","private":true,"scripts":{"build":"node --check index.js","test":"node --test","start":"node index.js"}}"#,
        ),
        ("index.js", "console.log('shop');\n"),
        (
            "test/cart.test.js",
            "require('node:test')('adds', () => {});\n",
        ),
    ],
    build: Some("npm run build"),
    test: Some("npm run test"),
    run: Some("npm run start"),
};

const GO: Typical = Typical {
    name: "go",
    files: &[
        ("go.mod", "module example.com/shop\n\ngo 1.21\n"),
        ("main.go", "package main\n\nfunc main() {}\n"),
        (
            "main_test.go",
            "package main\n\nimport \"testing\"\n\nfunc TestAdds(t *testing.T) {}\n",
        ),
    ],
    build: Some("go build ./..."),
    test: Some("go test ./..."),
    run: Some("go run ."),
};

const C: Typical = Typical {
    name: "c",
    files: &[
        (
            "CMakeLists.txt",
            "cmake_minimum_required(VERSION 3.20)\nproject(shop C)\nenable_testing()\n\
             add_executable(shop main.c)\nadd_test(NAME starts COMMAND shop)\n",
        ),
        ("main.c", "int main(void) { return 0; }\n"),
    ],
    build: Some("cmake -S . -B build && cmake --build build"),
    test: Some(
        "cmake -S . -B build && cmake --build build && \
         ctest --test-dir build --output-on-failure -C Debug",
    ),
    run: None,
};

/// The same, that says itself how it is built.
const C_PRESETS: Typical = Typical {
    name: "c-presets",
    files: &[
        C.files[0],
        C.files[1],
        (
            "CMakePresets.json",
            r#"{
  "version": 3,
  "configurePresets": [
    {"name": "base", "hidden": true, "binaryDir": "${sourceDir}/out/${presetName}"},
    {"name": "elsewhere", "inherits": "base", "condition": {"type": "const", "value": false}},
    {"name": "dev", "inherits": "base"}
  ],
  "buildPresets": [
    {"name": "far", "configurePreset": "elsewhere"},
    {"name": "dev", "configurePreset": "dev", "configuration": "Debug"}
  ],
  "testPresets": [{"name": "quick", "configurePreset": "dev", "configuration": "Debug"}]
}"#,
        ),
    ],
    build: Some("cmake --preset dev && cmake --build --preset dev"),
    test: Some(
        "cmake --preset dev && cmake --build --preset dev && \
         ctest --preset quick --output-on-failure",
    ),
    run: None,
};

const JAVA: &str = "public class Shop {\n    public static void main(String[] a) {}\n}\n";

const MAVEN: Typical = Typical {
    name: "maven",
    files: &[
        (
            "pom.xml",
            "<project xmlns=\"http://maven.apache.org/POM/4.0.0\">\n\
             <modelVersion>4.0.0</modelVersion>\n<groupId>example</groupId>\n\
             <artifactId>shop</artifactId>\n<version>1</version>\n<properties>\n\
             <maven.compiler.release>17</maven.compiler.release>\n\
             <project.build.sourceEncoding>UTF-8</project.build.sourceEncoding>\n\
             </properties>\n</project>\n",
        ),
        ("src/main/java/Shop.java", JAVA),
    ],
    build: Some("mvn compile"),
    test: Some("mvn test"),
    run: None,
};

const GRADLE: Typical = Typical {
    name: "gradle",
    files: &[
        ("settings.gradle.kts", "rootProject.name = \"shop\"\n"),
        (
            "build.gradle.kts",
            "plugins {\n    application\n}\napplication {\n    mainClass = \"Shop\"\n}\n",
        ),
        ("src/main/java/Shop.java", JAVA),
    ],
    build: Some("gradle assemble"),
    test: Some("gradle test"),
    run: Some("gradle run"),
};

const DOTNET: Typical = Typical {
    name: "dotnet",
    files: &[
        (
            "Shop.csproj",
            "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    \
             <OutputType>Exe</OutputType>\n    \
             <TargetFramework>net$(BundledNETCoreAppTargetFrameworkVersion)</TargetFramework>\n  \
             </PropertyGroup>\n</Project>\n",
        ),
        ("Program.cs", "System.Console.WriteLine(\"shop\");\n"),
    ],
    build: Some("dotnet build"),
    test: Some("dotnet test"),
    run: Some("dotnet run"),
};

const PHP: Typical = Typical {
    name: "php",
    files: &[
        (
            "composer.json",
            r#"{"name":"example/shop","scripts":{"test":"php -l index.php","post-install-cmd":"php -v"}}"#,
        ),
        ("index.php", "<?php echo 'shop';\n"),
    ],
    build: None,
    test: Some("composer run-script test"),
    run: None,
};

const RUBY: Typical = Typical {
    name: "ruby",
    files: &[
        (
            "Rakefile",
            "require \"rake/testtask\"\nRake::TestTask.new(:test)\n",
        ),
        (
            "test/test_cart.rb",
            "require \"minitest/autorun\"\nclass TestCart < Minitest::Test\n  \
             def test_adds = assert_equal(2, 1 + 1)\nend\n",
        ),
    ],
    build: None,
    test: Some("rake test"),
    run: None,
};

const SWIFT: Typical = Typical {
    name: "swift",
    files: &[
        (
            "Package.swift",
            "// swift-tools-version:5.9\nimport PackageDescription\n\nlet package = Package(\n    \
             name: \"Shop\",\n    targets: [\n        .executableTarget(name: \"Shop\"),\n        \
             .testTarget(name: \"ShopTests\", dependencies: [\"Shop\"]),\n    ]\n)\n",
        ),
        ("Sources/Shop/main.swift", "print(\"shop\")\n"),
        (
            "Tests/ShopTests/CartTests.swift",
            "import XCTest\n\nfinal class CartTests: XCTestCase {\n    \
             func testAdds() { XCTAssertEqual(1 + 1, 2) }\n}\n",
        ),
    ],
    build: Some("swift build"),
    test: Some("swift test"),
    run: Some("swift run"),
};

const DART: Typical = Typical {
    name: "dart",
    files: &[
        (
            "pubspec.yaml",
            "name: shop\nenvironment:\n  sdk: ^3.0.0\ndev_dependencies:\n  test: ^1.24.0\n",
        ),
        ("bin/shop.dart", "void main() {}\n"),
        (
            "test/cart_test.dart",
            "import 'package:test/test.dart';\n\nvoid main() => test('adds', () {});\n",
        ),
    ],
    build: None,
    test: Some("dart test"),
    run: Some("dart run"),
};

const FLUTTER: Typical = Typical {
    name: "flutter",
    files: &[
        (
            "pubspec.yaml",
            "name: shop\ndependencies:\n  flutter:\n    sdk: flutter\n",
        ),
        ("android/build.gradle.kts", "plugins {}\n"),
        ("test/cart_test.dart", "void main() {}\n"),
    ],
    build: None,
    test: Some("flutter test"),
    run: Some("flutter run"),
};

const ELIXIR: Typical = Typical {
    name: "elixir",
    files: &[
        (
            "mix.exs",
            "defmodule Shop.MixProject do\n  use Mix.Project\n  \
             def project, do: [app: :shop, version: \"0.1.0\"]\nend\n",
        ),
        ("lib/shop.ex", "defmodule Shop do\nend\n"),
        ("test/test_helper.exs", "ExUnit.start()\n"),
    ],
    build: Some("mix compile"),
    test: Some("mix test"),
    run: None,
};

const ZIG: Typical = Typical {
    name: "zig",
    files: &[(
        "build.zig",
        "const std = @import(\"std\");\npub fn build(b: *std.Build) void {\n    \
         _ = b.step(\"test\", \"Run the tests\");\n}\n",
    )],
    build: Some("zig build"),
    test: Some("zig build test"),
    run: None,
};

const RYTHME: Typical = Typical {
    name: "rythme",
    files: &[
        (
            "rythme.toml",
            "name = \"shop\"\nversion = \"0.1.0\"\nentry = \"src/main.ry\"\n",
        ),
        ("src/main.ry", "fn main() = print(\"shop\")\n"),
        ("tests/cart.ry", "test \"adds\" = assert_eq(1 + 1 2)\n"),
    ],
    build: Some("rythme check"),
    test: Some("rythme test"),
    run: Some("rythme run"),
};

const ALL: [&Typical; 16] = [
    &RUST, &NODE, &GO, &C, &C_PRESETS, &MAVEN, &GRADLE, &DOTNET, &PHP, &RUBY, &SWIFT, &DART,
    &FLUTTER, &ELIXIR, &ZIG, &RYTHME,
];

/// What runs for a group, or nothing.
fn line(tasks: &[Task], group: Group) -> Option<String> {
    tasks::default_for(tasks, group).map(Task::line)
}

#[test]
fn each_language_builds_tests_and_starts_its_project() {
    for typical in ALL {
        let Typical { name, files, .. } = typical;
        // Alone, then inside a folder that has nothing else.
        let alone = Folder::new(name, files);
        let (found, problem) = tasks::detect(&alone.0);
        assert_eq!(problem, None, "{name}");
        for (group, wanted) in [
            (Group::Build, typical.build),
            (Group::Test, typical.test),
            (Group::Run, typical.run),
        ] {
            assert_eq!(line(&found, group).as_deref(), wanted, "{name}, {group:?}");
        }

        let moved: Vec<(String, &str)> = files
            .iter()
            .map(|(path, text)| (format!("services/shop/{path}"), *text))
            .collect();
        let moved: Vec<(&str, &str)> = moved.iter().map(|(p, t)| (p.as_str(), *t)).collect();
        let inside = Folder::new(&format!("in-{name}"), &moved);
        let (found, _) = tasks::detect(&inside.0);
        assert!(line(&found, Group::Test).is_none(), "{name}");
        for (group, wanted) in [(Group::Build, typical.build), (Group::Test, typical.test)] {
            let near = match tasks::default_near(&found, group, None) {
                Likely::One(task) => Some(task),
                Likely::None => None,
                Likely::Several => panic!("{name}: one project only"),
            };
            let said = near.map(Task::line);
            let wanted = wanted.map(|w| format!("cd services/shop && {w}"));
            assert_eq!(said, wanted, "{name}, {group:?}");
            assert!(near.is_none_or(|t| t.title().ends_with(" (services/shop)")));
        }
    }
}

/// The folders of the projects found, with the tools of each.
fn found(root: &Path) -> Vec<(String, Vec<Source>)> {
    let shown = |part: made_of::Part| {
        let folder = part.folder.to_string_lossy().replace('\\', "/");
        let tools = part.tools.into_iter().filter(|t| *t != Source::Shell);
        (folder, tools.collect())
    };
    made_of::parts(root).into_iter().map(shown).collect()
}

#[test]
fn what_the_whole_project_already_does_is_not_said_twice() {
    let folder = Folder::new(
        "whole",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/*\"]\nexclude = [\n  \"tools\",\n]\n",
            ),
            ("crates/a/Cargo.toml", "[package]\nname = \"a\"\n"),
            ("tools/gen/Cargo.toml", "[package]\nname = \"gen\"\n"),
            ("site/package.json", "{\"scripts\":{\"dev\":\"x\"}}"),
            (
                "api/pom.xml",
                "<project><modules><module>core</module></modules></project>",
            ),
            ("api/core/pom.xml", "<project/>"),
            ("app/settings.gradle", ""),
            ("app/app/build.gradle", ""),
            ("native/CMakeLists.txt", ""),
            ("native/lib/CMakeLists.txt", ""),
            ("net/Shop.sln", ""),
            ("net/Shop/Shop.csproj", ""),
            // Neither what tools bring, nor the false projects of the tests,
            // nor another repository.
            ("site/node_modules/x/package.json", "{}"),
            ("crates/a/tests/fixtures/one/package.json", "{}"),
            ("other/.git/HEAD", ""),
            ("other/go.mod", "module o\n"),
            ("module/.git", "gitdir: ../.git/modules/module\n"),
            ("module/go.mod", "module m\n"),
            // Too deep.
            ("a/b/c/d/e/go.mod", "module deep\n"),
            ("a/b/c/d/go.mod", "module d\n"),
        ],
    );
    let npm = Source::Npm(made_of::Manager::Npm);
    let wanted = [
        ("", vec![Source::Cargo]),
        ("api", vec![Source::Maven]),
        ("app", vec![Source::Gradle]),
        ("native", vec![Source::CMake]),
        ("net", vec![Source::DotNet]),
        ("site", vec![npm]),
        ("tools/gen", vec![Source::Cargo]),
        ("a/b/c/d", vec![Source::Go]),
    ];
    let wanted = wanted.map(|(folder, tools)| (folder.to_owned(), tools));
    assert_eq!(found(&folder.0), wanted);
}

#[test]
fn the_packages_of_a_workspace_share_their_manager() {
    let folder = Folder::new(
        "manager",
        &[
            ("package.json", "{\"private\":true}"),
            ("pnpm-lock.yaml", ""),
            ("apps/web/package.json", "{\"scripts\":{\"dev\":\"vite\"}}"),
        ],
    );
    let (tasks, _) = tasks::detect(&folder.0);
    assert_eq!(tasks[0].title(), "pnpm: dev (apps/web)");
    assert_eq!(tasks[0].command, "pnpm run dev");
    assert_eq!(tasks[0].folder, Path::new("apps/web"));
}

#[test]
fn the_file_being_written_says_which_project_is_meant() {
    let folder = Folder::new(
        "near",
        &[
            ("api/go.mod", "module a\n"),
            ("tool/go.mod", "module t\n"),
            ("notes.md", ""),
        ],
    );
    let (tasks, _) = tasks::detect(&folder.0);
    let near =
        |file: Option<&str>| match tasks::default_near(&tasks, Group::Test, file.map(Path::new)) {
            Likely::One(task) => task.title(),
            other => format!("{other:?}"),
        };
    assert_eq!(near(Some("tool/cart/cart.go")), "go: test (tool)");
    assert_eq!(near(Some("notes.md")), "Several");
    assert_eq!(near(None), "Several");
    assert_eq!(tasks::default_near(&tasks, Group::Run, None), Likely::None);

    // The open project goes first, even from a file of one inside.
    std::fs::write(folder.0.join("justfile"), "test:\n\techo all\n").unwrap();
    let (tasks, _) = tasks::detect(&folder.0);
    let one = tasks::default_near(&tasks, Group::Test, Some(Path::new("api/main.go")));
    assert!(matches!(one, Likely::One(task) if task.title() == "just: test"));
}

#[cfg(unix)]
#[test]
fn a_project_is_built_with_the_tool_it_brings() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new(
        "wrapper",
        &[("pom.xml", "<project/>"), ("mvnw", "#!/bin/sh\n")],
    );
    let build = || line(&tasks::detect(&folder.0).0, Group::Build);
    assert_eq!(build().as_deref(), Some("sh ./mvnw compile"));
    let own = folder.0.join("mvnw");
    std::fs::set_permissions(own, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(build().as_deref(), Some("./mvnw compile"));
}

/// With the real tools: those that are not on this computer are named, and in
/// the CI (`VYRON_TEST_TOOLS=required`) most of them must be there.
#[test]
#[ignore = "needs the tools of each language"]
fn what_is_found_works_with_the_real_tools() {
    let mut tried = Vec::new();
    let mut missing = Vec::new();
    for typical in ALL {
        let name = typical.name;
        let folder = Folder::new(&format!("real-{name}"), typical.files);
        let (found, _) = tasks::detect(&folder.0);
        for group in [Group::Build, Group::Test] {
            let Some(task) = tasks::default_for(&found, group) else {
                continue;
            };
            let program = task.command.split(' ').next().unwrap();
            if which(program).is_none() {
                missing.push(name);
                break;
            }
            let (shell, option) = if cfg!(windows) {
                ("cmd", "/C")
            } else {
                ("sh", "-c")
            };
            let mut command = std::process::Command::new(shell);
            command.args([option, &task.line()]).current_dir(&folder.0);
            let out = command.stdin(std::process::Stdio::null()).output().unwrap();
            assert!(
                out.status.success(),
                "{name}: {}\n{}{}",
                task.line(),
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            tried.push(format!("{name}: {}", task.line()));
        }
    }
    println!(
        "tried:\n{}\nnot on this computer: {missing:?}",
        tried.join("\n")
    );
    if std::env::var_os("VYRON_TEST_TOOLS").is_some() {
        assert!(tried.len() >= 12, "{missing:?}");
    }
}
