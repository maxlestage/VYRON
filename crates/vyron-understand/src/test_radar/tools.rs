//! How a project whose tests are not told by the lines of its tool alone runs
//! them: the command that has it write a report.

use super::reports::HERE;
use std::path::Path;
use vyron_filesystem::made_of::Source;
use vyron_filesystem::tasks::{self, Group};

/// Whether a folder has a file for which `is` answers yes, `deep` folders
/// down; what is downloaded or built there is not looked at.
fn has(folder: &Path, deep: usize, is: &dyn Fn(&str) -> bool) -> bool {
    let mut left = 4_000;
    let mut folders = std::collections::VecDeque::from([(folder.to_path_buf(), deep)]);
    while let Some((folder, deep)) = folders.pop_front() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            if left == 0 {
                return false;
            }
            left -= 1;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                let own = !name.starts_with('.')
                    && !matches!(
                        &*name,
                        "node_modules" | "vendor" | "build" | "target" | "bin" | "obj"
                    );
                if own && deep > 0 {
                    folders.push_back((entry.path(), deep - 1));
                }
            } else if is(&name) {
                return true;
            }
        }
    }
    false
}

/// The command of the tests of `tool` in `folder`, when it has some: that of
/// the tasks of the project, asked for a report when it does not name every
/// test in what it writes.
pub(super) fn command(tool: Source, folder: &Path) -> Option<String> {
    let there = |name: &str| folder.join(name).exists();
    if let Source::Npm(_) = tool {
        let package = std::fs::read_to_string(folder.join("package.json")).ok()?;
        return node(&package);
    }
    let tested = match tool {
        Source::Maven | Source::Gradle => has(folder, 9, &|name| is_java_test(name)),
        Source::DotNet => is_tested_dotnet(folder),
        Source::Swift => there("Tests"),
        Source::Dart => there("test"),
        Source::Mix => there("test") || there("apps"),
        Source::CMake | Source::Composer | Source::Ruby | Source::Zig => true,
        _ => false,
    };
    if !tested {
        return None;
    }
    // Not a script of the project named `test`: what it runs is not known.
    let own = |line: &str| !line.starts_with("composer ");
    let tasks = tasks::of_tool(folder, tool).into_iter();
    let line = tasks
        .filter(|t| t.group == Group::Test)
        .map(|t| t.line())
        .find(|l| own(l));
    let line = line.or_else(|| php(folder).filter(|_| tool == Source::Composer))?;
    let report = |name: &str, option: &str| format!("{line} {option}{HERE}/{name}");
    Some(match tool {
        Source::CMake => report("ctest.xml", "--output-junit "),
        // One module that fails does not keep the others from their tests.
        Source::Maven => format!("{line} -fae"),
        // It says nothing again of the tests of code that did not change.
        Source::Gradle => {
            let gradle = line.strip_suffix(" test")?;
            format!("{gradle} cleanTest test --continue")
        }
        Source::DotNet => format!("{line} --logger trx --results-directory {HERE}"),
        Source::Composer => report("phpunit.xml", "--log-junit "),
        Source::Ruby if line.ends_with("rspec") => {
            report("rspec.json", "--format progress --format json --out ")
        }
        Source::Ruby if line.ends_with("rake test") => format!("{line} TESTOPTS=-v"),
        Source::Ruby => format!("{line} -v"),
        Source::Swift => report("swift.xml", "--xunit-output "),
        Source::Dart => report("dart.json", "--file-reporter=json:"),
        Source::Mix => format!("{line} --trace"),
        _ => format!("{line} --summary all"),
    })
}

/// The tests of a project in PHP whose `composer.json` has a script of its own
/// for them.
fn php(folder: &Path) -> Option<String> {
    let there = |name: &str| folder.join(name).is_file();
    Some(match () {
        () if there("artisan") => "php artisan test".to_owned(),
        () if there("vendor/bin/pest") => "php vendor/bin/pest".to_owned(),
        () if there("phpunit.xml") || there("phpunit.xml.dist") => {
            "php vendor/bin/phpunit".to_owned()
        }
        () => return None,
    })
}

/// `CartTest.java`, `CartTests.kt`, `CartSpec.groovy`.
fn is_java_test(name: &str) -> bool {
    let named = name.rsplit_once('.').unwrap_or_default();
    matches!(named.1, "java" | "kt" | "groovy" | "scala")
        && ["Test", "Tests", "Spec", "IT"]
            .iter()
            .any(|end| named.0.ends_with(end))
}

/// Whether a project of .NET has one of tests: it names what runs them.
fn is_tested_dotnet(folder: &Path) -> bool {
    let found = std::cell::Cell::new(false);
    let look = |place: &Path| {
        for entry in std::fs::read_dir(place)
            .into_iter()
            .flatten()
            .flatten()
            .take(500)
        {
            let path = entry.path();
            let kind = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default();
            if matches!(kind, "csproj" | "fsproj" | "vbproj") {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                if text.contains("Microsoft.NET.Test.Sdk") || text.contains("MSTest.Sdk") {
                    found.set(true);
                }
            }
        }
    };
    look(folder);
    // `tests/Shop.Tests/Shop.Tests.csproj`, at most.
    let inside = |place: &Path| -> Vec<std::path::PathBuf> {
        let entries = std::fs::read_dir(place)
            .into_iter()
            .flatten()
            .flatten()
            .take(200);
        entries.map(|e| e.path()).filter(|p| p.is_dir()).collect()
    };
    for first in inside(folder) {
        if found.get() {
            break;
        }
        look(&first);
        inside(&first).iter().for_each(|second| look(second));
    }
    found.get()
}

/// The command of the tests that drive a browser, beside those of the code.
pub(super) fn of_pages(folder: &Path) -> Option<String> {
    let package = std::fs::read_to_string(folder.join("package.json")).ok()?;
    let package: serde_json::Value = serde_json::from_str(&package).ok()?;
    // Its other package only drives a browser.
    let needs = package["devDependencies"].get("@playwright/test");
    needs.or(package["dependencies"].get("@playwright/test"))?;
    Some("npx playwright test --reporter=list,junit".to_owned())
}

/// The tests of JavaScript that neither Jest nor Vitest runs.
fn node(package: &str) -> Option<String> {
    let package: serde_json::Value = serde_json::from_str(package).ok()?;
    let needs = |name: &str| {
        ["dependencies", "devDependencies"]
            .iter()
            .any(|kind| package[kind].get(name).is_some())
    };
    let script = package["scripts"]["test"].as_str().unwrap_or_default();
    if needs("mocha") {
        return Some(
            "npx mocha --reporter xunit --reporter-option output={reports}/mocha.xml".to_owned(),
        );
    }
    let words: Vec<&str> = script.split_whitespace().collect();
    if words.starts_with(&["bun", "test"]) {
        return Some("bun test --reporter=junit --reporter-outfile={reports}/bun.xml".to_owned());
    }
    // What the project gives to Node stays: its files, what it loads before.
    let plain = !script.contains(['&', '|', ';', '>', '<', '$']);
    if words.first() == Some(&"node") && words.contains(&"--test") && plain {
        let report = "--test --test-reporter=junit --test-reporter-destination={reports}/node.xml";
        let own = |word: &&&str| !word.starts_with("--test-reporter");
        let kept: Vec<&str> = words.iter().filter(own).copied().collect();
        return Some(kept.join(" ").replacen("--test", report, 1));
    }
    None
}
