//! The tasks of the projects in C and C++, Java, Kotlin, C#, PHP, Ruby,
//! Swift, Dart, Elixir and Zig, as those who write them usually run them.

use super::{Group, MAX_PER_FILE, Task, group_of, quote};
use crate::made_of::{Source, manifest};
use std::path::Path;
use vyron_core::process::is_for_windows;

/// The text of the file that says a folder is made with this tool.
fn text_of(folder: &Path, source: Source) -> String {
    manifest(folder, source)
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default()
}

/// Tasks of one tool, each with its group, its name and its command.
fn all(source: Source, tasks: &[(Group, &str, &str)]) -> Vec<Task> {
    let task = |(group, name, command): &(Group, &str, &str)| {
        Task::new(source, *group, name, (*command).to_owned())
    };
    tasks.iter().map(task).collect()
}

/// CMake is told first where to build: `build`, which it makes. Told again,
/// it only reads what changed. A project that has presets says it better.
pub(super) fn cmake(folder: &Path) -> Vec<Task> {
    let presets = super::presets::tasks(folder);
    if presets.iter().any(|task| task.group == Group::Build) {
        return presets;
    }
    const SET: &str = "cmake -S . -B build";
    const BUILD: &str = "cmake --build build";
    let c = |group, name: &str, first: &[&str], command: &str| {
        let task = Task::new(Source::CMake, group, name, command.to_owned());
        task.after(first)
    };
    let text = text_of(folder, Source::CMake).to_lowercase();
    let mut tasks = vec![c(Group::Build, "build", &[SET], BUILD)];
    if text.contains("enable_testing") || text.contains("include(ctest)") {
        // The tools of Windows and of macOS that build several sorts at once
        // are asked for the one just built; the others do not mind.
        let test = "ctest --test-dir build --output-on-failure -C Debug";
        tasks.push(c(Group::Test, "test", &[SET, BUILD], test));
    }
    tasks.push(c(Group::Other, "configure", &[], SET));
    tasks.push(c(
        Group::Other,
        "clean",
        &[],
        "cmake --build build --target clean",
    ));
    tasks
}

/// What starts a tool that a project brings with it (`mvnw`, `gradlew`), or
/// the one of the computer.
fn brought(folder: &Path, own: &str, on_windows: &str, usual: &str) -> String {
    if is_for_windows() {
        let there = folder.join(on_windows).is_file();
        return if there {
            format!(".\\{on_windows}")
        } else {
            usual.to_owned()
        };
    }
    let path = folder.join(own);
    if !path.is_file() {
        usual.to_owned()
    } else if can_start(&path) {
        format!("./{own}")
    } else {
        // Committed from Windows, or taken out of an archive.
        format!("sh ./{own}")
    }
}

