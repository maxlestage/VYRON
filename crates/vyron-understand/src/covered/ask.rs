//! What each tool of tests is asked, so that it also says which lines ran.

use crate::test_radar::{again::tool, folder_of, reports::HERE};
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;
use vyron_core::process::{is_for_elsewhere, is_for_windows};

/// Why nothing tells which lines ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lack {
    /// The tool of the tests cannot say it, or VYRON does not know how to ask.
    Never,
    /// It needs something that is not there.
    Needs {
        /// Its name.
        name: &'static str,
        /// The commands that install it, when VYRON knows them.
        get: Vec<String>,
    },
    /// It ran, and nothing it wrote tells a line of the project.
    Nothing,
}

/// What is run in place of the command of the tests.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Plan {
    /// The command, with [`HERE`] for the folder of the reports.
    pub command: String,
    /// What makes the report of what it wrote, once it ended.
    pub then: Option<String>,
    /// Whether it leaves some of the tests out.
    pub some: bool,
    /// Variables it is given; [`HERE`] is that folder.
    pub env: Vec<(&'static str, String)>,
    /// A folder where it leaves its reports, from where it runs.
    pub left: Option<&'static str>,
    /// Files it needs in the folder of the reports.
    pub files: Vec<(&'static str, &'static str)>,
    /// What it cannot do without.
    pub needs: Option<Needs>,
}

/// Something a tool needs, that a computer may not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Needs {
    name: &'static str,
    /// The words that say it is not there: the tests did not run then.
    words: &'static [&'static str],
    get: Vec<String>,
}

impl Needs {
    /// Whether these words of the tool say that it is not there.
    pub fn said_by(&self, text: &str) -> bool {
        self.words.iter().any(|words| text.contains(words))
    }

    /// What to say of it.
    pub fn lack(&self) -> Lack {
        Lack::Needs {
            name: self.name,
            get: self.get.clone(),
        }
    }
}

type Ask = fn(&Asked) -> Option<Plan>;

/// A command of tests.
struct Asked<'a> {
    /// The command itself, without the folder it goes to.
    last: &'a str,
    /// That folder.
    folder: &'a Path,
    /// Where the words that name the tool end.
    own: usize,
}

static TOOLS: LazyLock<Vec<(Regex, Ask)>> = LazyLock::new(|| {
    vec![
        (tool(r"cargo(?:\.exe)?(?: \+\S+)? (?:test|t)"), cargo),
        (tool(r"(?:pytest|py\.test)(?:\.exe)?"), pytest),
        (tool(r"\S+ (?:.*)?-m unittest"), unittest),
        (tool(r"go(?:\.exe)? test"), go),
        (tool(r"vitest"), vitest),
        (tool(r"jest"), jest),
        (tool(r"mocha"), mocha),
        (tool(r"node(?:\.exe)? (?:.* )?--test"), node),
        (tool(r"bun(?:\.exe)? test"), bun),
        (tool(r"mvnw?(?:\.cmd)?(?: .*)? test"), maven),
        (tool(r"gradlew?(?:\.bat)?(?: .*)? test"), gradle),
        (tool(r"dotnet(?:\.exe)? test"), dotnet),
        (tool(r"(?:phpunit|pest|artisan test)"), php),
        (tool(r"rspec"), ruby),
        (tool(r"rake (?:test|TEST)\S*"), ruby),
        (tool(r"rails test"), ruby),
        (tool(r"swift(?:\.exe)? test"), swift),
        (tool(r"(?:dart|flutter)(?:\.bat)? test"), dart),
    ]
});

static CTEST: LazyLock<Regex> = LazyLock::new(|| tool(r"ctest(?:\.exe)?"));

/// Where CMake builds what counts its lines, beside what the person builds.
const COUNTED: &str = "build/covered";

