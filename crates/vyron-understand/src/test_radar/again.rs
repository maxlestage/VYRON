//! The command that runs a few tests again, and no other: made from the one
//! that ran them all, with what each tool has to name a test.

use super::{ELSEWHERE, folder_of};
use regex::Regex;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;
use vyron_core::script::quote;

/// A test: its suite and its name, as [`super::TestResult`] says them.
pub type Named<'a> = (&'a str, &'a str);

/// The longest command made: Windows takes no more than some 8000 characters.
const MOST: usize = 7_000;

/// The command that runs `tests` alone, from `command`, which runs more of
/// them in the project `root`. None when the tool cannot be told which ones,
/// when nobody knows what else the command does, or when there are too many.
pub fn again(command: &str, root: &Path, tests: &[Named]) -> Option<String> {
    // What builds them comes before, and stays.
    let command = command.trim();
    let (before, last) = match command.rfind(" && ") {
        Some(at) => command.split_at(at + 4),
        None => ("", command),
    };
    let unsure = |c: char| ";|&<>`\n\r".contains(c);
    if tests.is_empty() || last.contains(unsure) || last.contains("$(") {
        return None;
    }
    let folder = folder_of(command, root);
    // Its files are named from the folder it goes to.
    let inside = match ELSEWHERE.is_match(command) {
        true => folder
            .strip_prefix(root)
            .ok()?
            .to_string_lossy()
            .replace('\\', "/"),
        false => String::new(),
    };
    let from_there = |suite: &str| match suite.strip_prefix(&inside) {
        Some(rest) if !inside.is_empty() => rest.strip_prefix('/').unwrap_or(suite).to_owned(),
        _ => suite.to_owned(),
    };
    let tests: Vec<(String, String)> = tests
        .iter()
        .map(|(suite, name)| (from_there(suite), (*name).to_owned()))
        .collect();
    // What does not even build has no test to name.
    if tests
        .iter()
        .any(|(suite, name)| suite == name || name.is_empty())
    {
        return None;
    }
    let tool = |(tool, narrow): &(Regex, Narrow)| Some((tool.find(last)?.end(), *narrow));
    let (own, narrow) = TOOLS.iter().find_map(tool)?;
    let asked = Asked {
        last,
        own,
        folder: &folder,
        tests: &tests,
    };
    let whole = format!("{before}{}", narrow(&asked)?);
    (whole.len() <= MOST).then_some(whole)
}

/// What is asked of a tool.
struct Asked<'a> {
    /// Its command.
    last: &'a str,
    /// Where what names the tool ends in it.
    own: usize,
    /// Where it runs.
    folder: &'a Path,
    tests: &'a [(String, String)],
}

type Narrow = fn(&Asked) -> Option<String>;

/// The tools, each with what names its tests.
static TOOLS: LazyLock<Vec<(Regex, Narrow)>> = LazyLock::new(|| {
    vec![
        (tool(r"cargo(?:\.exe)?(?: \+\S+)? (?:test|t)"), cargo),
        (tool(r"(?:pytest|py\.test)(?:\.exe)?"), pytest),
        (tool(r"\S+ (?:.*)?-m unittest"), unittest),
        (tool(r"go(?:\.exe)? test"), go),
        (tool(r"rythme(?:\.exe)? test"), rythme),
        (tool(r"facile(?:\.exe)? test"), facile),
        (tool(r"bats"), bats),
        (tool(r"vitest"), vitest),
        (tool(r"jest"), jest),
        (tool(r"mocha"), mocha),
        (tool(r"playwright test"), playwright),
        (tool(r"node(?:\.exe)? (?:.* )?--test"), node),
        (tool(r"bun(?:\.exe)? test"), bun),
        (tool(r"mvnw?(?:\.cmd)?(?: .*)? test"), maven),
        (tool(r"gradlew?(?:\.bat)?(?: .*)? test"), gradle),
        (tool(r"dotnet(?:\.exe)? test"), dotnet),
        (tool(r"(?:phpunit|artisan test)"), phpunit),
        (tool(r"rspec"), rspec),
        (tool(r"rake (?:test|TEST)\S*"), rake),
        (tool(r"rails test"), rails),
        (tool(r"swift(?:\.exe)? test"), swift),
        (tool(r"ctest(?:\.exe)?"), ctest),
        (tool(r"mix(?:\.bat)? test"), mix),
        (tool(r"(?:dart|flutter)(?:\.bat)? test"), dart),
    ]
});