#[cfg(unix)]
fn can_start(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn can_start(_path: &Path) -> bool {
    true
}

pub(super) fn maven(folder: &Path) -> Vec<Task> {
    let mvn = brought(folder, "mvnw", "mvnw.cmd", "mvn");
    let m = |group, name: &str| Task::new(Source::Maven, group, name, format!("{mvn} {name}"));
    let mut tasks = vec![
        m(Group::Build, "compile"),
        m(Group::Test, "test"),
        m(Group::Other, "package"),
        m(Group::Other, "clean"),
    ];
    let text = text_of(folder, Source::Maven);
    for (plugin, goal) in [
        ("spring-boot-maven-plugin", "spring-boot:run"),
        ("quarkus-maven-plugin", "quarkus:dev"),
        ("javafx-maven-plugin", "javafx:run"),
        ("exec-maven-plugin", "exec:java"),
    ] {
        if text.contains(plugin) {
            tasks.push(m(Group::Run, goal));
        }
    }
    tasks
}

pub(super) fn gradle(folder: &Path) -> Vec<Task> {
    let own = brought(folder, "gradlew", "gradlew.bat", "gradle");
    let g = |group, name: &str| Task::new(Source::Gradle, group, name, format!("{own} {name}"));
    // `build` tests too: the way to build only is `assemble`.
    let mut tasks = vec![
        g(Group::Build, "assemble"),
        g(Group::Test, "test"),
        g(Group::Other, "build"),
        g(Group::Other, "clean"),
    ];
    // The application is often in a folder of the build: `app`.
    let mut text = String::new();
    for place in [folder.to_path_buf(), folder.join("app")] {
        for name in ["build.gradle", "build.gradle.kts"] {
            text += &std::fs::read_to_string(place.join(name)).unwrap_or_default();
        }
    }
    let plugin = |names: &[&str]| names.iter().any(|name| text.contains(name));
    if plugin(&["org.springframework.boot"]) {
        tasks.push(g(Group::Run, "bootRun"));
    } else if plugin(&["com.android.application"]) {
        tasks.push(g(Group::Run, "installDebug"));
    } else if plugin(&["'application'", "\"application\"", " application\n"]) {
        tasks.push(g(Group::Run, "run"));
    }
    tasks
}

pub(super) fn dotnet(folder: &Path) -> Vec<Task> {
    let mut tasks = all(
        Source::DotNet,
        &[
            (Group::Build, "build", "dotnet build"),
            (Group::Test, "test", "dotnet test"),
        ],
    );
    // `dotnet run` needs a program in this very folder.
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let projects = entries.map(|e| e.path()).filter(|p| {
        p.extension()
            .is_some_and(|x| x.to_string_lossy().ends_with("proj"))
    });
    let texts: Vec<String> = projects
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .collect();
    let program = |text: &String| {
        [
            "<OutputType>Exe",
            "<OutputType>WinExe",
            "Sdk.Web",
            "Sdk.Worker",
        ]
        .iter()
        .any(|word| text.contains(word))
    };
    if texts.iter().any(program) {
        let more = [
            (Group::Run, "run", "dotnet run"),
            (Group::Run, "watch", "dotnet watch"),
        ];
        tasks.extend(all(Source::DotNet, &more));
    }
    tasks.extend(all(
        Source::DotNet,
        &[
            (Group::Other, "format", "dotnet format"),
            (Group::Other, "clean", "dotnet clean"),
        ],
    ));
    tasks
}

/// The scripts of `composer.json`, then what a project in PHP has without
/// writing them.
pub(super) fn composer(folder: &Path) -> Vec<Task> {
    let file: serde_json::Value =
        serde_json::from_str(&text_of(folder, Source::Composer)).unwrap_or_default();
    // Those named after a moment (`post-install-cmd`) start by themselves.
    let moment = |name: &str| name.starts_with("pre-") || name.starts_with("post-");
    let scripts = file["scripts"].as_object().into_iter().flatten();
    let mut tasks: Vec<Task> = scripts
        .map(|(name, _)| name)
        .filter(|name| !moment(name))
        .take(MAX_PER_FILE)
        .map(|name| {
            let command = format!("composer run-script {}", quote(name));
            Task::new(Source::Composer, group_of(name), name, command)
        })
        .collect();
    let has = |name: &str| folder.join(name).is_file();
    let artisan = has("artisan");
    let more = [
        (Group::Test, "test", "php artisan test", artisan),
        (
            Group::Test,
            "test",
            "php vendor/bin/phpunit",
            has("phpunit.xml") || has("phpunit.xml.dist"),
        ),
        (Group::Run, "serve", "php artisan serve", artisan),
        (Group::Other, "install", "composer install", true),
    ];
    for (group, name, command, there) in more {
        if there && !tasks.iter().any(|t| t.name == name) {
            tasks.push(Task::new(Source::Composer, group, name, command.to_owned()));
        }
    }
    tasks
}

pub(super) fn ruby(folder: &Path) -> Vec<Task> {
    let has = |name: &str| folder.join(name).exists();
    let gems = has("Gemfile");
    let through = if gems { "bundle exec " } else { "" };
    let mut tasks = Vec::new();
    let mut add = |group, name: &str, command: String| {
        tasks.push(Task::new(Source::Ruby, group, name, command));
    };
    let rails = has("bin/rails");
    if has("spec") {
        add(Group::Test, "test", format!("{through}rspec"));
    } else if rails {
        add(Group::Test, "test", format!("{through}rails test"));
    } else if has("Rakefile") && has("test") {
        add(Group::Test, "test", format!("{through}rake test"));
    }
    if rails {
        add(Group::Run, "server", format!("{through}rails server"));
    } else if has("config.ru") {
        add(Group::Run, "server", format!("{through}rackup"));
    }
    if has(".rubocop.yml") {
        add(Group::Other, "lint", format!("{through}rubocop"));
    }
    if gems {
        add(Group::Other, "install", "bundle install".to_owned());
    }
    tasks
}

pub(super) fn swift(folder: &Path) -> Vec<Task> {
    let mut tasks = all(
        Source::Swift,
        &[
            (Group::Build, "build", "swift build"),
            (Group::Test, "test", "swift test"),
        ],
    );
    if text_of(folder, Source::Swift).contains(".executableTarget") {
        tasks.extend(all(Source::Swift, &[(Group::Run, "run", "swift run")]));
    }
    tasks
}

/// Dart, or Flutter when the file asks for it.
pub(super) fn dart(folder: &Path) -> Vec<Task> {
    let text = text_of(folder, Source::Dart);
    if text.lines().any(|l| l.trim() == "sdk: flutter") {
        return all(
            Source::Dart,
            &[
                (Group::Test, "test", "flutter test"),
                (Group::Run, "run", "flutter run"),
                (Group::Other, "analyze", "flutter analyze"),
                (Group::Other, "install", "flutter pub get"),
            ],
        );
    }
    let mut tasks = Vec::new();
    if folder.join("test").is_dir() {
        tasks.extend(all(Source::Dart, &[(Group::Test, "test", "dart test")]));
    }
    if folder.join("bin").is_dir() {
        tasks.extend(all(Source::Dart, &[(Group::Run, "run", "dart run")]));
    }
    tasks.extend(all(
        Source::Dart,
        &[
            (Group::Other, "analyze", "dart analyze"),
            (Group::Other, "install", "dart pub get"),
        ],
    ));
    tasks
}

pub(super) fn mix(folder: &Path) -> Vec<Task> {
    let mut tasks = all(
        Source::Mix,
        &[
            (Group::Build, "compile", "mix compile"),
            (Group::Test, "test", "mix test"),
        ],
    );
    if text_of(folder, Source::Mix).contains(":phoenix,") {
        let server = [(Group::Run, "server", "mix phx.server")];
        tasks.extend(all(Source::Mix, &server));
    }
    tasks.extend(all(
        Source::Mix,
        &[
            (Group::Other, "format", "mix format"),
            (Group::Other, "install", "mix deps.get"),
        ],
    ));
    tasks
}

/// The steps that `build.zig` itself says: `test` and `run` are written there.
pub(super) fn zig(folder: &Path) -> Vec<Task> {
    let mut tasks = all(Source::Zig, &[(Group::Build, "build", "zig build")]);
    let text = text_of(folder, Source::Zig);
    for (group, name, command) in [
        (Group::Test, "test", "zig build test"),
        (Group::Run, "run", "zig build run"),
    ] {
        if text.contains(&format!("step(\"{name}\"")) {
            tasks.push(Task::new(Source::Zig, group, name, command.to_owned()));
        }
    }
    tasks
}
