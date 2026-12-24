//! Threat Model: a brief of the project (its languages, its manifests,
//! its containers, the routes it serves, the places that touch
//! authentication, files or the system, and what the Security Scanner
//! found) is given to the model, which writes a STRIDE threat model: for
//! each threat, the part of the system, what an attacker could do and the
//! defence. Secret values never leave the machine: they are masked in the
//! brief.

use crate::secrets;
use regex::Regex;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_core::severity::Severity;
use vyron_filesystem::exclude::Exclude;

/// The six families of threats of STRIDE.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stride {
    /// Pretending to be someone else.
    Spoofing,
    /// Changing data or code one should not.
    Tampering,
    /// Doing something and denying it: no trace.
    Repudiation,
    /// Reading what one should not.
    InformationDisclosure,
    /// Making the service unavailable.
    DenialOfService,
    /// Getting more rights than given.
    ElevationOfPrivilege,
}

impl Stride {
    /// The six, in the order of the word.
    pub const ALL: [Stride; 6] = [
        Stride::Spoofing,
        Stride::Tampering,
        Stride::Repudiation,
        Stride::InformationDisclosure,
        Stride::DenialOfService,
        Stride::ElevationOfPrivilege,
    ];

    /// Its letter in STRIDE.
    pub fn letter(self) -> char {
        match self {
            Stride::Spoofing => 'S',
            Stride::Tampering => 'T',
            Stride::Repudiation => 'R',
            Stride::InformationDisclosure => 'I',
            Stride::DenialOfService => 'D',
            Stride::ElevationOfPrivilege => 'E',
        }
    }

    /// The family of a letter.
    pub fn of(letter: char) -> Option<Stride> {
        Stride::ALL
            .into_iter()
            .find(|s| s.letter() == letter.to_ascii_uppercase())
    }

    /// Its English name.
    pub fn name(self) -> &'static str {
        match self {
            Stride::Spoofing => "Spoofing",
            Stride::Tampering => "Tampering",
            Stride::Repudiation => "Repudiation",
            Stride::InformationDisclosure => "Information disclosure",
            Stride::DenialOfService => "Denial of service",
            Stride::ElevationOfPrivilege => "Elevation of privilege",
        }
    }
}

/// A threat the model found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Threat {
    /// Its family.
    pub kind: Stride,
    /// How grave it is.
    pub severity: Severity,
    /// The part of the system it is about (`login`, `API /upload`…).
    pub component: String,
    /// What could happen.
    pub threat: String,
    /// What protects from it.
    pub defence: String,
    /// The file and line it is about, if named.
    pub place: Option<(PathBuf, usize)>,
}

/// A route the project serves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    /// `GET`, `POST`… or `ANY`.
    pub method: String,
    /// Its path (`/api/users/:id`).
    pub path: String,
    /// The file, from the root.
    pub file: PathBuf,
    /// Its line, from 1.
    pub line: usize,
}

/// What is told to the model about the project.
#[derive(Debug, Clone, Default)]
pub struct Brief {
    /// The text of the brief.
    pub text: String,
    /// The files read.
    pub files: usize,
    /// The routes found.
    pub routes: Vec<Route>,
    /// How many places touch authentication, files, the system…
    pub sensitive: usize,
}

static ROUTE: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(
        r#"(?x)
        \b(?:app|router|server|api|bp|blueprint|r|e|g|mux|fastify)\.(get|post|put|patch|delete|all|route|use|HandleFunc|Handle|GET|POST|PUT|PATCH|DELETE)\(\s*["'`](/[^"'`]*)
        | @(?:app|router|bp|api)\.(get|post|put|patch|delete|route|websocket)\(\s*["'](/[^"']*)
        | \#\[(get|post|put|patch|delete|route)\(\s*"(/[^"]*)
        | @(Get|Post|Put|Patch|Delete|Request)Mapping\(\s*(?:value\s*=\s*|path\s*=\s*)?\{?\s*"(/[^"]*)
        | Route::(get|post|put|patch|delete|any|resource)\(\s*['"](/?[^'"]*)
        | \bpath\(\s*r?["']\^?([^"']*)["']\s*,
        | \bon_(get|post|put|patch|delete|any|ws|sse)\(\s*(?:\w+\s+)?"(/[^"]*)
        | \broute\(\s*(?:\w+\s+)?:(get|post|put|patch|delete|any)\s+"(/[^"]*)
        | \b(resource)\(\s*(?:\w+\s+)?"(/[^"]*)
        | \.route\(\s*"(/[^"]*)"
        "#,
    )
});

static SENSITIVE: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(
        r"(?i)\b(password|passwd|login|logout|session|jwt|oauth|bearer|token|csrf|cookie|bcrypt|argon2|hash_password|verify_password|upload|multipart|exec|spawn|subprocess|Command::new|child_process|eval|deserializ|pickle|unserialize|innerHTML|dangerouslySetInnerHTML|raw_sql|execute\(|query\(|encrypt|decrypt|private_key|sign\(|verify\(|admin|role|permission|authorize|redirect)\b",
    )
});