/// A tool, as the program of a command: `npx jest`, `./vendor/bin/phpunit`,
/// `bundle exec rspec`, `python -m pytest`.
pub(crate) fn tool(words: &str) -> Regex {
    crate::pattern::fixed(&format!(
        r#"^(?:\w+=\S* )*(?:(?:npx|pnpm|yarn|bunx|bundle|exec|sh|php|ruby|poetry|uv|run|\S*python[\d.]*(?:\.exe)?["']?|\S*py(?:\.exe)?|-3|-m) )*(?:["']?\S*[/\\])?{words}["']?(?: |$)"#
    ))
}

static WORD: LazyLock<Regex> = LazyLock::new(|| crate::pattern::fixed(r#""[^"]*"|'[^']*'|\S+"#));

impl Asked<'_> {
    /// The command, then these words.
    fn and(&self, words: &[String]) -> Option<String> {
        Some(format!("{} {}", self.last, words.join(" ")))
    }

    /// The command without the files and folders of tests it names: those of
    /// the tests asked come instead. What names the tool stays: a project
    /// often has a folder named `test`.
    fn without_places(&self) -> String {
        // What comes after these is their value.
        let valued = |word: &str| matches!(word, "-c" | "-k" | "-m" | "-p" | "-o" | "-W" | "-n");
        let mut out: Vec<&str> = Vec::new();
        for (at, word) in WORD.find_iter(self.last).map(|m| (m.start(), m.as_str())) {
            let bare = word.trim_matches(['"', '\'']);
            let place = bare.split("::").next().unwrap_or(bare);
            let is_place = at >= self.own
                && !bare.starts_with('-')
                && !out.last().is_some_and(|last| valued(last))
                && self.folder.join(place).exists();
            if !is_place {
                out.push(word);
            }
        }
        out.join(" ")
    }

    /// The names, once each.
    fn names(&self) -> BTreeSet<&str> {
        self.tests.iter().map(|(_, name)| name.as_str()).collect()
    }

    /// Their files, once each: none when one is not known, or is not one.
    fn files(&self) -> Option<Vec<String>> {
        let files: BTreeSet<&str> = self.tests.iter().map(|(suite, _)| suite.as_str()).collect();
        let there = |file: &&str| !file.is_empty() && self.folder.join(file).is_file();
        let all = files.iter().all(there);
        all.then(|| files.into_iter().map(quote).collect())
    }

    /// The names, as a pattern that no other one follows. The second one of
    /// a name has its rank after it, which is of VYRON.
    fn pattern(&self) -> String {
        let names: Vec<String> = self.names().into_iter().map(ranked).collect();
        format!("^({})$", names.join("|"))
    }
}

/// A name in a pattern, for all the tools. What a shell or the pattern could
/// read otherwise is any character.
fn exact(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        match c {
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$' => {
                out.push('\\');
                out.push(c);
            }
            '"' | '\'' | '`' | '%' | '!' | '/' | '\n' | '\r' => out.push('.'),
            c => out.push(c),
        }
    }
    out
}

static RANK: LazyLock<Regex> = LazyLock::new(|| crate::pattern::fixed(r" \(\d+\)$"));

/// The name that a test has for its tool, whether ` (2)` is of it or not.
fn ranked(name: &str) -> String {
    match RANK.find(name) {
        Some(rank) => format!(
            "{}({})?",
            exact(&name[..rank.start()]),
            exact(rank.as_str())
        ),
        None => exact(name),
    }
}

