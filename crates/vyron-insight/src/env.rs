//! The Env Inspector: the `.env` files of a project side by side, and the
//! variables its code reads. Which keys a file lacks that its example has,
//! which the code reads and no file defines, which no code reads, which
//! look like secrets, and whether Git would commit them.

use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_filesystem::exclude::Exclude;

/// A variable of a `.env` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Var {
    /// Its name.
    pub key: String,
    /// Its value, quotes and escapes resolved.
    pub value: String,
    /// Its line, from 0.
    pub line: usize,
    /// The variables its value refers to: `${HOST}`.
    pub refs: Vec<String>,
}

/// Something wrong in a `.env` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// A key given twice: the second wins.
    Twice {
        /// The key.
        key: String,
        /// The line of the second.
        line: usize,
    },
    /// A line that is not `KEY=value`.
    Unreadable {
        /// The line, from 0.
        line: usize,
    },
    /// A quote opened and never closed.
    Unclosed {
        /// The line where it opens.
        line: usize,
    },
}

/// A `.env` file, read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EnvFile {
    /// Where it is, relative to the root.
    pub path: PathBuf,
    /// Its variables, in order.
    pub vars: Vec<Var>,
    /// What is wrong in it.
    pub problems: Vec<Problem>,
    /// Whether it is an example to copy (`.env.example`, `.env.sample`…).
    pub example: bool,
    /// Whether Git would commit it: in a repository and not ignored.
    pub exposed: bool,
}

impl EnvFile {
    /// The variable named `key` (the last, when given twice).
    pub fn get(&self, key: &str) -> Option<&Var> {
        self.vars.iter().rev().find(|v| v.key == key)
    }
}

/// Whether a key names a secret.
pub fn is_secret(key: &str) -> bool {
    let k = key.to_ascii_uppercase();
    [
        "SECRET",
        "TOKEN",
        "PASSWORD",
        "PASSWD",
        "PRIVATE",
        "APIKEY",
        "CREDENTIAL",
        "AUTH",
        "DSN",
        "SALT",
    ]
    .iter()
    .any(|w| k.contains(w))
        || k.ends_with("KEY")
}

/// Whether a file is a `.env` file, by its name.
pub fn is_env_file(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    name == ".env" || name.starts_with(".env.") || name.ends_with(".env")
}

/// Whether a `.env` file is an example to copy.
pub fn is_example(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    ["example", "sample", "template", "dist", "defaults"]
        .iter()
        .any(|w| name.contains(w))
}

/// The variables a value refers to: `${HOST}` and `$HOST`.
fn refs(value: &str) -> Vec<String> {
    static REF: OnceLock<Regex> = OnceLock::new();
    let re = REF.get_or_init(|| {
        vyron_core::pattern::fixed(
            r"\$\{([A-Za-z_][A-Za-z0-9_]*)[^}]*\}|\$([A-Za-z_][A-Za-z0-9_]*)",
        )
    });
    re.captures_iter(value)
        .filter_map(|c| c.get(1).or_else(|| c.get(2)))
        .map(|m| m.as_str().to_owned())
        .collect()
}