/// The tests of CMake, as VYRON itself runs them: their program is built
/// aside so that GCC counts the lines that run, and gcov tells them. A
/// project built in another way says itself where, and is not guessed.
fn ctest(before: &str, last: &str) -> Option<Plan> {
    if is_for_windows() || (cfg!(target_os = "macos") && !is_for_elsewhere()) {
        // Neither has the gcov of GCC, whatever the name says.
        return None;
    }
    let (set, build, tests) = ("-B build ", "--build build ", "--test-dir build ");
    if ![(before, set), (before, build), (last, tests)]
        .iter()
        .all(|(text, one)| text.contains(one))
    {
        return None;
    }
    let flags = "-DCMAKE_BUILD_TYPE=Debug -DCMAKE_C_FLAGS=--coverage -DCMAKE_CXX_FLAGS=--coverage";
    let before = before
        .replace(set, &format!("-B {COUNTED} {flags} "))
        .replace(build, &format!("--build {COUNTED} "));
    let last = last.replace(tests, &format!("--test-dir {COUNTED} "));
    let folder = before.find("cmake ").map_or("", |at| &before[..at]);
    // What a run before counted says nothing of this one.
    let left = format!("find {COUNTED} -name '*.gcda'");
    Some(Plan {
        command: format!("{before}{left} -delete && {last}"),
        then: Some(format!(
            "{folder}{left} -exec gcov --json-format --stdout {{}} + > {HERE}/gcov.json"
        )),
        needs: Some(Needs {
            name: "GCC (gcov)",
            words: &["unrecognized command-line option '--coverage'"],
            get: Vec::new(),
        }),
        ..Plan::default()
    })
}

/// Whether VYRON knows how to ask this command which lines its tests run.
pub fn measures(command: &str, root: &Path) -> bool {
    plan(command, root).is_some()
}

/// What to run so that the tests of this command also tell the lines they run
/// through. None when nobody knows how.
pub(crate) fn plan(command: &str, root: &Path) -> Option<Plan> {
    let command = command.trim();
    let (before, last) = match command.rfind(" && ") {
        Some(at) => command.split_at(at + 4),
        None => ("", command),
    };
    if last.contains([';', '|', '&', '<', '>', '`', '\n']) || last.contains("$(") {
        return None;
    }
    if CTEST.is_match(last) {
        return ctest(before, last);
    }
    let found = |(tool, ask): &(Regex, Ask)| Some((tool.find(last)?.end(), *ask));
    let (own, ask) = TOOLS.iter().find_map(found)?;
    let asked = Asked {
        last,
        folder: &folder_of(command, root),
        own,
    };
    let mut plan = ask(&asked)?;
    plan.command.insert_str(0, before);
    let get = plan.needs.iter_mut().flat_map(|needs| &mut needs.get);
    for other in plan.then.iter_mut().chain(get) {
        other.insert_str(0, before);
    }
    Some(plan)
}

impl Asked<'_> {
    /// The command, with these words after those that name the tool: before
    /// what is said to the tests themselves, after ` -- `.
    fn with(&self, words: &str) -> Plan {
        let (tool, rest) = self.last.split_at(self.own);
        let command = format!("{} {words} {}", tool.trim_end(), rest.trim_start());
        Plan {
            command: command.trim_end().to_owned(),
            ..Plan::default()
        }
    }

    fn text(&self, name: &str) -> String {
        std::fs::read_to_string(self.folder.join(name)).unwrap_or_default()
    }

    /// What adds a package of JavaScript, with the tool of the project.
    fn add(&self, package: &str) -> String {
        let has = |file: &str| self.folder.join(file).is_file();
        let add = if has("pnpm-lock.yaml") {
            "pnpm add --save-dev"
        } else if has("yarn.lock") {
            "yarn add --dev"
        } else if has("bun.lock") || has("bun.lockb") {
            "bun add --dev"
        } else {
            "npm install --save-dev"
        };
        format!("{add} {package}")
    }

    /// Whether the package of JavaScript names this one.
    fn has_package(&self, name: &str) -> bool {
        self.text("package.json").contains(&format!("\"{name}\""))
    }
}