/// The start of a name that a language takes for one: `each` in `each(int)[1]`.
fn method(name: &str) -> Option<&str> {
    let end = name.find(|c: char| !c.is_alphanumeric() && !"_$".contains(c));
    let (own, rest) = name.split_at(end.unwrap_or(name.len()));
    let first = own.chars().next()?;
    let cut = rest.is_empty() || rest.starts_with(['(', '[', '{']) || RANK.is_match(rest);
    (cut && !first.is_numeric()).then_some(own)
}

fn cargo(a: &Asked) -> Option<String> {
    // An example has the line it is on in its name: no whole one is known.
    let example = a.tests.iter().any(|(suite, _)| suite.ends_with(" (doc)"));
    let mut words = Vec::new();
    if !format!("{} ", a.last).contains(" -- ") {
        words.push("--".to_owned());
    }
    if !example {
        words.push("--exact".to_owned());
    }
    words.extend(
        a.names()
            .into_iter()
            .map(|name| quote(RANK.replace(name, "").as_ref())),
    );
    a.and(&words)
}

fn pytest(a: &Asked) -> Option<String> {
    a.files()?;
    let ids = a
        .tests
        .iter()
        .map(|(file, name)| quote(&format!("{file}::{name}")));
    let ids: BTreeSet<String> = ids.collect();
    let ids: Vec<String> = ids.into_iter().collect();
    Some(format!("{} {}", a.without_places(), ids.join(" ")))
}

fn unittest(a: &Asked) -> Option<String> {
    a.files()?;
    let mut words = Vec::new();
    for (file, name) in a.tests {
        let module = Path::new(file).file_stem()?.to_string_lossy();
        words.push("-k".to_owned());
        words.push(quote(&format!("*{module}.{}", name.replace("::", "."))));
    }
    a.and(&words)
}

fn go(a: &Asked) -> Option<String> {
    let packages: BTreeSet<&str> = a.tests.iter().map(|(package, _)| &**package).collect();
    // Those inside a test are named with it, one at a time.
    let pattern = match a.tests {
        [(_, name)] => {
            let parts: Vec<String> = name.split('/').map(|p| format!("^{}$", exact(p))).collect();
            parts.join("/")
        }
        _ => {
            let whole = |name: &&str| exact(name.split('/').next().unwrap_or_default());
            let names: BTreeSet<String> = a.names().iter().map(whole).collect();
            format!("^({})$", names.into_iter().collect::<Vec<_>>().join("|"))
        }
    };
    let packages: Vec<String> = packages
        .into_iter()
        .filter(|p| !p.is_empty())
        // One known by its folder.
        .map(|p| match a.folder.join(p).is_dir() {
            true => quote(&format!("./{p}")),
            false => quote(p),
        })
        .collect();
    let words = a.last.split(' ').map(|word| match word {
        // Go says again what a test gave when nothing changed.
        "test" => format!("test -count=1 -run {}", quote(&pattern)),
        word if word.ends_with("...") && !packages.is_empty() => packages.join(" "),
        word => word.to_owned(),
    });
    Some(words.collect::<Vec<_>>().join(" "))
}

fn rythme(a: &Asked) -> Option<String> {
    let files = a.files()?.join(" ");
    let places = a.without_places();
    Some(match a.tests {
        [(_, name)] => format!("{places} --filter {} {files}", quote(name)),
        // It takes one name: the files, for several.
        _ => format!("{places} {files}"),
    })
}

fn facile(a: &Asked) -> Option<String> {
    match a.tests {
        [(_, name)] => a.and(&["--filter".to_owned(), quote(name)]),
        _ => None,
    }
}

fn bats(a: &Asked) -> Option<String> {
    let files = a.files()?.join(" ");
    let places = a.without_places().replace(" -r", "");
    Some(format!("{places} --filter {} {files}", quote(&a.pattern())))
}