/// The manifests read whole (cut), the most telling first.
const MANIFESTS: &[&str] = &[
    "Cargo.toml",
    "package.json",
    "requirements.txt",
    "pyproject.toml",
    "go.mod",
    "composer.json",
    "Gemfile",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "docker-compose.yml",
    "docker-compose.yaml",
    "compose.yml",
    "compose.yaml",
    "Dockerfile",
    ".env.example",
    "serverless.yml",
    "vercel.json",
    "netlify.toml",
    "fly.toml",
    "app.yaml",
];

const CODE: &[&str] = &[
    "rs", "ry", "go", "py", "js", "ts", "jsx", "tsx", "mjs", "cjs", "php", "rb", "java", "kt",
    "cs", "scala", "ex", "exs", "swift", "c", "cc", "cpp", "dart", "lua", "gd", "vue", "svelte",
];

/// The files read at most.
const MOST: usize = 8_000;

/// A line with its secret values hidden: what follows `=` or `:` on a line
/// holding a secret, or naming a password, a token or a key.
pub fn masked(line: &str) -> String {
    static NAMED: LazyLock<Regex> = LazyLock::new(|| {
        crate::pattern::fixed(
            r"(?i)(password|passwd|secret|token|api[_-]?key|private[_-]?key|credential)",
        )
    });
    if !secrets::find(line).is_empty() || NAMED.is_match(line) {
        if let Some(at) = line.find(['=', ':']) {
            return format!("{}{} ***", &line[..at], &line[at..=at]);
        }
        return "***".into();
    }
    line.to_owned()
}

/// The routes of a file.
pub fn routes(rel: &Path, text: &str) -> Vec<Route> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.len() > 400 {
            continue;
        }
        for c in ROUTE.captures_iter(line) {
            let groups: Vec<&str> = c.iter().skip(1).flatten().map(|m| m.as_str()).collect();
            let (method, path) = match groups.as_slice() {
                [path] => ("ANY", *path),
                [method, path, ..] => (*method, *path),
                _ => continue,
            };
            let method = match method.to_ascii_uppercase().as_str() {
                m @ ("GET" | "POST" | "PUT" | "PATCH" | "DELETE") => m.to_owned(),
                "HANDLEFUNC" | "HANDLE" | "ROUTE" | "ALL" | "ANY" | "USE" | "REQUEST"
                | "RESOURCE" | "WEBSOCKET" | "WS" | "SSE" => "ANY".to_owned(),
                other => other.to_owned(),
            };
            let path = if path.starts_with('/') {
                path.to_owned()
            } else {
                format!("/{path}")
            };
            out.push(Route {
                method,
                path,
                file: rel.to_path_buf(),
                line: n + 1,
            });
        }
    }
    out
}