fn cargo(a: &Asked) -> Option<Plan> {
    let (tool, rest) = a.last.split_at(a.own);
    let tool = tool.trim_end();
    let tool = tool.strip_suffix(" test").or(tool.strip_suffix(" t"))?;
    // One that fails does not keep the report from being written; the two
    // words are not taken together.
    let rest = rest.replacen("--no-fail-fast", "", 1);
    let words = format!("--ignore-run-fail --lcov --output-path {HERE}/rust.info");
    let command = format!("{tool} llvm-cov test {words} {}", rest.trim_start());
    Some(Plan {
        // The examples of the comments are left out by it.
        some: true,
        command: command.trim_end().to_owned(),
        // It would install a part of Rust without a question.
        env: vec![("CARGO_LLVM_COV_SETUP", "no".into())],
        needs: Some(Needs {
            name: "cargo-llvm-cov",
            words: &["no such command: `llvm-cov`", "failed to find llvm-tools"],
            get: vec![
                "rustup component add llvm-tools-preview".into(),
                "cargo install cargo-llvm-cov --locked".into(),
            ],
        }),
        ..Plan::default()
    })
}

fn pytest(a: &Asked) -> Option<Plan> {
    Some(Plan {
        env: vec![("COVERAGE_FILE", format!("{HERE}/python"))],
        needs: Some(Needs {
            name: "pytest-cov",
            words: &["unrecognized arguments: --cov"],
            get: match a.last.split_once("-m pytest") {
                Some((python, _)) => vec![format!("{python}-m pip install pytest-cov")],
                None => vec!["pip install pytest-cov".into()],
            },
        }),
        ..a.with(&format!("--cov --cov-report=lcov:{HERE}/python.info"))
    })
}

fn unittest(a: &Asked) -> Option<Plan> {
    let (python, rest) = a.last.split_at(a.last.find("-m unittest")?);
    Some(Plan {
        command: format!("{python}-m coverage run {rest}"),
        then: Some(format!("{python}-m coverage lcov -o {HERE}/python.info")),
        env: vec![("COVERAGE_FILE", format!("{HERE}/python"))],
        needs: Some(Needs {
            name: "coverage",
            words: &["No module named coverage"],
            get: vec![format!("{python}-m pip install coverage")],
        }),
        ..Plan::default()
    })
}

fn go(a: &Asked) -> Option<Plan> {
    Some(a.with(&format!("-coverpkg=./... -coverprofile={HERE}/go.cov")))
}

fn vitest(a: &Asked) -> Option<Plan> {
    // `vitest run`: what is asked comes at the end.
    let words = format!(
        "--coverage.enabled --coverage.reporter=lcovonly --coverage.reportOnFailure \
         --coverage.reportsDirectory={HERE}/js"
    );
    Some(Plan {
        command: format!("{} {words}", a.last),
        needs: Some(Needs {
            name: "@vitest/coverage-v8",
            words: &["MISSING DEPENDENCY", "@vitest/coverage-"],
            get: vec![a.add("@vitest/coverage-v8")],
        }),
        ..Plan::default()
    })
}

fn jest(a: &Asked) -> Option<Plan> {
    Some(a.with(&format!(
        "--coverage --coverageReporters=lcovonly --coverageDirectory={HERE}/js"
    )))
}

/// Mocha measures nothing itself: what the project has for it does.
fn mocha(a: &Asked) -> Option<Plan> {
    let tool = ["c8", "nyc"].into_iter().find(|name| a.has_package(name));
    let Some(tool) = tool else {
        return Some(Plan {
            needs: Some(Needs {
                name: "c8",
                words: &[],
                get: vec![a.add("c8")],
            }),
            ..Plan::default()
        });
    };
    let rest = a.last.strip_prefix("npx ").unwrap_or(a.last);
    let folder = if tool == "c8" {
        "--reports-dir"
    } else {
        "--report-dir"
    };
    Some(Plan {
        command: format!("npx {tool} --reporter=lcovonly {folder}={HERE}/js {rest}"),
        ..Plan::default()
    })
}

fn node(a: &Asked) -> Option<Plan> {
    let words = format!(
        "--experimental-test-coverage --test-reporter=lcov \
         --test-reporter-destination={HERE}/node.info "
    );
    let mut command = a.last.to_owned();
    let at = command.find("--test")?;
    command.insert_str(at, &words);
    // Another report makes it silent: one for the person stays.
    if !a.last.contains("--test-reporter") {
        command.insert_str(
            at,
            "--test-reporter=spec --test-reporter-destination=stdout ",
        );
    }
    Some(Plan {
        command,
        ..Plan::default()
    })
}