fn vitest(a: &Asked) -> Option<String> {
    let files = a.files()?;
    // It joins the names of the groups with ` > `, which its report does not.
    let pattern = a
        .pattern()
        .replace(' ', "( > | )")
        .replacen('^', r"^\s*", 1);
    a.and(&[files.join(" "), "-t".to_owned(), quote(&pattern)])
}

fn jest(a: &Asked) -> Option<String> {
    let mut words = vec![
        "-t".to_owned(),
        quote(&a.pattern()),
        "--runTestsByPath".to_owned(),
    ];
    words.extend(a.files()?);
    a.and(&words)
}

fn mocha(a: &Asked) -> Option<String> {
    a.and(&["--grep".to_owned(), quote(&a.pattern())])
}

fn playwright(a: &Asked) -> Option<String> {
    // It looks at the browser, the file and the names, then at the tags, with
    // a space between them. It says a file from the folder of its tests: the
    // first folders of one said from the project may not be there.
    let names = a.tests.iter().map(|(file, name)| {
        let mut parts = file.rsplit('/');
        let own = exact(parts.next().unwrap_or_default());
        let folders = parts.rev().fold(String::new(), |before, folder| {
            let before = if before.is_empty() {
                before
            } else {
                format!("({before})?")
            };
            format!("{before}{}/", exact(folder))
        });
        let folders = match folders.as_str() {
            "" => folders,
            _ => format!("({folders})?"),
        };
        format!("{folders}{own} {}", ranked(name))
    });
    let names: BTreeSet<String> = names.collect();
    let names = names.into_iter().collect::<Vec<_>>().join("|");
    let pattern = format!("(^| )({names})( @.*)?$");
    let mut words = vec!["--grep".to_owned(), quote(&pattern)];
    // Another file can end with the same name; it takes them for patterns.
    let there = |file: &&String| a.folder.join(file).is_file();
    let files: BTreeSet<&String> = a.tests.iter().map(|(file, _)| file).collect();
    if files.iter().all(there) {
        words.splice(0..0, files.into_iter().map(|file| quote(&exact(file))));
    }
    a.and(&words)
}

fn node(a: &Asked) -> Option<String> {
    // Before the files: Node gives them what comes after.
    let option = format!("--test --test-name-pattern={}", quote(&a.pattern()));
    Some(a.last.replacen("--test", &option, 1))
}

fn bun(a: &Asked) -> Option<String> {
    let mut words: Vec<String> = a.files()?.iter().map(|file| format!("./{file}")).collect();
    // It would take a name for that of a file.
    words.retain(|file| !file.starts_with("./\"") && !file.starts_with("./'"));
    words.extend(["-t".to_owned(), quote(&a.pattern())]);
    a.and(&words)
}

/// The tests by class, each with its methods: none when one has another name
/// than its method, and the whole class runs.
fn by_class(a: &Asked) -> Option<Vec<(String, Option<BTreeSet<String>>)>> {
    let mut out: Vec<(String, Option<BTreeSet<String>>)> = Vec::new();
    for (class, name) in a.tests {
        if class.is_empty() || class.contains(|c: char| c.is_whitespace() || "\"',#".contains(c)) {
            return None;
        }
        let at = match out.iter().position(|(known, _)| known == class) {
            Some(at) => at,
            None => {
                out.push((class.clone(), Some(BTreeSet::new())));
                out.len() - 1
            }
        };
        match (method(name), &mut out[at].1) {
            (Some(name), Some(methods)) => _ = methods.insert(name.to_owned()),
            (_, methods) => *methods = None,
        }
    }
    Some(out)
}