/// The path with `/` on every system, as the model and people read it.
fn shown(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Reads the project and writes its brief. Blocks.
pub fn brief(root: &Path, exclude: &Exclude, cancel: &AtomicBool) -> Brief {
    let (files, _) = vyron_filesystem::project::list_files(root, exclude, cancel);
    let mut languages: BTreeMap<String, usize> = BTreeMap::new();
    let mut top: BTreeMap<String, usize> = BTreeMap::new();
    let mut manifests = String::new();
    let mut routes_found = Vec::new();
    let mut places: Vec<(PathBuf, usize, Vec<String>)> = Vec::new();
    let mut read = 0;
    for rel in files.iter().take(MOST) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if rel.components().any(|c| {
            matches!(
                c.as_os_str().to_string_lossy().as_ref(),
                "node_modules" | "target" | "vendor" | "dist" | "build" | ".venv" | "venv"
            )
        }) {
            continue;
        }
        let name = rel
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if rel.components().count() > 1
            && let Some(first) = rel.components().next()
        {
            *top.entry(first.as_os_str().to_string_lossy().into_owned())
                .or_default() += 1;
        }
        let ext = rel
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let depth = rel.components().count();
        if depth <= 2 && MANIFESTS.contains(&name.as_str()) && manifests.len() < 12_000 {
            if let Ok(text) = std::fs::read_to_string(root.join(rel)) {
                manifests.push_str(&format!("\n--- {} ---\n", shown(rel)));
                for line in text.lines().take(80) {
                    manifests.push_str(&masked(line));
                    manifests.push('\n');
                }
            }
            continue;
        }
        if !CODE.contains(&ext.as_str()) {
            continue;
        }
        *languages.entry(ext.clone()).or_default() += 1;
        let Ok(text) = std::fs::read_to_string(root.join(rel)) else {
            continue;
        };
        read += 1;
        if crate::security::in_tests(rel) {
            continue;
        }
        routes_found.extend(routes(rel, &text));
        let mut words: BTreeMap<String, usize> = BTreeMap::new();
        let mut hits = 0;
        for line in text.lines().filter(|l| l.len() < 400) {
            for m in SENSITIVE.find_iter(line) {
                *words.entry(m.as_str().to_lowercase()).or_default() += 1;
                hits += 1;
            }
        }
        if hits > 0 {
            let mut words: Vec<(String, usize)> = words.into_iter().collect();
            words.sort_by_key(|a| std::cmp::Reverse(a.1));
            places.push((
                rel.clone(),
                hits,
                words.into_iter().take(6).map(|(w, _)| w).collect(),
            ));
        }
    }
    places.sort_by_key(|a| std::cmp::Reverse(a.1));
    let mut text = String::new();
    let mut langs: Vec<(String, usize)> = languages.into_iter().collect();
    langs.sort_by_key(|a| std::cmp::Reverse(a.1));
    text.push_str("## Languages (files)\n");
    for (l, n) in langs.iter().take(10) {
        text.push_str(&format!("- {l}: {n}\n"));
    }
    text.push_str("\n## Top folders (files)\n");
    let mut folders: Vec<(String, usize)> = top.into_iter().collect();
    folders.sort_by_key(|a| std::cmp::Reverse(a.1));
    for (f, n) in folders.iter().take(15) {
        text.push_str(&format!("- {f}/: {n}\n"));
    }
    if !manifests.is_empty() {
        text.push_str("\n## Manifests and deployment (secret values masked)\n");
        text.push_str(&manifests);
    }
    if !routes_found.is_empty() {
        text.push_str("\n## Routes served\n");
        for r in routes_found.iter().take(120) {
            text.push_str(&format!(
                "- {} {}  ({}:{})\n",
                r.method,
                r.path,
                shown(&r.file),
                r.line
            ));
        }
    }
    if !places.is_empty() {
        text.push_str(
            "\n## Files touching authentication, sessions, files, the system or crypto\n",
        );
        for (f, n, w) in places.iter().take(25) {
            text.push_str(&format!("- {} ({n}): {}\n", shown(f), w.join(", ")));
        }
    }
    let scan = crate::security::scan(root, exclude, cancel);
    if !scan.findings.is_empty() {
        text.push_str("\n## Security Scanner findings\n");
        for f in scan.findings.iter().filter(|f| !f.in_tests).take(30) {
            text.push_str(&format!(
                "- [{:?}] {} (CWE-{}) {}:{}\n",
                f.rule.severity,
                f.rule.id,
                f.rule.cwe,
                shown(&f.file),
                f.line + 1
            ));
        }
    }
    Brief {
        text,
        files: read,
        sensitive: places.len(),
        routes: routes_found,
    }
}