fn bun(a: &Asked) -> Option<Plan> {
    Some(a.with(&format!(
        "--coverage --coverage-reporter=lcov --coverage-dir={HERE}/js"
    )))
}

fn maven(a: &Asked) -> Option<Plan> {
    let at = a.last.rfind(" test")?;
    let (before, after) = a.last.split_at(at);
    // Of the version the project asks for, when it has one.
    let plugin = "org.jacoco:jacoco-maven-plugin";
    let after = &after[" test".len()..];
    Some(Plan {
        // A test that fails would keep the report from being written.
        command: format!(
            "{before} {plugin}:prepare-agent test {plugin}:report{after} \
             -Dmaven.test.failure.ignore=true"
        ),
        left: Some(""),
        ..Plan::default()
    })
}

/// The plugin that comes with Gradle, given to each module that has tests in
/// Java, and its report in XML.
const GRADLE: &str = "\
allprojects { own ->
    own.plugins.withType(JavaPlugin) {
        own.pluginManager.apply('jacoco')
        def report = own.tasks.named('jacocoTestReport')
        own.tasks.named('test') { finalizedBy(report) }
        report.configure { reports { xml.required = true } }
    }
}
";

fn gradle(a: &Asked) -> Option<Plan> {
    Some(Plan {
        command: format!("{} --init-script {HERE}/lines.gradle", a.last),
        left: Some(""),
        files: vec![("lines.gradle", GRADLE)],
        ..Plan::default()
    })
}

fn dotnet(a: &Asked) -> Option<Plan> {
    let mut words = "--collect:\"XPlat Code Coverage\"".to_owned();
    if !a.last.contains("--results-directory") {
        words += &format!(" --results-directory {HERE}");
    }
    Some(Plan {
        command: format!("{} {words}", a.last),
        needs: Some(Needs {
            name: "coverlet.collector",
            words: &[],
            get: Vec::new(),
        }),
        ..Plan::default()
    })
}

fn php(a: &Asked) -> Option<Plan> {
    Some(Plan {
        env: vec![("XDEBUG_MODE", "coverage".into())],
        needs: Some(Needs {
            name: "PCOV / Xdebug",
            words: &["No code coverage driver"],
            get: Vec::new(),
        }),
        ..a.with(&format!("--coverage-clover {HERE}/clover.xml"))
    })
}