fn maven(a: &Asked) -> Option<String> {
    let class = |(class, methods): (String, Option<BTreeSet<String>>)| match methods {
        Some(methods) => {
            let methods: Vec<String> = methods.into_iter().collect();
            format!("{class}#{}", methods.join("+"))
        }
        None => class,
    };
    let classes: Vec<String> = by_class(a)?.into_iter().map(class).collect();
    a.and(&[
        quote(&format!("-Dtest={}", classes.join(","))),
        // The other modules have none of them.
        "-Dsurefire.failIfNoSpecifiedTests=false".to_owned(),
    ])
}

static GRADLE_INCLUDE: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r#"(?m)^\s*include\b((?:[^\n]*,[ \t\r]*\n)*[^\n]*)"#));
static QUOTED: LazyLock<Regex> = LazyLock::new(|| crate::pattern::fixed(r#"["']([^"']+)["']"#));

/// The modules of a project of Gradle, `:cart:core`: none when it is one.
fn gradle_modules(folder: &Path) -> Vec<String> {
    let read = |name: &str| std::fs::read_to_string(folder.join(name)).ok();
    let settings = read("settings.gradle").or_else(|| read("settings.gradle.kts"));
    let settings = settings.unwrap_or_default();
    let includes = GRADLE_INCLUDE.captures_iter(&settings);
    let names = includes.flat_map(|c| {
        let names = c.get(1).map_or("", |m| m.as_str());
        QUOTED
            .captures_iter(names)
            .map(|c| format!(":{}", c[1].trim_start_matches(':')))
    });
    names.collect()
}

/// Whether a module has the file of a class.
fn has_class(module: &Path, class: &str) -> bool {
    let class = class.split('$').next().unwrap_or(class).replace('.', "/");
    let sources = std::fs::read_dir(module.join("src"))
        .into_iter()
        .flatten()
        .flatten();
    sources.into_iter().any(|set| {
        [
            ("java", "java"),
            ("kotlin", "kt"),
            ("groovy", "groovy"),
            ("scala", "scala"),
        ]
        .iter()
        .any(|(folder, end)| {
            set.path()
                .join(folder)
                .join(format!("{class}.{end}"))
                .is_file()
        })
    })
}

fn gradle(a: &Asked) -> Option<String> {
    let modules = gradle_modules(a.folder);
    let mut of: Vec<(String, Vec<String>)> = Vec::new();
    for (class, methods) in by_class(a)? {
        let module = match modules.is_empty() {
            true => String::new(),
            false => {
                let place =
                    |m: &&String| a.folder.join(m.trim_start_matches(':').replace(':', "/"));
                let own = modules.iter().find(|m| has_class(&place(m), &class));
                // The root may have some of its own.
                let root = has_class(a.folder, &class).then(|| ":".to_owned());
                own.map(|own| format!("{own}:")).or(root)?
            }
        };
        let filters: Vec<String> = match methods {
            Some(methods) => methods.iter().map(|m| format!("{class}.{m}")).collect(),
            None => vec![class],
        };
        let filters = filters.iter().map(|f| format!(" --tests {}", quote(f)));
        match of.iter_mut().find(|(known, _)| *known == module) {
            Some((_, known)) => known.extend(filters),
            None => of.push((module, filters.collect())),
        }
    }
    let tasks: Vec<String> = of
        .into_iter()
        .map(|(module, filters)| format!("{module}cleanTest {module}test{}", filters.concat()))
        .collect();
    // Each filter is that of the task before it.
    let mut words = a
        .last
        .split(' ')
        .filter(|w| *w != "cleanTest")
        .collect::<Vec<_>>();
    let at = words.iter().position(|word| *word == "test")?;
    let tasks = tasks.join(" ");
    words[at] = &tasks;
    Some(words.join(" "))
}

fn dotnet(a: &Asked) -> Option<String> {
    if a.last.contains("--filter") || a.last.contains(" -- ") {
        return None;
    }
    let mut names = BTreeSet::new();
    for (class, name) in a.tests {
        // The cases of a test have what they are given after its name.
        let name = name.split('(').next().unwrap_or(name).trim_end();
        let whole = match class.is_empty() {
            true => name.to_owned(),
            false => format!("{class}.{name}"),
        };
        if whole.contains(|c: char| "&|=!~\\\"'%".contains(c)) {
            return None;
        }
        names.insert(format!("FullyQualifiedName={whole}"));
    }
    let names: Vec<String> = names.into_iter().collect();
    a.and(&["--filter".to_owned(), quoted(&names.join("|"))])
}

/// Quoted, whatever is in it: [`quote`] leaves what has nothing for a shell.
fn quoted(words: &str) -> String {
    match quote(words) {
        same if same == words => format!("\"{same}\""),
        quoted => quoted,
    }
}

fn phpunit(a: &Asked) -> Option<String> {
    if a.last.contains("artisan") && a.folder.join("vendor/bin/pest").exists() {
        // Its names are not those of methods.
        return None;
    }
    let mut names = BTreeSet::new();
    for (class, name) in a.tests {
        let name = name.split(" with data set ").next().unwrap_or(name);
        names.insert(format!("{}::{}", exact(class), exact(method(name)?)));
    }
    let names: Vec<String> = names.into_iter().collect();
    let pattern = format!("/^({})( with data set .*)?$/", names.join("|"));
    a.and(&["--filter".to_owned(), quote(&pattern)])
}

fn rspec(a: &Asked) -> Option<String> {
    let names = a
        .names()
        .into_iter()
        .map(|name| format!("-e {}", quote(&RANK.replace(name, ""))));
    let mut words: Vec<String> = names.collect();
    // Shared examples are in a file that does not run.
    if a.tests.iter().all(|(file, _)| file.ends_with("_spec.rb")) {
        words.extend(a.files()?);
    }
    Some(format!("{} {}", a.without_places(), words.join(" ")))
}

/// The tests of Minitest, as its option `-n` names them.
fn minitest(a: &Asked) -> String {
    let names: BTreeSet<String> = a
        .tests
        .iter()
        .map(|(class, name)| format!("{}#{}", exact(class), exact(name)))
        .collect();
    format!("/^({})$/", names.into_iter().collect::<Vec<_>>().join("|"))
}

fn rake(a: &Asked) -> Option<String> {
    let options = quote(&format!("TESTOPTS=-v --name='{}'", minitest(a)));
    let rest: Vec<&str> = a.last.split(' ').filter(|w| *w != "TESTOPTS=-v").collect();
    // Others of the person's own.
    let own = rest.iter().any(|word| word.contains("TESTOPTS"));
    (!own).then(|| format!("{} {options}", rest.join(" ")))
}

fn rails(a: &Asked) -> Option<String> {
    a.and(&["-n".to_owned(), quote(&minitest(a))])
}

fn swift(a: &Asked) -> Option<String> {
    let mut words = BTreeSet::new();
    for (suite, name) in a.tests {
        let own = method(name)?;
        // `adds()`, of Swift Testing; `testAdds`, of XCTest.
        let pattern = match name.contains('(') {
            true => format!(r"{}[./]{}\(", exact(suite), exact(own)),
            false => format!("{}/{}$", exact(suite), exact(own)),
        };
        words.insert(format!("--filter {}", quote(&pattern)));
    }
    a.and(&words.into_iter().collect::<Vec<_>>())
}

fn ctest(a: &Asked) -> Option<String> {
    a.and(&["-R".to_owned(), quote(&a.pattern())])
}

fn mix(a: &Asked) -> Option<String> {
    let only = |name: &str| format!("--only {}", quote(&format!("test:{name}")));
    a.and(&a.names().into_iter().map(only).collect::<Vec<_>>())
}

fn dart(a: &Asked) -> Option<String> {
    let mut words = vec!["--name".to_owned(), quote(&a.pattern())];
    words.extend(a.files()?);
    Some(format!("{} {}", a.without_places(), words.join(" ")))
}