/// The threats of an answer, from its lines written as
/// `- [S] [high] component — threat — defence (path:line)`.
pub fn parse(answer: &str) -> Vec<Threat> {
    static LINE: LazyLock<Regex> = LazyLock::new(|| {
        crate::pattern::fixed(
            r"(?i)^\s*(?:[-*•]|\d+[.)])?\s*\**\[?\s*([STRIDE])\s*\]?\**\s*[\]:—–-]?\s*\**\[?\s*(critical|high|medium|moderate|low)\s*\]?\**\s*[:—–-]?\s*(.+)$",
        )
    });
    static PLACE: LazyLock<Regex> =
        LazyLock::new(|| crate::pattern::fixed(r"\(?`?([\w./\\@+-]+\.\w+):(\d+)`?\)?\s*\.?\s*$"));
    let mut out = Vec::new();
    for line in answer.lines() {
        let Some(c) = LINE.captures(line) else {
            continue;
        };
        let Some(kind) = c[1].chars().next().and_then(Stride::of) else {
            continue;
        };
        let severity = match c[2].to_ascii_lowercase().as_str() {
            "critical" | "high" => Severity::High,
            "medium" | "moderate" => Severity::Medium,
            _ => Severity::Low,
        };
        let mut rest = c[3].trim().to_owned();
        let found = PLACE.captures(&rest).map(|p| {
            (
                p.get(0).map_or(rest.len(), |m| m.start()),
                PathBuf::from(p[1].replace('\\', "/")),
                p[2].parse().unwrap_or(1),
            )
        });
        let place = found.map(|(at, path, line)| {
            rest.truncate(at);
            (path, line)
        });
        let parts: Vec<String> = rest
            .split(['—', '–'])
            .flat_map(|p| p.split(" - "))
            .map(|p| p.trim().trim_matches('*').trim().to_owned())
            .filter(|p| !p.is_empty())
            .collect();
        let (component, threat, defence) = match parts.as_slice() {
            [] => continue,
            [t] => (String::new(), t.clone(), String::new()),
            [t, d] => (String::new(), t.clone(), d.clone()),
            [c, t, d @ ..] => (c.clone(), t.clone(), d.join(" — ")),
        };
        out.push(Threat {
            kind,
            severity,
            component,
            threat,
            defence,
            place,
        });
    }
    out.sort_by_key(|t| (t.severity, t.kind));
    out
}