/// Reads a `.env` file: `KEY=value`, `export KEY=value`, values in single
/// quotes (as written), in double quotes (escapes, and over several
/// lines), or bare (a ` #` ends them).
pub fn parse(text: &str) -> (Vec<Var>, Vec<Problem>) {
    let mut vars: Vec<Var> = Vec::new();
    let mut problems = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let start = i;
        let raw = lines[i].trim_start_matches('\u{feff}');
        i += 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map_or(line, str::trim_start);
        let Some((key, rest)) = line.split_once('=') else {
            problems.push(Problem::Unreadable { line: start });
            continue;
        };
        let key = key.trim();
        if key.is_empty()
            || !key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
            || key.starts_with(|c: char| c.is_ascii_digit())
        {
            problems.push(Problem::Unreadable { line: start });
            continue;
        }
        let rest = rest.trim_start();
        let value = if let Some(body) = rest.strip_prefix('\'') {
            match body.find('\'') {
                Some(end) => body[..end].to_owned(),
                None => {
                    problems.push(Problem::Unclosed { line: start });
                    body.to_owned()
                }
            }
        } else if let Some(body) = rest.strip_prefix('"') {
            // Until the closing quote, maybe lines below.
            let mut text = body.to_owned();
            let mut closed = None;
            loop {
                if let Some(end) = closing(&text) {
                    closed = Some(end);
                    break;
                }
                if i >= lines.len() {
                    break;
                }
                text.push('\n');
                text.push_str(lines[i]);
                i += 1;
            }
            match closed {
                Some(end) => unescape(&text[..end]),
                None => {
                    problems.push(Problem::Unclosed { line: start });
                    unescape(&text)
                }
            }
        } else {
            let end = rest.find(" #").unwrap_or(rest.len());
            rest[..end].trim().to_owned()
        };
        if vars.iter().any(|v| v.key == key) {
            problems.push(Problem::Twice {
                key: key.to_owned(),
                line: start,
            });
        }
        let r = if rest.starts_with('\'') {
            Vec::new()
        } else {
            refs(&value)
        };
        vars.push(Var {
            key: key.to_owned(),
            value,
            line: start,
            refs: r,
        });
    }
    (vars, problems)
}

/// Where the closing `"` of a value is: the first not escaped.
fn closing(text: &str) -> Option<usize> {
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        match c {
            '\\' if !escaped => escaped = true,
            '"' if !escaped => return Some(i),
            _ => escaped = false,
        }
    }
    None
}

/// A double-quoted value, its escapes resolved.
fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// Where the code reads a variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    /// The file, relative to the root.
    pub file: PathBuf,
    /// The line, from 0.
    pub line: usize,
}

/// The ways code reads a variable, in many languages.
fn readers() -> &'static [Regex] {
    static READERS: OnceLock<Vec<Regex>> = OnceLock::new();
    READERS.get_or_init(|| {
        [
            // JavaScript, TypeScript.
            r"process\.env\.([A-Za-z_][A-Za-z0-9_]*)",
            r#"process\.env\[\s*['"`]([A-Za-z_][A-Za-z0-9_]*)['"`]\s*\]"#,
            r"import\.meta\.env\.([A-Za-z_][A-Za-z0-9_]*)",
            r#"Deno\.env\.get\(\s*['"]([A-Za-z_][A-Za-z0-9_]*)['"]"#,
            r#"Bun\.env\.([A-Za-z_][A-Za-z0-9_]*)"#,
            // Python.
            r#"os\.environ(?:\.get)?\s*[\[(]\s*['"]([A-Za-z_][A-Za-z0-9_]*)['"]"#,
            r#"os\.getenv\(\s*['"]([A-Za-z_][A-Za-z0-9_]*)['"]"#,
            r#"env\(\s*['"]([A-Z_][A-Z0-9_]*)['"]"#,
            // Rust.
            r#"env::var(?:_os)?\(\s*"([A-Za-z_][A-Za-z0-9_]*)""#,
            r#"(?:option_)?env!\(\s*"([A-Za-z_][A-Za-z0-9_]*)""#,
            // Go, C, Java, PHP.
            r#"[Gg]etenv\(\s*"([A-Za-z_][A-Za-z0-9_]*)""#,
            r#"LookupEnv\(\s*"([A-Za-z_][A-Za-z0-9_]*)""#,
            r#"\$_ENV\[\s*['"]([A-Za-z_][A-Za-z0-9_]*)['"]"#,
            // Ruby, Elixir.
            r#"ENV(?:\.fetch\(|\[)\s*['"]([A-Za-z_][A-Za-z0-9_]*)['"]"#,
            r#"System\.get_env\(\s*"([A-Za-z_][A-Za-z0-9_]*)""#,
            // C#.
            r#"GetEnvironmentVariable\(\s*"([A-Za-z_][A-Za-z0-9_]*)""#,
        ]
        .iter()
        .map(|p| vyron_core::pattern::fixed(p))
        .collect()
    })
}