/// Ruby measures its lines itself. This starts it before the tests, and
/// writes the report after them: what is said first runs last at the end.
const RUBY: &str = "\
require 'coverage'
unless Coverage.running?
  Coverage.start
  at_exit do
    if Coverage.running?
      place = File.join(__dir__, \"ruby-#{Process.pid}.info\")
      File.open(place, 'w') do |out|
        Coverage.peek_result.each do |file, lines|
          lines = lines[:lines] if lines.is_a?(Hash)
          next if lines.nil?
          out.puts \"SF:#{file}\"
          lines.each_with_index { |ran, i| out.puts \"DA:#{i + 1},#{ran}\" if ran }
          out.puts 'end_of_record'
        end
      end
    end
  end
end
";

fn ruby(a: &Asked) -> Option<Plan> {
    let command = a.last.to_owned();
    // This one starts the same thing, and writes what it found.
    if a.text("Gemfile").contains("simplecov") || a.text("Gemfile.lock").contains("simplecov") {
        return Some(Plan {
            command,
            left: Some(""),
            ..Plan::default()
        });
    }
    let after = |name: &str, own: String, between: &str| match std::env::var(name) {
        // Those of this computer say nothing to a container.
        Ok(there) if !there.is_empty() && !is_for_elsewhere() => format!("{own}{between}{there}"),
        _ => own,
    };
    let paths = if is_for_windows() { ";" } else { ":" };
    Some(Plan {
        command,
        env: vec![
            ("RUBYLIB", after("RUBYLIB", HERE.into(), paths)),
            ("RUBYOPT", after("RUBYOPT", "-rvyron_lines".into(), " ")),
        ],
        files: vec![("vyron_lines.rb", RUBY)],
        ..Plan::default()
    })
}

fn swift(a: &Asked) -> Option<Plan> {
    // Its report is in the folder of the build: `codecov/Shop.json`.
    Some(Plan {
        left: Some(".build"),
        ..a.with("--enable-code-coverage")
    })
}

fn dart(a: &Asked) -> Option<Plan> {
    let flutter = a.last[..a.own].contains("flutter");
    let first = if flutter { "--coverage " } else { "" };
    Some(a.with(&format!("{first}--coverage-path={HERE}/dart.info")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(command: &str) -> String {
        plan(command, Path::new("no-such-folder")).map_or_else(String::new, |p| p.command)
    }

    #[test]
    fn asks_each_tool_for_the_lines() {
        for (command, asked) in [
            (
                "cargo test --no-fail-fast -- --exact a",
                "cargo llvm-cov test --ignore-run-fail --lcov --output-path {reports}/rust.info -- --exact a",
            ),
            (
                "cd web && npx jest --json",
                "cd web && npx jest --coverage --coverageReporters=lcovonly --coverageDirectory={reports}/js --json",
            ),
            (
                "go test -v ./...",
                "go test -coverpkg=./... -coverprofile={reports}/go.cov -v ./...",
            ),
            (
                "python3 -m pytest tests",
                "python3 -m pytest --cov --cov-report=lcov:{reports}/python.info tests",
            ),
            (
                "python3 -m unittest -v",
                "python3 -m coverage run -m unittest -v",
            ),
            (
                "mvn test -fae",
                "mvn org.jacoco:jacoco-maven-plugin:prepare-agent test \
                 org.jacoco:jacoco-maven-plugin:report -fae -Dmaven.test.failure.ignore=true",
            ),
            (
                "flutter test",
                "flutter test --coverage --coverage-path={reports}/dart.info",
            ),
            ("bundle exec rspec", "bundle exec rspec"),
            // Nobody knows how.
            ("rythme test", ""),
            ("bats test", ""),
            ("make check", ""),
            ("cargo test | tee log", ""),
            ("cargo test > $(echo a)", ""),
        ] {
            assert_eq!(of(command), asked, "{command}");
        }
        // Built aside, and only as VYRON runs it: elsewhere, where it is built
        // is not known.
        let own = "cd a && cmake -S . -B build && cmake --build build && \
                   ctest --test-dir build --output-on-failure -C Debug -R x";
        if cfg!(target_os = "linux") {
            let asked = plan(own, Path::new("none")).unwrap();
            assert_eq!(
                asked.command,
                "cd a && cmake -S . -B build/covered -DCMAKE_BUILD_TYPE=Debug \
                 -DCMAKE_C_FLAGS=--coverage -DCMAKE_CXX_FLAGS=--coverage && \
                 cmake --build build/covered && \
                 find build/covered -name '*.gcda' -delete && \
                 ctest --test-dir build/covered --output-on-failure -C Debug -R x"
            );
            let then = "cd a && find build/covered -name '*.gcda' \
                        -exec gcov --json-format --stdout {} + > {reports}/gcov.json";
            assert_eq!(asked.then.as_deref(), Some(then));
        } else {
            assert_eq!(of(own), "");
        }
        assert_eq!(of("cmake --preset dev && ctest --preset dev"), "");
        let last = plan("cd a && python -m unittest", Path::new("none")).unwrap();
        let then = "cd a && python -m coverage lcov -o {reports}/python.info";
        assert_eq!(last.then.as_deref(), Some(then));
        let get = &last.needs.unwrap().get;
        assert_eq!(get[..], ["cd a && python -m pip install coverage"]);
        let mocha = plan("npx mocha", Path::new("none")).unwrap();
        assert_eq!(mocha.command, "", "it measures nothing itself");
        let get = vec!["npm install --save-dev c8".into()];
        let lack = Lack::Needs { name: "c8", get };
        assert_eq!(mocha.needs.unwrap().lack(), lack);
        assert!(!measures("make check", Path::new("none")));
    }
}