/// The threat model as a Markdown document (`THREAT_MODEL.md`).
pub fn markdown(project: &str, threats: &[Threat], date: &str) -> String {
    let mut out = format!(
        "# Threat model — {project}\n\n_STRIDE, {date}. Review it with the team; update it when the design changes._\n\n"
    );
    out.push_str("| | Family | High | Medium | Low |\n|---|---|---|---|---|\n");
    for s in Stride::ALL {
        let n = |sev| {
            threats
                .iter()
                .filter(|t| t.kind == s && t.severity == sev)
                .count()
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            s.letter(),
            s.name(),
            n(Severity::High),
            n(Severity::Medium),
            n(Severity::Low)
        ));
    }
    for s in Stride::ALL {
        let mine: Vec<&Threat> = threats.iter().filter(|t| t.kind == s).collect();
        if mine.is_empty() {
            continue;
        }
        out.push_str(&format!("\n## {} — {}\n\n", s.letter(), s.name()));
        for t in mine {
            let sev = match t.severity {
                Severity::High => "high",
                Severity::Medium => "medium",
                Severity::Low => "low",
            };
            let place = t
                .place
                .as_ref()
                .map(|(p, l)| format!(" (`{}:{l}`)", shown(p)))
                .unwrap_or_default();
            let component = if t.component.is_empty() {
                String::new()
            } else {
                format!("**{}** — ", t.component)
            };
            out.push_str(&format!("- [ ] **{sev}** {component}{}{place}\n", t.threat));
            if !t.defence.is_empty() {
                out.push_str(&format!("  - Defence: {}\n", t.defence));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_routes_of_facile() {
        let code = "app\n  |> on_get(\"/\" home)\n  |> on_post(\"/orders\" make)\n\
                    on_any(app \"/hook\" hook)\n  |> on_ws(\"/chat/:name\" chat)\n\
                    route(app :delete \"/orders/:id\" drop)\n\
                    resource(app \"/api/users\" auth.users)\n";
        let found: Vec<(String, String, usize)> = routes(Path::new("app.ry"), code)
            .into_iter()
            .map(|r| (r.method, r.path, r.line))
            .collect();
        let want = [
            ("GET", "/", 2),
            ("POST", "/orders", 3),
            ("ANY", "/hook", 4),
            ("ANY", "/chat/:name", 5),
            ("DELETE", "/orders/:id", 6),
            ("ANY", "/api/users", 7),
        ];
        assert_eq!(found, want.map(|(m, p, l)| (m.to_owned(), p.to_owned(), l)));
    }

    #[test]
    fn finds_the_routes_of_many_frameworks() {
        let code = "app.get('/users/:id', show)\n\
                    router.post(\"/login\", login)\n\
                    @app.route(\"/admin\")\n\
                    #[post(\"/upload\")]\n\
                    @GetMapping(\"/api/orders\")\n\
                    Route::get('/home', [Home::class, 'index']);\n\
                    http.HandleFunc(\"/health\", health)\n\
                    path('api/items/', views.items),\n";
        let found: Vec<(String, String)> = routes(Path::new("a"), code)
            .into_iter()
            .map(|r| (r.method, r.path))
            .collect();
        let want = [
            ("GET", "/users/:id"),
            ("POST", "/login"),
            ("ANY", "/admin"),
            ("POST", "/upload"),
            ("GET", "/api/orders"),
            ("GET", "/home"),
            ("ANY", "/api/items/"),
        ];
        for (m, p) in want {
            assert!(
                found.iter().any(|(fm, fp)| fm == m && fp == p),
                "{m} {p} in {found:?}"
            );
        }
    }

    #[test]
    fn never_sends_a_secret() {
        let key = format!("{}{}", "AKIA", "Q3EGRTZKXMPN7W2B");
        assert_eq!(masked(&format!("AWS={key}")), "AWS= ***");
        assert_eq!(
            masked("  POSTGRES_PASSWORD: example"),
            "  POSTGRES_PASSWORD: ***"
        );
        assert_eq!(masked("  image: postgres:18"), "  image: postgres:18");
    }

    #[test]
    fn reads_the_threats_of_an_answer() {
        let answer = "Here is the model.\n\
            - [S] [high] Login — passwords can be guessed without limit — rate-limit and lock after 10 tries (src/auth.py:42)\n\
            - **[I]** **[medium]** Logs — tokens written in the logs — redact them\n\
            * [E] [critical] Admin API — any user can call /admin — check the role on every route\n\
            - [X] [high] not a family\n\
            Summary: two things to fix first.";
        let t = parse(answer);
        assert_eq!(t.len(), 3);
        assert_eq!(
            (t[0].kind, t[0].severity, t[0].component.as_str()),
            (Stride::Spoofing, Severity::High, "Login")
        );
        assert_eq!(t[0].defence, "rate-limit and lock after 10 tries");
        assert_eq!(t[0].place, Some((PathBuf::from("src/auth.py"), 42)));
        assert_eq!(t[1].kind, Stride::ElevationOfPrivilege);
        assert_eq!(t[2].kind, Stride::InformationDisclosure);
        let md = markdown("demo", &t, "2026-12-07");
        assert!(md.contains("| S | Spoofing | 1 | 0 | 0 |"));
        assert!(md.contains("`src/auth.py:42`"));
    }

    #[test]
    fn writes_the_brief_of_a_project() {
        let root = std::env::temp_dir().join(format!("vyron-threat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(
            root.join("package.json"),
            "{\"dependencies\": {\"express\": \"^5.2.1\"}}\n",
        )
        .unwrap();
        std::fs::write(
            root.join(".env.example"),
            "DB_PASSWORD=change-me\nPORT=3000\n",
        )
        .unwrap();
        std::fs::write(
            root.join("src/server.js"),
            "app.post('/login', (req, res) => { const token = sign(req.body) })\n",
        )
        .unwrap();
        let b = brief(&root, &Exclude::default(), &AtomicBool::new(false));
        assert_eq!(b.files, 1);
        assert_eq!(b.routes.len(), 1);
        assert!(b.text.contains("- POST /login  (src/server.js:1)"));
        assert!(b.text.contains("express"));
        assert!(b.text.contains("DB_PASSWORD= ***"));
        assert!(!b.text.contains("change-me"));
        assert!(b.text.contains("src/server.js (")); // a sensitive place
        let _ = std::fs::remove_dir_all(&root);
    }
}