/// `${NAME}`, in files of configuration and scripts.
fn shell_reader() -> &'static Regex {
    static SHELL: OnceLock<Regex> = OnceLock::new();
    SHELL.get_or_init(|| vyron_core::pattern::fixed(r"\$\{([A-Z_][A-Z0-9_]*)(?::?[-?=+][^}]*)?\}"))
}

/// Whether the variables of a file are read in `${NAME}` form.
fn shell_like(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    name.starts_with("dockerfile")
        || name == "makefile"
        || [".yml", ".yaml", ".sh", ".bash", ".zsh", ".toml", ".conf"]
            .iter()
            .any(|e| name.ends_with(e))
}

/// The variables a text reads, and where: `(name, line)`.
pub fn reads(text: &str, shell: bool) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let maybe = line.contains("env") || line.contains("ENV") || line.contains("Env");
        if !maybe && !(shell && line.contains("${")) {
            continue;
        }
        for re in readers() {
            for c in re.captures_iter(line) {
                out.push((c[1].to_owned(), n));
            }
        }
        if shell {
            for c in shell_reader().captures_iter(line) {
                out.push((c[1].to_owned(), n));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// What the Env Inspector found.
#[derive(Debug, Clone, Default)]
pub struct Inspection {
    /// The `.env` files, the examples last.
    pub files: Vec<EnvFile>,
    /// Where the code reads each variable.
    pub usages: BTreeMap<String, Vec<Usage>>,
    /// Whether the project is in Git.
    pub in_git: bool,
}

impl Inspection {
    /// Every key: defined in a file or read by the code.
    pub fn keys(&self) -> Vec<String> {
        let mut keys: BTreeSet<String> = self.usages.keys().cloned().collect();
        for f in &self.files {
            keys.extend(f.vars.iter().map(|v| v.key.clone()));
        }
        keys.into_iter().collect()
    }

    /// Whether some file defines `key`.
    pub fn defined(&self, key: &str) -> bool {
        self.files.iter().any(|f| f.get(key).is_some())
    }

    /// The keys the code reads that no file defines.
    pub fn undefined(&self) -> Vec<&str> {
        self.usages
            .keys()
            .filter(|k| !self.defined(k) && !COMMON.contains(&k.as_str()))
            .map(String::as_str)
            .collect()
    }

    /// Whether the value of some variable refers to `key`.
    pub fn referred(&self, key: &str) -> bool {
        self.files
            .iter()
            .flat_map(|f| &f.vars)
            .any(|v| v.refs.iter().any(|r| r == key))
    }

    /// The keys a file defines that no code reads, and no other variable
    /// refers to (when code was read).
    pub fn unused(&self) -> Vec<String> {
        if self.usages.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<String> = self
            .keys()
            .into_iter()
            .filter(|k| !self.usages.contains_key(k) && self.defined(k) && !self.referred(k))
            .collect();
        out.dedup();
        out
    }

    /// The keys an example has that file `i` lacks (for a file that is
    /// not an example).
    pub fn missing(&self, i: usize) -> Vec<&str> {
        let Some(file) = self.files.get(i).filter(|f| !f.example) else {
            return Vec::new();
        };
        let mut out: Vec<&str> = self
            .files
            .iter()
            .filter(|f| f.example)
            .flat_map(|f| f.vars.iter().map(|v| v.key.as_str()))
            .filter(|k| file.get(k).is_none())
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The variables of file `i` whose value refers to a variable no file
    /// defines.
    pub fn broken_refs(&self, i: usize) -> Vec<(&str, &str)> {
        let Some(file) = self.files.get(i) else {
            return Vec::new();
        };
        file.vars
            .iter()
            .flat_map(|v| v.refs.iter().map(move |r| (v.key.as_str(), r.as_str())))
            .filter(|(_, r)| !self.defined(r) && !COMMON.contains(r))
            .collect()
    }

    /// The text of a new example: the keys of the files, their values left
    /// out (but for those that are no secret and are short).
    pub fn example_text(&self) -> String {
        let mut out = String::from("# Copy to .env and fill in.\n");
        let mut seen = BTreeSet::new();
        for f in self.files.iter().filter(|f| !f.example) {
            for v in &f.vars {
                if seen.insert(v.key.clone()) {
                    out.push_str(&v.key);
                    out.push('=');
                    out.push('\n');
                }
            }
        }
        for k in self.usages.keys() {
            if !COMMON.contains(&k.as_str()) && seen.insert(k.clone()) {
                out.push_str(k);
                out.push_str("=\n");
            }
        }
        out
    }
}

/// Variables every system sets: never reported as undefined.
pub const COMMON: &[&str] = &[
    "HOME",
    "PATH",
    "USER",
    "USERNAME",
    "SHELL",
    "PWD",
    "TMPDIR",
    "TEMP",
    "TMP",
    "LANG",
    "TERM",
    "CI",
    "NODE_ENV",
    "HOSTNAME",
    "CARGO_MANIFEST_DIR",
    "CARGO_PKG_VERSION",
    "CARGO_PKG_NAME",
    "CARGO_PKG_AUTHORS",
    "CARGO_PKG_DESCRIPTION",
    "OUT_DIR",
    "CARGO",
    "RUST_LOG",
    "APPDATA",
    "LOCALAPPDATA",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "PROFILE",
    "TARGET",
    "DEBUG",
    "PORT",
    "GITHUB_TOKEN",
    "GITHUB_ACTIONS",
    "PYTHONPATH",
    "VIRTUAL_ENV",
];

/// The most bytes of a file read for usages.
const MOST_BYTES: u64 = 1024 * 1024;

/// Reads the `.env` files of the project and where its code reads
/// variables. Blocks.
pub fn inspect(root: &Path, exclude: &Exclude, cancel: &AtomicBool) -> Inspection {
    let (files, _) = vyron_filesystem::project::list_files(root, exclude, cancel);
    // `.env` files are often hidden from the list: look for them too.
    let mut env_paths: BTreeSet<PathBuf> =
        files.iter().filter(|f| is_env_file(f)).cloned().collect();
    let mut dirs: BTreeSet<PathBuf> = BTreeSet::from([PathBuf::new()]);
    for f in &files {
        let mut p = f.parent();
        while let Some(d) = p {
            if d.components().count() > 2 {
                p = d.parent();
                continue;
            }
            dirs.insert(d.to_path_buf());
            p = d.parent();
        }
    }
    for d in &dirs {
        if let Ok(read) = std::fs::read_dir(root.join(d)) {
            for e in read.flatten() {
                let rel = d.join(e.file_name());
                if e.file_type().is_ok_and(|t| t.is_file()) && is_env_file(&rel) {
                    env_paths.insert(rel);
                }
            }
        }
    }
    let repo = vyron_git::Repo::discover(root);
    let mut out = Inspection {
        in_git: repo.is_some(),
        ..Inspection::default()
    };
    for rel in env_paths {
        let Ok(text) = std::fs::read_to_string(root.join(&rel)) else {
            continue;
        };
        let (vars, problems) = parse(&text);
        let example = is_example(&rel);
        let exposed = !example
            && repo
                .as_ref()
                .is_some_and(|r| !r.is_ignored(&root.join(&rel)));
        out.files.push(EnvFile {
            path: rel,
            vars,
            problems,
            example,
            exposed,
        });
    }
    out.files
        .sort_by(|a, b| a.example.cmp(&b.example).then(a.path.cmp(&b.path)));
    // Where the code reads them.
    for rel in files {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if is_env_file(&rel) {
            continue;
        }
        let shell = shell_like(&rel);
        if !shell && !vyron_understand::hotspots::is_code(&rel) {
            continue;
        }
        let path = root.join(&rel);
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > MOST_BYTES) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (key, line) in reads(&text, shell) {
            out.usages.entry(key).or_default().push(Usage {
                file: rel.clone(),
                line,
            });
        }
    }
    out
}

/// Adds `keys` at the end of a `.env` text, with the values the example
/// gives them.
pub fn with_keys(text: &str, keys: &[(&str, &str)]) -> String {
    let mut out = text.to_owned();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    for (k, v) in keys {
        let needs_quotes = v.contains([' ', '#', '"', '\'', '\n']);
        if needs_quotes {
            let escaped = v
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n");
            out.push_str(&format!("{k}=\"{escaped}\"\n"));
        } else {
            out.push_str(&format!("{k}={v}\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_of_the_readers_compiles() {
        // Compiled whole the first time: a pattern that does not compile
        // is found here, not by a person.
        assert!(readers().len() >= 10);
    }

    #[test]
    fn reads_env_files() {
        let text = "# The database\nexport DB_HOST=localhost\nDB_PORT = 5432 # default\n\
                    DB_URL=\"postgres://${DB_HOST}:$DB_PORT/app\"\nGREETING='Hello # not a comment'\n\
                    MULTI=\"line one\nline two\"\nESCAPED=\"a\\\"b\\nc\"\nnot a line\n1BAD=x\nDB_HOST=db\nOPEN=\"never closed\n";
        let (vars, problems) = parse(text);
        let get = |k: &str| vars.iter().rev().find(|v| v.key == k).unwrap();
        assert_eq!(get("DB_PORT").value, "5432");
        assert_eq!(get("DB_PORT").line, 2);
        assert_eq!(get("DB_URL").value, "postgres://${DB_HOST}:$DB_PORT/app");
        assert_eq!(get("DB_URL").refs, ["DB_HOST", "DB_PORT"]);
        assert_eq!(get("GREETING").value, "Hello # not a comment");
        assert!(get("GREETING").refs.is_empty());
        assert_eq!(get("MULTI").value, "line one\nline two");
        assert_eq!(get("ESCAPED").value, "a\"b\nc");
        assert_eq!(get("DB_HOST").value, "db");
        assert_eq!(get("OPEN").value, "never closed");
        assert_eq!(
            problems,
            [
                Problem::Unreadable { line: 8 },
                Problem::Unreadable { line: 9 },
                Problem::Twice {
                    key: "DB_HOST".into(),
                    line: 10
                },
                Problem::Unclosed { line: 11 },
            ]
        );
    }

    #[test]
    fn finds_where_code_reads_variables() {
        let js = "const url = process.env.API_URL;\nconst k = process.env['API_KEY'] ?? import.meta.env.VITE_MODE;";
        assert_eq!(
            reads(js, false),
            [
                ("API_KEY".to_owned(), 1),
                ("API_URL".to_owned(), 0),
                ("VITE_MODE".to_owned(), 1)
            ]
        );
        let py = "x = os.environ['SECRET_KEY']\ny = os.environ.get(\"DEBUG\")\nz = os.getenv('PORT', 80)";
        let names: Vec<String> = reads(py, false).into_iter().map(|r| r.0).collect();
        assert_eq!(names, ["DEBUG", "PORT", "SECRET_KEY"]);
        let rs = "let a = std::env::var(\"DATABASE_URL\")?; let b = env!(\"CARGO_PKG_VERSION\");";
        let names: Vec<String> = reads(rs, false).into_iter().map(|r| r.0).collect();
        assert_eq!(names, ["CARGO_PKG_VERSION", "DATABASE_URL"]);
        let go = "host := os.Getenv(\"HOST\")";
        assert_eq!(reads(go, false)[0].0, "HOST");
        let others = "var a = Environment.GetEnvironmentVariable(\"CS_KEY\");\n\
                      String b = System.getenv(\"JAVA_KEY\");\n$c = $_ENV['PHP_KEY'];\n\
                      d = ENV.fetch('RUBY_KEY')";
        let names: Vec<String> = reads(others, false).into_iter().map(|r| r.0).collect();
        assert_eq!(names, ["CS_KEY", "JAVA_KEY", "PHP_KEY", "RUBY_KEY"]);
        let yaml = "image: app:${TAG:-latest}\nenv: ${REGION}";
        let names: Vec<String> = reads(yaml, true).into_iter().map(|r| r.0).collect();
        assert_eq!(names, ["REGION", "TAG"]);
        // Not in code that is not a script.
        assert!(reads(yaml, false).is_empty());
    }

    #[test]
    fn compares_files_and_code() {
        let file = |path: &str, text: &str, example: bool| EnvFile {
            path: path.into(),
            vars: parse(text).0,
            problems: Vec::new(),
            example,
            exposed: false,
        };
        let mut usages = BTreeMap::new();
        for k in ["API_URL", "API_KEY", "MAIL_FROM", "HOME"] {
            usages.insert(
                k.to_owned(),
                vec![Usage {
                    file: "src/app.js".into(),
                    line: 0,
                }],
            );
        }
        let ins = Inspection {
            files: vec![
                file(
                    ".env",
                    "API_URL=http://${HOST}:${API_PORT}/api\nAPI_KEY=xyz\nOLD_FLAG=1\nAPI_PORT=8080\n",
                    false,
                ),
                file(".env.example", "API_URL=\nAPI_KEY=\nSENTRY_DSN=\n", true),
            ],
            usages,
            in_git: true,
        };
        assert_eq!(ins.missing(0), ["SENTRY_DSN"]);
        assert!(ins.missing(1).is_empty());
        assert_eq!(ins.undefined(), ["MAIL_FROM"]);
        // API_PORT is used by API_URL.
        assert_eq!(ins.unused(), ["OLD_FLAG", "SENTRY_DSN"]);
        assert_eq!(ins.broken_refs(0), [("API_URL", "HOST")]);
        assert!(ins.keys().contains(&"HOME".to_owned()));
        let example = ins.example_text();
        assert!(example.contains("API_URL=\nAPI_KEY=\nOLD_FLAG=\nAPI_PORT=\nMAIL_FROM=\n"));
        assert!(!example.contains("xyz"));
        assert!(is_secret("API_KEY") && is_secret("db_password") && !is_secret("API_URL"));
        assert!(is_env_file(Path::new("app/.env.local")) && is_env_file(Path::new("prod.env")));
        assert!(!is_env_file(Path::new("src/env.rs")));
        assert!(is_example(Path::new(".env.example")) && !is_example(Path::new(".env.local")));
        assert_eq!(
            with_keys("A=1", &[("B", "two words"), ("C", "3")]),
            "A=1\nB=\"two words\"\nC=3\n"
        );
    }

    #[test]
    fn inspects_a_project() {
        let root = std::env::temp_dir().join(format!("vyron-env-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join(".env"), "TOKEN=abc\n").unwrap();
        std::fs::write(root.join(".env.example"), "TOKEN=\nREGION=\n").unwrap();
        std::fs::write(root.join("src/main.py"), "import os\nos.getenv('TOKEN')\n").unwrap();
        let in_git = std::process::Command::new("git")
            .current_dir(&root)
            .args(["init", "-q"])
            .output()
            .is_ok_and(|o| o.status.success());
        let ins = inspect(&root, &Exclude::default(), &AtomicBool::new(false));
        let names: Vec<&Path> = ins.files.iter().map(|f| f.path.as_path()).collect();
        assert_eq!(names, [Path::new(".env"), Path::new(".env.example")]);
        assert_eq!(ins.usages["TOKEN"][0].line, 1);
        assert_eq!(ins.missing(0), ["REGION"]);
        if in_git {
            // Not ignored: Git would commit the token.
            assert!(ins.files[0].exposed);
            std::fs::write(root.join(".gitignore"), ".env\n").unwrap();
            let ins = inspect(&root, &Exclude::default(), &AtomicBool::new(false));
            assert!(!ins.files[0].exposed);
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
