//! Security Scanner: the weaknesses of a project's own code, read line by
//! line with rules for each language (SQL built from strings, shell
//! commands, `eval`, HTML written without escaping, unsafe
//! deserialization, weak hashes and ciphers, certificates not checked,
//! secrets written in clear…). Each rule names its CWE and its category of
//! the OWASP Top 10. A line can be left out with a `nosec`,
//! `nosemgrep`, `NOSONAR` or `vyron-ignore` comment, a whole file with
//! `vyron-ignore-file` in its first lines (as this one: its rules would
//! find themselves).

use crate::secrets;
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_filesystem::exclude::Exclude;

/// How grave a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Exploitable as it is, most often: fix first.
    High,
    /// Dangerous in some conditions.
    Medium,
    /// Worth a look.
    Low,
}

impl Severity {
    /// How much it takes off the score.
    fn weight(self) -> f32 {
        match self {
            Severity::High => 12.0,
            Severity::Medium => 5.0,
            Severity::Low => 1.0,
        }
    }
}

/// The OWASP Top 10 (2021): code and name.
pub const OWASP: [(&str, &str); 10] = [
    ("A01", "Broken Access Control"),
    ("A02", "Cryptographic Failures"),
    ("A03", "Injection"),
    ("A04", "Insecure Design"),
    ("A05", "Security Misconfiguration"),
    ("A06", "Vulnerable and Outdated Components"),
    ("A07", "Identification and Authentication Failures"),
    ("A08", "Software and Data Integrity Failures"),
    ("A09", "Security Logging and Monitoring Failures"),
    ("A10", "Server-Side Request Forgery"),
];

/// A rule: what it looks for, in which files.
#[derive(Debug)]
pub struct Rule {
    /// Its name, used for the texts (`sql_injection`).
    pub id: &'static str,
    /// Its CWE number.
    pub cwe: u32,
    /// Its category of the OWASP Top 10 (`A03`).
    pub owasp: &'static str,
    /// How grave it is.
    pub severity: Severity,
    checks: Vec<(&'static [&'static str], Regex)>,
    /// For a kind of file, what must also be on the line or the few
    /// before it (a shell started, for its `-c`).
    near: Vec<(&'static str, Regex)>,
    unless: Option<Regex>,
}

const PY: &[&str] = &["py", "pyw"];
const JS: &[&str] = &["js", "jsx", "ts", "tsx", "mjs", "cjs", "vue", "svelte"];
const PHP: &[&str] = &["php", "phtml"];
const RB: &[&str] = &["rb", "erb"];
const GO: &[&str] = &["go"];
const RS: &[&str] = &["rs"];
const RY: &[&str] = &["ry"];
const JAVA: &[&str] = &["java", "kt", "kts", "scala", "groovy"];
const CS: &[&str] = &["cs", "vb"];
const TEMPLATES: &[&str] = &[
    "html",
    "htm",
    "vue",
    "svelte",
    "hbs",
    "handlebars",
    "ejs",
    "jinja",
    "jinja2",
    "j2",
    "twig",
    "erb",
    "liquid",
    "njk",
    "mustache",
    "php",
];
const YAML: &[&str] = &["yml", "yaml"];
const DOCKER: &[&str] = &["dockerfile"];
const TF: &[&str] = &["tf", "hcl"];
/// The files that describe machines: compose, manifests, scripts.
const INFRA: &[&str] = &[
    "yml",
    "yaml",
    "tf",
    "hcl",
    "dockerfile",
    "sh",
    "bash",
    "zsh",
    "ksh",
    "ps1",
];
/// Every file read.
const ALL: &[&str] = &[];

/// The rules, compiled once.
pub static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let rule = |id,
                cwe,
                owasp,
                severity,
                checks: &[(&'static [&'static str], &str)],
                unless: Option<&str>| Rule {
        id,
        cwe,
        owasp,
        severity,
        checks: checks
            .iter()
            .map(|(exts, p)| (*exts, crate::pattern::fixed(p)))
            .collect(),
        unless: unless.map(crate::pattern::fixed),
        near: Vec::new(),
    };
    use Severity::{High, Low, Medium};
    const SQL: &str = r"\b(?i:select|insert|update|delete|where)\b";
    vec![
        rule(
            "sql_injection",
            89,
            "A03",
            High,
            &[
                (
                    PY,
                    &format!(
                        r#"\.(execute|executemany|raw|exec_driver_sql|executescript)\s*\(\s*(f["']|["'][^"']*{SQL}[^"']*["']\s*(%|\+|\.format\b))"#
                    ),
                ),
                (
                    JS,
                    &format!(
                        r#"\.(query|execute|raw|exec|run|all|get|prepare|\$queryRawUnsafe|\$executeRawUnsafe|whereRaw)\s*\(\s*(`[^`]*{SQL}[^`]*\$\{{|["'][^"']*{SQL}[^"']*["']\s*\+)"#
                    ),
                ),
                (
                    JAVA,
                    &format!(
                        r#"(createQuery|createNativeQuery|executeQuery|executeUpdate|prepareStatement|execute|queryForList|queryForObject)\s*\(\s*"[^"]*{SQL}[^"]*"\s*\+"#
                    ),
                ),
                (
                    GO,
                    &format!(
                        r#"\.(Query|QueryRow|Exec|QueryContext|QueryRowContext|ExecContext)\s*\(\s*(ctx\s*,\s*)?(fmt\.Sprintf\(|"[^"]*{SQL}[^"]*"\s*\+)"#
                    ),
                ),
                (
                    PHP,
                    &format!(
                        r#"(mysqli_query|mysql_query|pg_query|->query|->exec|->prepare)\s*\(.*["'][^"']*{SQL}[^"']*(\$\w|["']\s*\.\s*\$)"#
                    ),
                ),
                (
                    RS,
                    &format!(
                        r#"(query|query_as|execute|sql_query|query_scalar)\s*\(\s*&?format!\(\s*"[^"]*{SQL}"#
                    ),
                ),
                (
                    RY,
                    &format!(r#"\bdb\.sql\s*\(\s*"[^"]*{SQL}[^"]*(\{{|"\s*\+)"#),
                ),
                (
                    CS,
                    &format!(
                        r#"(new\s+SqlCommand|ExecuteSqlRaw|FromSqlRaw|ExecuteSqlCommand|CommandText\s*=)\s*\(?\s*(\$"[^"]*{SQL}|"[^"]*{SQL}[^"]*"\s*\+)"#
                    ),
                ),
                (
                    RB,
                    &format!(
                        r#"\.(where|find_by_sql|execute|exec_query|select_all)\s*\(?\s*"[^"]*{SQL}?[^"]*#\{{"#
                    ),
                ),
            ],
            None,
        ),
        {
            let mut r = rule(
                "command_injection",
                78,
                "A03",
                High,
                &[
                    (
                        PY,
                        r"\bos\.(system|popen)\s*\(|\bsubprocess\.\w+\(.*shell\s*=\s*True|\bcommands\.getoutput\(",
                    ),
                    (
                        JS,
                        r#"\b(child_process|cp|shell)\.(exec|execSync)\s*\(|\bexecSync\s*\(\s*(`|["'][^"']*["']\s*\+)|(^|[^.\w])exec\s*\(\s*`[^`]*\$\{"#,
                    ),
                    (
                        PHP,
                        r"\b(system|shell_exec|passthru|exec|popen|proc_open)\s*\(.*\$|`[^`]*\$\w+[^`]*`",
                    ),
                    (
                        RB,
                        r#"\b(system|exec|spawn)\s*\(?\s*"[^"]*#\{|%x\(|`[^`]*#\{"#,
                    ),
                    (
                        GO,
                        r#"exec\.Command(Context)?\(\s*(ctx\s*,\s*)?"(sh|bash|zsh|cmd|cmd\.exe|powershell|pwsh)"\s*,\s*"(-c|/c|/C|-Command)""#,
                    ),
                    (
                        RS,
                        r#"\.args?\(\s*(&?\[|vec!\[)?\s*"(-c|/c|/C|-Command)"\s*[,)]\s*(\.args?\(\s*)?(&?format!|&?\w)"#,
                    ),
                    (JAVA, r"Runtime\.getRuntime\(\)\.exec\("),
                    (
                        CS,
                        r#"Process\.Start\(\s*"(cmd|cmd\.exe|powershell|pwsh|/bin/sh|/bin/bash|bash)""#,
                    ),
                ],
                Some(r"->exec\s*\("),
            );
            r.near = vec![(
                "rs",
                crate::pattern::fixed(
                    r#"Command::new\(\s*"(sh|bash|zsh|cmd|cmd\.exe|powershell|pwsh)""#,
                ),
            )];
            r
        },
        rule(
            "code_eval",
            95,
            "A03",
            High,
            &[
                (
                    JS,
                    r#"(^|[^.\w$])eval\s*\(|\bnew\s+Function\s*\(|\bset(Timeout|Interval)\s*\(\s*["'`]"#,
                ),
                (PY, r"(^|[^.\w])(eval|exec)\s*\("),
                (
                    PHP,
                    r#"\beval\s*\(|\bassert\s*\(\s*\$|\bcreate_function\s*\(|preg_replace\s*\(\s*["'].*/e["']"#,
                ),
                (RB, r"(^|[^.\w])eval[\s(]"),
            ],
            Some(r"\bdef\s+(eval|exec)\b|literal_eval|function\s+eval\b"),
        ),
        rule(
            "xss",
            79,
            "A03",
            High,
            &[
                (
                    JS,
                    r"\.(innerHTML|outerHTML)\s*\+?=|\binsertAdjacentHTML\s*\(|\bdocument\.write(ln)?\s*\(|dangerouslySetInnerHTML|\bv-html\s*=|\{@html\s",
                ),
                (
                    TEMPLATES,
                    r"\|\s*safe\b|\{\{\{[^}]|<%-|\|\s*raw\b|\{!!|\bv-html\s*=|\{@html\s|\.html_safe\b|\bautoescape\s+(false|off)",
                ),
                (
                    PY,
                    r#"\bmark_safe\s*\(|\bMarkup\s*\(\s*f["']|\bautoescape\s*=\s*False"#,
                ),
                (GO, r"template\.(HTML|JS|URL|HTMLAttr)\s*\("),
                (RB, r"\.html_safe\b|\braw\s*\("),
                (PHP, r"\b(echo|print)\s+\$_(GET|POST|REQUEST|COOKIE)"),
            ],
            Some(r#"\.(innerHTML|outerHTML)\s*=\s*(""|''|``)\s*;?\s*$"#),
        ),
        rule(
            "deserialization",
            502,
            "A08",
            High,
            &[
                (
                    PY,
                    r"\b(c?[pP]ickle|dill|cloudpickle)\.loads?\s*\(|\bmarshal\.loads?\s*\(|\bshelve\.open\s*\(|\byaml\.(load|unsafe_load|load_all)\s*\(|\bjsonpickle\.decode\s*\(|\btorch\.load\s*\(",
                ),
                (
                    JAVA,
                    r"new\s+ObjectInputStream\s*\(|\bXMLDecoder\s*\(|enableDefaultTyping\s*\(|new\s+XStream\s*\(",
                ),
                (
                    CS,
                    r"\bBinaryFormatter\b|TypeNameHandling\.(All|Auto|Objects|Arrays)|\bLosFormatter\b|\bNetDataContractSerializer\b|\bSoapFormatter\b",
                ),
                (PHP, r"\bunserialize\s*\("),
                (
                    RB,
                    r"\bMarshal\.load\b|\bYAML\.load\s*\(|\bYAML\.unsafe_load\b",
                ),
                (
                    JS,
                    r#"require\(\s*["']node-serialize["']\)|\.unserialize\s*\("#,
                ),
            ],
            Some(r"(Safe|CSafe)Loader|allowed_classes|weights_only\s*=\s*True"),
        ),
        rule(
            "weak_hash",
            328,
            "A02",
            Medium,
            &[
                (
                    PY,
                    r#"\bhashlib\.(md5|sha1)\s*\(|\bhashlib\.new\(\s*["'](md5|sha1)["']"#,
                ),
                (JS, r#"createHash\(\s*["'](md5|sha1)["']"#),
                (JAVA, r#"MessageDigest\.getInstance\(\s*"(MD5|SHA-?1)""#),
                (GO, r"\b(md5|sha1)\.(New|Sum)\("),
                (PHP, r"\b(md5|sha1)\s*\(\s*\$\w*(pass|pwd|secret|token)"),
                (RS, r"\bMd5::new\b|\bSha1::new\b|\bmd5::compute\s*\("),
                (
                    CS,
                    r"\b(MD5|SHA1)\.Create\(\)|new\s+(MD5CryptoServiceProvider|SHA1Managed|SHA1CryptoServiceProvider)\b",
                ),
                (RB, r"Digest::(MD5|SHA1)\b"),
            ],
            Some(r"usedforsecurity\s*=\s*False"),
        ),
        rule(
            "weak_cipher",
            327,
            "A02",
            High,
            &[(
                ALL,
                r#"\bAES\.MODE_ECB\b|"AES/ECB|["']aes-\d+-ecb["']|\bDES\.new\s*\(|\bDESede\b|"DES/|\bARC4\.new\s*\(|\bRC4\b|Cipher\.getInstance\(\s*"(AES|DES)"\s*\)|\bcreateCipher\s*\(|\bBlowfish\.new\s*\("#,
            )],
            None,
        ),
        rule(
            "insecure_random",
            338,
            "A02",
            Medium,
            &[
                (
                    JS,
                    r"(?i)(token|secret|passw|salt|nonce|otp|session|api_?key|reset|csrf).*\bMath\.random\s*\(|\bMath\.random\s*\(.*(?i:token|secret|passw|salt|nonce|otp|session|csrf)",
                ),
                (
                    PY,
                    r"(?i)(token|secret|passw|salt|nonce|otp|session|api_?key|csrf).*\brandom\.(random|randint|choice|choices|getrandbits|randrange|sample)\s*\(|\brandom\.(random|randint|choice|choices|getrandbits|randrange|sample)\s*\(.*(?i:token|secret|passw|salt|nonce|otp|csrf)",
                ),
                (
                    JAVA,
                    r"(?i)(token|secret|passw|salt|nonce|otp|session|csrf).*new\s+Random\s*\(",
                ),
                (
                    PHP,
                    r"(?i)(token|secret|passw|salt|nonce|otp|session|csrf).*\b(rand|mt_rand|uniqid)\s*\(",
                ),
            ],
            None,
        ),
        rule(
            "tls_unchecked",
            295,
            "A07",
            High,
            &[(
                ALL,
                r#"\bverify\s*=\s*False\b|rejectUnauthorized\s*:\s*false|NODE_TLS_REJECT_UNAUTHORIZED["']?\s*[\]=:]\s*["']?0|InsecureSkipVerify\s*:\s*true|danger_accept_invalid_(certs|hostnames)\s*\(\s*true|CURLOPT_SSL_VERIFY(PEER|HOST)\s*,\s*(false|0)\b|_create_unverified_context|ssl\._create_default_https_context\s*=|\bCERT_NONE\b|check_hostname\s*=\s*False|ServerCertificateValidationCallback\s*[+]?=.*=>\s*true|\bcurl\s+(.*\s)?(-k|--insecure)\b|--no-check-certificate|strict-ssl\s*[=:]\s*false|TrustAllCerts|ALLOW_ALL_HOSTNAME_VERIFIER|NoopHostnameVerifier"#,
            )],
            None,
        ),
        rule(
            "debug_on",
            489,
            "A05",
            Medium,
            &[
                (PY, r"^\s*DEBUG\s*=\s*True\b|\.run\(.*\bdebug\s*=\s*True"),
                (
                    &["env"],
                    r"^\s*(FLASK_DEBUG|DJANGO_DEBUG|APP_DEBUG|DEBUG)\s*=\s*['\x22]?(1|true|True|TRUE)\b",
                ),
                (
                    PHP,
                    r#"ini_set\(\s*["']display_errors["']\s*,\s*["']?(1|on|On|true)"#,
                ),
            ],
            None,
        ),
        rule(
            "cors_any",
            942,
            "A05",
            Medium,
            &[(
                ALL,
                r#"Access-Control-Allow-Origin["']?\s*[,:]\s*["']\*|\borigin\s*:\s*["']\*["']|allow_origins\s*=\s*\[\s*["']\*["']|CORS_ORIGIN_ALLOW_ALL\s*=\s*True|CORS_ALLOW_ALL_ORIGINS\s*=\s*True|AllowAnyOrigin\s*\(\)|add_header\s+Access-Control-Allow-Origin\s+["']?\*|\bapp\.use\(\s*cors\(\s*\)\s*\)|AllowedOrigins:\s*\[\]string\{\s*"\*""#,
            )],
            None,
        ),
        rule(
            "jwt_unchecked",
            347,
            "A07",
            High,
            &[
                (
                    ALL,
                    r#"(?i)algorithms\s*=\s*\[\s*["']none["']|["']alg["']\s*:\s*["']none["']|["']?verify_signature["']?\s*:\s*False|jwt\.decode\(.*verify\s*=\s*False|ignoreExpiration\s*:\s*true|dangerous_insecure_decode|insecure_decode\s*\(|ParseUnverified\s*\(|SigningMethodNone|validate_exp\s*=\s*false|ValidateLifetime\s*=\s*false|ValidateIssuerSigningKey\s*=\s*false|RequireSignedTokens\s*=\s*false"#,
                ),
                (JS, r"\bjwt\.decode\s*\("),
            ],
            None,
        ),
        rule(
            "path_traversal",
            22,
            "A01",
            High,
            &[
                (
                    PY,
                    r"\b(open|send_file|send_from_directory|FileResponse|os\.remove|shutil\.\w+)\s*\(.*request\.(args|form|GET|POST|values|files|json|query_params|path_params)|os\.path\.join\(.*request\.(args|form|GET|POST|values|query_params)",
                ),
                (
                    JS,
                    r"\b(sendFile|readFile|readFileSync|createReadStream|unlink|unlinkSync|writeFile|writeFileSync|download|rm|rmSync)\s*\(.*req\.(query|params|body)|path\.(join|resolve)\(.*req\.(query|params|body)",
                ),
                (
                    PHP,
                    r"\b(include|require|include_once|require_once|file_get_contents|fopen|readfile|unlink|file_put_contents)\b\s*\(?.*\$_(GET|POST|REQUEST|COOKIE)",
                ),
                (
                    GO,
                    r"(os\.Open|os\.ReadFile|ioutil\.ReadFile|http\.ServeFile|os\.Remove)\(.*r\.(URL\.Query|FormValue|PathValue)",
                ),
                (
                    JAVA,
                    r"new\s+File(InputStream)?\(.*(getParameter|@PathVariable|@RequestParam)",
                ),
            ],
            None,
        ),
        rule(
            "ssrf",
            918,
            "A10",
            High,
            &[
                (
                    PY,
                    r"\b(requests|httpx)\.(get|post|put|delete|head|request|patch)\s*\(.*request\.(args|form|GET|POST|json|values|query_params)|urlopen\(.*request\.(args|GET|POST|form)",
                ),
                (
                    JS,
                    r"\b(fetch|axios(\.\w+)?|got(\.\w+)?|needle|superagent\.\w+|https?\.get)\s*\(.*req\.(query|params|body)",
                ),
                (
                    GO,
                    r"http\.(Get|Post|Head)\(.*r\.(URL\.Query|FormValue|PathValue)",
                ),
                (
                    PHP,
                    r"\b(curl_init|curl_setopt\s*\(.*CURLOPT_URL|get_headers)\s*\(?.*\$_(GET|POST|REQUEST)",
                ),
                (JAVA, r"new\s+URL\(.*(getParameter|@RequestParam)"),
            ],
            None,
        ),
        rule(
            "open_redirect",
            601,
            "A01",
            Medium,
            &[
                (
                    PY,
                    r"\b(redirect|HttpResponseRedirect|RedirectResponse)\s*\(.*request\.(args|GET|POST|form|values|query_params)",
                ),
                (
                    JS,
                    r"\.redirect\s*\(.*req\.(query|params|body)|\blocation(\.href)?\s*=.*(location\.(search|hash)|URLSearchParams|searchParams\.get)",
                ),
                (PHP, r#"header\s*\(\s*["']Location:.*\$_(GET|POST|REQUEST)"#),
                (GO, r"http\.Redirect\(.*r\.(URL\.Query|FormValue)"),
                (JAVA, r#"sendRedirect\(.*getParameter|"redirect:"\s*\+"#),
            ],
            None,
        ),
        rule(
            "xxe",
            611,
            "A05",
            High,
            &[(
                ALL,
                r"resolve_entities\s*=\s*True|\bLIBXML_NOENT\b|libxml_disable_entity_loader\s*\(\s*false|IS_SUPPORTING_EXTERNAL_ENTITIES\s*,\s*true|setExpandEntityReferences\s*\(\s*true|DtdProcessing\s*=\s*DtdProcessing\.Parse|XmlResolver\s*=\s*new\s+XmlUrlResolver|\bnoent\s*:\s*true",
            )],
            None,
        ),
        rule(
            "cookie_flags",
            614,
            "A05",
            Medium,
            &[(
                ALL,
                r#"(?i)\b(SESSION_COOKIE_SECURE|CSRF_COOKIE_SECURE|SESSION_COOKIE_HTTPONLY)\s*=\s*False|\bhttpOnly\s*:\s*false|cookie.*\bsecure\s*:\s*false|\bsecure\s*:\s*false.*cookie|\bsameSite\s*:\s*["']?none|\bsamesite\s*=\s*["']none["']|set_cookie\(.*\b(httponly|secure)\s*=\s*False|\.setHttpOnly\(\s*false|\.setSecure\(\s*false|HttpOnly\s*=\s*false|session\.cookie_(httponly|secure)\s*=\s*(0|off|false)"#,
            )],
            None,
        ),
        rule(
            "csrf_off",
            352,
            "A01",
            Medium,
            &[(
                ALL,
                r"@csrf_exempt\b|csrf\(\)\.disable\(\)|\.csrf\(\s*\w+\s*->\s*\w+\.disable\(\)\s*\)|csrf\(\s*AbstractHttpConfigurer::disable\s*\)|WTF_CSRF_ENABLED\s*=\s*False|skip_before_action\s+:verify_authenticity_token|protect_from_forgery\s+.*with:\s*:null_session|\[IgnoreAntiforgeryToken\]|\bcsrf\s*:\s*false\b",
            )],
            None,
        ),
        rule(
            "secret_logged",
            532,
            "A09",
            Low,
            &[(
                ALL,
                r"(?i)\b(console\.(log|info|debug|warn|error)|log(ger)?\.(info|debug|warn|warning|error|trace)|logging\.\w+|System\.out\.print\w*|fmt\.Print\w*|print|puts|error_log|tracing::\w+!|(debug|info|warn|trace)!)\s*\(.*[^\w\x22'](password|passwd|secret|api_?key|access_?token|auth_?token|private_?key|credit_?card|cvv)\b\s*[),+%]",
            )],
            Some(r"(?i)\*\*\*|redact|mask|\blen\(|\.length\b"),
        ),
        rule(
            "pipe_to_shell",
            494,
            "A08",
            High,
            &[(
                ALL,
                r"\b(curl|wget)\s[^|#\n]*\|\s*(sudo\s+)?(ba|z|da)?sh\b|\biwr\s.*\|\s*iex\b|Invoke-Expression.*DownloadString|\bIEX\s*\(.*DownloadString",
            )],
            None,
        ),
        rule(
            "docker_unpinned",
            1104,
            "A06",
            Low,
            &[(DOCKER, r"(?i)^\s*FROM\s+\S+:latest\b|^\s*ADD\s+https?://")],
            None,
        ),
        rule(
            "docker_root",
            250,
            "A05",
            Medium,
            &[(DOCKER, r"(?i)^\s*USER\s+(root|0)(:\S+)?\s*$")],
            None,
        ),
        rule(
            "world_writable",
            732,
            "A01",
            Medium,
            &[(
                ALL,
                r"\bchmod\s+(-R\s+)?(0?777|a\+rwx|o\+w)\b|chmod(Sync)?\(.*\b0o?777\b|os\.chmod\(.*\b0o?777\b|set_permissions\(.*from_mode\(\s*0o777",
            )],
            None,
        ),
        rule(
            "actions_injection",
            78,
            "A03",
            High,
            &[(
                YAML,
                r"\$\{\{\s*github\.(event\.(issue\.(title|body)|pull_request\.(title|body|head\.ref|head\.label)|comment\.body|review\.body|review_comment\.body|discussion\.(title|body)|head_commit\.(message|author\.(email|name))|commits\[?\S*\]?\.message|pages\S*page_name)|head_ref)\b",
            )],
            Some(r"^\s*-?\s*([A-Za-z_][A-Za-z0-9_-]*)\s*:\s*\$\{\{|^\s*-?\s*if\s*:"),
        ),
        rule(
            "untrusted_trigger",
            829,
            "A08",
            Medium,
            &[(YAML, r"^\s*(on:\s*\[?.*)?\bpull_request_target\b")],
            None,
        ),
        rule(
            "container_privileged",
            250,
            "A05",
            High,
            &[
                (YAML, r#"^\s*-?\s*privileged:\s*["']?true\b"#),
                (TF, r"\bprivileged\s*=\s*true\b"),
                (INFRA, r"\bdocker\s+(run|create)\b.*\s--privileged\b"),
            ],
            None,
        ),
        rule(
            "docker_socket",
            250,
            "A01",
            High,
            &[(INFRA, r"/var/run/docker\.sock\b")],
            None,
        ),
        rule(
            "host_namespace",
            668,
            "A05",
            Medium,
            &[
                (
                    YAML,
                    r#"^\s*-?\s*(hostNetwork|hostPID|hostIPC):\s*true\b|^\s*-?\s*(network_mode|pid|ipc):\s*["']?host\b"#,
                ),
                (INFRA, r"\s--(network|net|pid|ipc)[= ]host\b"),
            ],
            None,
        ),
        rule(
            "privilege_escalation",
            269,
            "A05",
            Medium,
            &[
                (
                    YAML,
                    r#"^\s*-?\s*(allowPrivilegeEscalation:\s*true\b|runAsNonRoot:\s*false\b|runAsUser:\s*0\s*$|user:\s*["']?(root|0)(:\w+)?["']?\s*$)|\b(SYS_ADMIN|SYS_PTRACE|SYS_MODULE)\b"#,
                ),
                (
                    INFRA,
                    r"--cap-add[= ](SYS_ADMIN|SYS_PTRACE|SYS_MODULE|ALL)\b",
                ),
            ],
            None,
        ),
        rule(
            "database_port_public",
            668,
            "A05",
            Medium,
            &[(
                YAML,
                r#"^\s*-\s*["']?(0\.0\.0\.0:)?(3306|5432|27017|6379|9200|1433|5984|11211|9042|7474|8086|1521):\d+"#,
            )],
            None,
        ),
        rule(
            "image_unpinned",
            1104,
            "A06",
            Low,
            &[(
                YAML,
                r#"^\s*-?\s*image:\s*["']?([^\s"'#]+:latest|[a-z0-9][a-z0-9._/-]*)["']?\s*$"#,
            )],
            None,
        ),
        {
            let mut r = rule(
                "open_ingress",
                284,
                "A01",
                High,
                &[(
                    TF,
                    r#"\b(cidr_blocks|source_ranges)\s*=\s*\[[^\]]*"(0\.0\.0\.0/0|::/0)"|\bsource_address_prefix(es)?\s*=\s*\[?\s*"(\*|0\.0\.0\.0/0|Internet|Any)""#,
                )],
                None,
            );
            let inbound = crate::pattern::fixed(r"(?i)ingress|inbound|google_compute_firewall");
            r.near = TF.iter().map(|kind| (*kind, inbound.clone())).collect();
            r
        },
        rule(
            "public_storage",
            284,
            "A01",
            High,
            &[
                (
                    TF,
                    r#"\bacl\s*=\s*"(public-read|public-read-write|authenticated-read)"|\b(block_public_acls|block_public_policy|ignore_public_acls|restrict_public_buckets)\s*=\s*false\b|\bpublicly_accessible\s*=\s*true\b|\ballow_(nested_items_to_be_public|blob_public_access)\s*=\s*true\b"#,
                ),
                (
                    YAML,
                    r"\bAccessControl:\s*PublicRead(Write)?\b|\bPubliclyAccessible:\s*true\b",
                ),
            ],
            None,
        ),
        rule(
            "storage_unencrypted",
            311,
            "A02",
            Medium,
            &[
                (
                    TF,
                    r#"\b(encrypted|storage_encrypted|encryption_enabled|enable_encryption|at_rest_encryption_enabled|transit_encryption_enabled|https_only|enable_https_traffic_only)\s*=\s*false\b|\bmin_tls_version\s*=\s*"(TLS1_0|TLS1_1|1\.0|1\.1)""#,
                ),
                (YAML, r"\b(StorageEncrypted|Encrypted):\s*false\b"),
            ],
            None,
        ),
        rule(
            "plain_password",
            259,
            "A07",
            High,
            &[
                (
                    YAML,
                    r#"^\s*-?\s*["']?[A-Z0-9_]*(PASSWORD|PASSWD|_SECRET|_TOKEN|API_KEY)["']?\s*[:=]\s*["']?[^\s"'$<{|>][^\s"']*["']?\s*$"#,
                ),
                (
                    TF,
                    r#"\b(password|master_password|admin_password|administrator_login_password|root_password)\s*=\s*"[^"$]+""#,
                ),
            ],
            Some(r"\$\{|\{\{|_FILE\b|secretKeyRef|valueFrom|\bvar\.|\b(true|false|null)\s*$"),
        ),
        rule(
            "actions_write_all",
            250,
            "A01",
            Medium,
            &[(YAML, r#"^\s*permissions:\s*["']?write-all\b"#)],
            None,
        ),
        rule(
            "actions_unpinned",
            829,
            "A08",
            Low,
            &[(YAML, r#"^\s*-?\s*uses:\s*["']?[\w.-]+/[\w./-]+@[\w.-]+"#)],
            Some(r#"uses:\s*["']?(actions|github)/|@[0-9a-f]{40}\b"#),
        ),
        rule(
            "actions_secret_echo",
            532,
            "A09",
            Medium,
            &[(
                YAML,
                r"\b(echo|printf|cat|Write-Host|Write-Output)\b[^#]*\$\{\{\s*secrets\.",
            )],
            Some(r"--password-stdin|>>\s*\x22?\$GITHUB_(ENV|OUTPUT)|::add-mask::"),
        ),
        rule(
            "untrusted_checkout",
            829,
            "A08",
            High,
            &[(
                YAML,
                r"\bref:\s*[\x22']?\$\{\{\s*github\.(event\.pull_request\.head\.(sha|ref)|head_ref)\b|refs/pull/\$\{\{\s*github\.event\.(pull_request\.)?number",
            )],
            None,
        ),
        rule("hardcoded_secret", 798, "A07", High, &[], None),
    ]
});

/// The rule of this name.
pub fn rule(id: &str) -> Option<&'static Rule> {
    RULES.iter().find(|r| r.id == id)
}

/// The kind of a file, as the rules know it: its extension, or
/// `dockerfile`, or `env`.
pub fn kind_of(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if name == "dockerfile"
        || name.starts_with("dockerfile.")
        || name.ends_with(".dockerfile")
        || name == "containerfile"
    {
        return "dockerfile".into();
    }
    if name == ".env" || name.starts_with(".env.") || name.ends_with(".env") {
        return "env".into();
    }
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// The files the scanner reads.
fn readable(kind: &str) -> bool {
    matches!(
        kind,
        "py" | "pyw"
            | "js"
            | "jsx"
            | "ts"
            | "tsx"
            | "mjs"
            | "cjs"
            | "vue"
            | "svelte"
            | "php"
            | "phtml"
            | "rb"
            | "erb"
            | "go"
            | "rs"
            | "ry"
            | "java"
            | "kt"
            | "kts"
            | "scala"
            | "groovy"
            | "cs"
            | "vb"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "hpp"
            | "swift"
            | "sh"
            | "bash"
            | "zsh"
            | "ksh"
            | "ps1"
            | "html"
            | "htm"
            | "hbs"
            | "handlebars"
            | "ejs"
            | "jinja"
            | "jinja2"
            | "j2"
            | "twig"
            | "liquid"
            | "njk"
            | "mustache"
            | "yml"
            | "yaml"
            | "toml"
            | "ini"
            | "cfg"
            | "conf"
            | "properties"
            | "xml"
            | "tf"
            | "hcl"
            | "dockerfile"
            | "env"
    )
}

/// A comment line, left out (the rules look at code).
fn comment(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("//")
        || t.starts_with("/*")
        || t.starts_with("* ")
        || t == "*"
        || t.starts_with("<!--")
        || t.starts_with("--")
        || (t.starts_with('#') && !t.starts_with("#!") && !t.starts_with("#["))
}

/// Whether a line asks to be left out.
fn ignored(line: &str) -> bool {
    line.contains("nosec")
        || line.contains("nosemgrep")
        || line.contains("NOSONAR")
        || line.contains("vyron-ignore")
}

/// Whether a file is a test, an example or a fixture: its findings count
/// for less.
pub fn in_tests(rel: &Path) -> bool {
    let s = rel.to_string_lossy().replace('\\', "/").to_lowercase();
    s.split('/').any(|part| {
        matches!(
            part,
            "test"
                | "tests"
                | "spec"
                | "specs"
                | "__tests__"
                | "fixtures"
                | "examples"
                | "example"
                | "testdata"
                | "mocks"
        )
    }) || s.contains(".test.")
        || s.contains(".spec.")
        || s.ends_with("_test.go")
        || s.ends_with("_test.py")
        || s.rsplit('/').next().is_some_and(|name| {
            (name.ends_with(".py") && name.starts_with("test_"))
                || crate::secrets::TESTS_BESIDE.contains(&name)
        })
}

/// What a rule found on a line: the rule and the column.
pub fn check_line(kind: &str, line: &str, before: &[&str]) -> Vec<(&'static Rule, usize)> {
    let mut out: Vec<(&'static Rule, usize)> = Vec::new();
    if comment(line) || line.len() > 1000 {
        return out;
    }
    for rule in RULES.iter() {
        for (exts, re) in &rule.checks {
            if !exts.is_empty() && !exts.contains(&kind) {
                continue;
            }
            if let Some(m) = re.find(line) {
                if rule.unless.as_ref().is_some_and(|u| u.is_match(line)) {
                    break;
                }
                let far = rule.near.iter().any(|(k, near)| {
                    *k == kind && !near.is_match(line) && !before.iter().any(|b| near.is_match(b))
                });
                if far {
                    break;
                }
                let column = line[..m.start()].chars().count()
                    + line[m.start()..m.end()]
                        .chars()
                        .take_while(|c| !c.is_alphanumeric() && *c != '`' && *c != '$')
                        .count();
                out.push((rule, column));
                break;
            }
        }
    }
    out
}

/// A weakness found in the code.
#[derive(Debug, Clone)]
pub struct Finding {
    /// The rule that found it.
    pub rule: &'static Rule,
    /// The file, relative to the root.
    pub file: PathBuf,
    /// The line, from 0.
    pub line: usize,
    /// The column, in characters.
    pub column: usize,
    /// The line, trimmed and cut (a secret is shown only by its start).
    pub context: String,
    /// Whether the file is a test, an example or a fixture.
    pub in_tests: bool,
}

/// What the scanner found in a project.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// The findings, the gravest first, then by file and line.
    pub findings: Vec<Finding>,
    /// How many files were read.
    pub files: usize,
    /// How many lines asked to be left out.
    pub ignored: usize,
    /// Whether some files were left out (too many).
    pub cut: bool,
}

impl Report {
    /// How many findings of a severity.
    pub fn count(&self, severity: Severity) -> usize {
        self.findings
            .iter()
            .filter(|f| f.rule.severity == severity)
            .count()
    }

    /// How many findings in a category of the OWASP Top 10.
    pub fn in_category(&self, owasp: &str) -> usize {
        self.findings
            .iter()
            .filter(|f| f.rule.owasp == owasp)
            .count()
    }

    /// The score, from 0 to 100: each finding takes off by its gravity
    /// (a quarter in tests), and the second of a rule half as much as the
    /// first, the third a third: many of one rule weigh less than many
    /// different ones.
    pub fn score(&self) -> u32 {
        let mut lost = 0.0f32;
        let mut seen: Vec<(&str, usize)> = Vec::new();
        for f in &self.findings {
            let n = match seen.iter_mut().find(|(id, _)| *id == f.rule.id) {
                Some(e) => {
                    e.1 += 1;
                    e.1
                }
                None => {
                    seen.push((f.rule.id, 1));
                    1
                }
            };
            let mut w = f.rule.severity.weight() / n as f32;
            if f.in_tests {
                w /= 4.0;
            }
            lost += w;
        }
        (100.0 - lost).clamp(0.0, 100.0).round() as u32
    }

    /// The grade of a score: A to F.
    pub fn grade(score: u32) -> char {
        match score {
            90.. => 'A',
            75..=89 => 'B',
            60..=74 => 'C',
            40..=59 => 'D',
            _ => 'F',
        }
    }

    /// The report in SARIF 2.1.0, the format code scanning tools read
    /// (GitHub, GitLab, Azure DevOps).
    pub fn sarif(&self, title: impl Fn(&str) -> String) -> String {
        let rules: Vec<serde_json::Value> = RULES
            .iter()
            .filter(|r| self.findings.iter().any(|f| f.rule.id == r.id))
            .map(|r| {
                serde_json::json!({
                    "id": r.id,
                    "name": r.id,
                    "shortDescription": { "text": title(r.id) },
                    "helpUri": format!("https://cwe.mitre.org/data/definitions/{}.html", r.cwe),
                    "properties": {
                        "tags": ["security", format!("CWE-{}", r.cwe), format!("OWASP-{}", r.owasp)],
                        "security-severity": match r.severity {
                            Severity::High => "8.0",
                            Severity::Medium => "5.5",
                            Severity::Low => "3.0",
                        }
                    }
                })
            })
            .collect();
        let results: Vec<serde_json::Value> = self
            .findings
            .iter()
            .map(|f| {
                serde_json::json!({
                    "ruleId": f.rule.id,
                    "level": match f.rule.severity {
                        Severity::High => "error",
                        Severity::Medium => "warning",
                        Severity::Low => "note",
                    },
                    "message": { "text": title(f.rule.id) },
                    "locations": [{
                        "physicalLocation": {
                            "artifactLocation": { "uri": f.file.to_string_lossy().replace('\\', "/") },
                            "region": { "startLine": f.line + 1, "startColumn": f.column + 1 }
                        }
                    }]
                })
            })
            .collect();
        let doc = serde_json::json!({
            "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
            "version": "2.1.0",
            "runs": [{
                "tool": { "driver": {
                    "name": "VYRON Security Scanner",
                    "informationUri": "https://github.com/maxlestage/VYRON",
                    "rules": rules
                }},
                "results": results
            }]
        });
        serde_json::to_string_pretty(&doc).unwrap_or_default()
    }
}

/// The most files read.
const MOST_FILES: usize = 30_000;

/// The largest file read.
const LARGEST: u64 = 1024 * 1024;

/// Folders written by tools.
const NEVER_READ: &[&str] = &[
    ".git",
    "node_modules",
    ".venv",
    "venv",
    "__pycache__",
    "vendor",
    "target",
    "dist",
    "build",
    ".next",
    ".nuxt",
];

/// Reads a text, as one file of a project.
pub fn check_text(rel: &Path, text: &str) -> (Vec<Finding>, usize) {
    let kind = kind_of(rel);
    let mut tests = in_tests(rel);
    let mut out = Vec::new();
    let mut skipped = 0;
    // A file can leave itself out whole, in its first lines.
    if text
        .lines()
        .take(12)
        .any(|l| l.contains("vyron-ignore-file"))
    {
        return (out, 0);
    }
    // In the table of rules (a test checks it): without it, no secret found.
    let secret_rule = rule("hardcoded_secret");
    let lines: Vec<&str> = text.lines().collect();
    let target = text.contains("pull_request_target");
    for (n, line) in lines.iter().copied().enumerate() {
        // In Rust, the tests live in a module at the end of the file.
        if kind == "rs"
            && line.trim() == "#[cfg(test)]"
            && lines
                .get(n + 1)
                .is_some_and(|next| next.trim_start().starts_with("mod "))
        {
            tests = true;
        }
        let mut found = check_line(&kind, line, &lines[n.saturating_sub(4)..n]);
        let secrets = if comment(line) {
            Vec::new()
        } else {
            secrets::find(line)
        };
        // A checkout of the PR is only grave in a pull_request_target
        // workflow; a password already found as a secret is told once.
        found.retain(|(r, _)| {
            (r.id != "untrusted_checkout" || target)
                && (r.id != "plain_password" || secrets.is_empty())
        });
        if found.is_empty() && secrets.is_empty() {
            continue;
        }
        if ignored(line) {
            skipped += 1;
            continue;
        }
        let context: String = line.trim().chars().take(240).collect();
        for (rule, column) in found {
            out.push(Finding {
                rule,
                file: rel.to_path_buf(),
                line: n,
                column,
                context: context.clone(),
                in_tests: tests,
            });
        }
        if let (Some(s), Some(secret_rule)) = (secrets.first(), secret_rule) {
            let column = line[..s.column.min(line.len())].chars().count();
            // The secret is never shown whole.
            let before: String = line[..s.column.min(line.len())]
                .trim_start()
                .chars()
                .take(120)
                .collect();
            out.push(Finding {
                rule: secret_rule,
                file: rel.to_path_buf(),
                line: n,
                column,
                context: format!("{before}{}", s.preview),
                in_tests: tests,
            });
        }
    }
    (out, skipped)
}

/// Reads the code of the project. Blocks.
pub fn scan(root: &Path, exclude: &Exclude, cancel: &AtomicBool) -> Report {
    let (files, mut cut) = vyron_filesystem::project::list_files(root, exclude, cancel);
    let mut report = Report::default();
    if files.len() > MOST_FILES {
        cut = true;
    }
    for rel in files.iter().take(MOST_FILES) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if rel
            .components()
            .any(|c| NEVER_READ.contains(&c.as_os_str().to_string_lossy().as_ref()))
        {
            continue;
        }
        let kind = kind_of(rel);
        let name = rel.to_string_lossy();
        if !readable(&kind) || name.ends_with(".min.js") || name.ends_with(".bundle.js") {
            continue;
        }
        let path = root.join(rel);
        if std::fs::metadata(&path).map_or(true, |m| m.len() > LARGEST) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        report.files += 1;
        let (found, skipped) = check_text(rel, &text);
        report.findings.extend(found);
        report.ignored += skipped;
    }
    report.cut = cut;
    report.findings.sort_by(|a, b| {
        a.in_tests
            .cmp(&b.in_tests)
            .then(a.rule.severity.cmp(&b.rule.severity))
            .then(a.file.cmp(&b.file))
            .then(a.line.cmp(&b.line))
    });
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rule_compiles_and_the_secret_rule_is_one() {
        // The rules are compiled whole the first time one is asked for.
        assert!(rule("hardcoded_secret").is_some());
    }

    fn ids(kind: &str, line: &str) -> Vec<&'static str> {
        check_line(kind, line, &[])
            .iter()
            .map(|(r, _)| r.id)
            .collect()
    }

    #[test]
    fn every_rule_compiles_and_has_a_category() {
        assert!(RULES.len() > 20);
        for r in RULES.iter() {
            assert!(OWASP.iter().any(|(code, _)| *code == r.owasp), "{}", r.id);
        }
    }

    #[test]
    fn finds_injections() {
        assert_eq!(
            ids(
                "py",
                r#"cur.execute(f"SELECT * FROM users WHERE id = {uid}")"#
            ),
            ["sql_injection"]
        );
        assert_eq!(
            ids(
                "py",
                r#"cur.execute("SELECT * FROM users WHERE id = %s" % uid)"#
            ),
            ["sql_injection"]
        );
        assert!(
            ids(
                "py",
                r#"cur.execute("SELECT * FROM users WHERE id = %s", (uid,))"#
            )
            .is_empty()
        );
        assert_eq!(
            ids(
                "ts",
                "await db.query(`SELECT * FROM users WHERE name = '${name}'`)"
            ),
            ["sql_injection"]
        );
        assert!(
            ids(
                "ts",
                "await db.query(`SELECT * FROM users WHERE name = $1`, [name])"
            )
            .is_empty()
        );
        assert_eq!(
            ids(
                "go",
                r#"rows, err := db.Query("SELECT * FROM t WHERE id = " + id)"#
            ),
            ["sql_injection"]
        );
        assert_eq!(
            ids("py", "subprocess.run(cmd, shell=True)"),
            ["command_injection"]
        );
        assert!(ids("py", r#"subprocess.run(["ls", "-l"])"#).is_empty());
        assert_eq!(ids("js", "eval(userInput)"), ["code_eval"]);
        assert!(ids("js", "const m = re.exec(text)").is_empty());
        assert!(ids("py", "value = ast.literal_eval(text)").is_empty());
        assert_eq!(ids("php", "$pdo->exec($sql);"), Vec::<&str>::new());
    }

    #[test]
    fn finds_what_web_pages_get_wrong() {
        assert_eq!(ids("js", "el.innerHTML = comment.body;"), ["xss"]);
        assert!(ids("js", "el.innerHTML = '';").is_empty());
        assert_eq!(ids("html", "<p>{{ bio | safe }}</p>"), ["xss"]);
        assert_eq!(
            ids("py", "app.run(host='0.0.0.0', debug=True)"),
            ["debug_on"]
        );
        assert_eq!(ids("js", "app.use(cors())"), ["cors_any"]);
        assert_eq!(
            ids("py", "requests.get(url, verify=False)"),
            ["tls_unchecked"]
        );
        assert_eq!(
            ids("ts", "const token = Math.random().toString(36).slice(2)"),
            ["insecure_random"]
        );
        assert_eq!(ids("py", "data = yaml.load(text)"), ["deserialization"]);
        assert!(ids("py", "data = yaml.load(text, Loader=yaml.SafeLoader)").is_empty());
        assert_eq!(
            ids("py", "h = hashlib.md5(password.encode())"),
            ["weak_hash"]
        );
        assert!(ids("py", "h = hashlib.md5(data, usedforsecurity=False)").is_empty());
        assert_eq!(
            ids("js", "return res.sendFile(path.join(dir, req.query.name))"),
            ["path_traversal"]
        );
        assert_eq!(ids("js", "const r = await fetch(req.query.url)"), ["ssrf"]);
    }

    #[test]
    fn finds_what_containers_and_clouds_get_wrong() {
        assert_eq!(ids("yml", "    privileged: true"), ["container_privileged"]);
        assert_eq!(
            ids("yml", "      - /var/run/docker.sock:/var/run/docker.sock"),
            ["docker_socket"]
        );
        assert_eq!(ids("yaml", "      hostNetwork: true"), ["host_namespace"]);
        assert_eq!(ids("yml", "    network_mode: host"), ["host_namespace"]);
        assert_eq!(
            ids("yaml", "        allowPrivilegeEscalation: true"),
            ["privilege_escalation"]
        );
        assert_eq!(
            ids("yaml", "        runAsUser: 0"),
            ["privilege_escalation"]
        );
        assert!(ids("yaml", "        runAsUser: 1000").is_empty());
        assert_eq!(
            ids("yml", r#"      - "5432:5432""#),
            ["database_port_public"]
        );
        // Bound to the machine only, it is fine.
        assert!(ids("yml", r#"      - "127.0.0.1:5432:5432""#).is_empty());
        assert_eq!(ids("yml", "    image: postgres:latest"), ["image_unpinned"]);
        assert_eq!(ids("yml", "    image: redis"), ["image_unpinned"]);
        assert!(ids("yml", "    image: postgres:18.1-alpine").is_empty());
        let pw = format!("      POSTGRES_PASSWORD: {}", "example");
        assert_eq!(ids("yml", &pw), ["plain_password"]);
        assert!(ids("yml", "      POSTGRES_PASSWORD: ${DB_PASSWORD}").is_empty());
        assert!(ids("yml", "      POSTGRES_PASSWORD_FILE: /run/secrets/db").is_empty());

        assert_eq!(ids("tf", r#"  acl    = "public-read""#), ["public_storage"]);
        assert_eq!(
            ids("tf", "  storage_encrypted = false"),
            ["storage_unencrypted"]
        );
        assert!(ids("tf", "  storage_encrypted = true").is_empty());

        assert_eq!(ids("yml", "permissions: write-all"), ["actions_write_all"]);
        assert_eq!(
            ids("yml", "      - uses: someone/deploy-action@v2"),
            ["actions_unpinned"]
        );
        assert!(ids("yml", "      - uses: actions/checkout@v6").is_empty());
        let pinned = format!("      - uses: someone/deploy-action@{}", "a".repeat(40));
        assert!(ids("yml", &pinned).is_empty());
        assert_eq!(
            ids("yml", r#"      - run: echo "${{ secrets.TOKEN }}""#),
            ["actions_secret_echo"]
        );
        assert!(
            ids(
                "yml",
                r#"      - run: echo "${{ secrets.TOKEN }}" | docker login --password-stdin"#
            )
            .is_empty()
        );
    }

    #[test]
    fn reads_whole_infrastructure_files() {
        let ingress = "resource \"aws_security_group\" \"web\" {\n  ingress {\n    from_port   = 22\n    to_port     = 22\n    cidr_blocks = [\"0.0.0.0/0\"]\n  }\n  egress {\n    from_port   = 0\n    to_port     = 0\n    protocol    = \"-1\"\n    cidr_blocks = [\"0.0.0.0/0\"]\n  }\n}\n";
        let (found, _) = check_text(Path::new("main.tf"), ingress);
        let ids: Vec<_> = found.iter().map(|f| (f.rule.id, f.line)).collect();
        // Open to the world going in, not going out.
        assert_eq!(ids, [("open_ingress", 4)]);

        let checkout = "on: pull_request_target\njobs:\n  build:\n    steps:\n      - uses: actions/checkout@v6\n        with:\n          ref: ${{ github.event.pull_request.head.sha }}\n";
        let (found, _) = check_text(Path::new(".github/workflows/ci.yml"), checkout);
        let ids: Vec<_> = found.iter().map(|f| f.rule.id).collect();
        assert_eq!(ids, ["untrusted_trigger", "untrusted_checkout"]);
        // With pull_request, the PR's code runs without the secrets.
        let safe = checkout.replace("pull_request_target", "pull_request");
        let (found, _) = check_text(Path::new(".github/workflows/ci.yml"), &safe);
        assert!(found.is_empty());

        // A password both rules see is told once, as a secret.
        let tf = format!("  password = \"{}\"\n", "hunter2hunter2");
        let (found, _) = check_text(Path::new("db.tf"), &tf);
        let ids: Vec<_> = found.iter().map(|f| f.rule.id).collect();
        assert_eq!(ids, ["hardcoded_secret"]);
    }

    #[test]
    fn finds_what_builds_and_workflows_get_wrong() {
        assert_eq!(
            ids("sh", "curl -fsSL https://get.example.com | sudo bash"),
            ["pipe_to_shell"]
        );
        assert_eq!(ids("dockerfile", "FROM node:latest"), ["docker_unpinned"]);
        assert_eq!(ids("dockerfile", "USER root"), ["docker_root"]);
        assert_eq!(
            ids(
                "yml",
                r#"      - run: echo "${{ github.event.issue.title }}""#
            ),
            ["actions_injection"]
        );
        // Through an environment variable, it is the safe way.
        assert!(ids("yml", "          TITLE: ${{ github.event.issue.title }}").is_empty());
        assert!(ids("py", "# eval(x) is never used here").is_empty());
        assert_eq!(
            ids(
                "rs",
                r#"Command::new("sh").arg("-c").arg(format!("ls {dir}"))"#
            ),
            ["command_injection"]
        );
        // The -c of git is not the one of a shell.
        assert!(ids("rs", r#"Command::new("git").args(["-c", &who])"#).is_empty());
        assert!(ids("rs", r#"let mut c = Command::new("sh");"#).is_empty());
    }

    #[test]
    fn reads_the_files_of_rythme() {
        let key = ["sk", "live", "51HcxT2eZvKYlo2C0aBcDeFgHiJkLmNoPq"].join("_");
        let text = format!("# The keys of the shop.\npayment = \"{key}\"\n");
        let dir = std::env::temp_dir().join(format!("vyron-security-ry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("app.ry"), text).unwrap();
        let report = scan(&dir, &Exclude::default(), &AtomicBool::new(false));
        let _ = std::fs::remove_dir_all(&dir);
        let found: Vec<_> = report
            .findings
            .iter()
            .map(|f| (f.rule.id, f.line))
            .collect();
        assert_eq!(found, [("hardcoded_secret", 1)]);

        // SQL written around a value, and with the value beside it.
        assert_eq!(
            ids("ry", r#"db.sql("SELECT * FROM users WHERE id = {id}")"#),
            ["sql_injection"]
        );
        assert_eq!(
            ids("ry", r#"db.sql("SELECT * FROM users WHERE id = " + id)"#),
            ["sql_injection"]
        );
        assert!(ids("ry", r#"db.sql("SELECT * FROM users WHERE id = ?" [id])"#).is_empty());
        assert!(ids("ry", r#"# db.sql("SELECT * FROM users WHERE id = {id}")"#).is_empty());
    }

    #[test]
    fn reads_a_project_and_scores_it() {
        let dir = std::env::temp_dir().join(format!("vyron-security-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        // Made up, and put together here so that no scanner of secrets
        // takes this file for a leak.
        let key = ["sk", "live", "51HcxT2eZvKYlo2C0aBcDeFgHiJkLmNoPq"].join("_");
        std::fs::write(
            dir.join("app.py"),
            format!(
                "import os\nAPI = \"{key}\"\n\ndef run(cmd):\n    os.system(cmd)\n    os.system(cmd)  # nosec\n"
            ),
        )
        .unwrap();
        std::fs::write(dir.join("tests/test_app.py"), "eval(source)\n").unwrap();
        std::fs::write(dir.join("README.md"), "eval(x)\n").unwrap();
        let report = scan(&dir, &Exclude::default(), &AtomicBool::new(false));
        let found: Vec<(&str, usize, bool)> = report
            .findings
            .iter()
            .map(|f| (f.rule.id, f.line, f.in_tests))
            .collect();
        assert_eq!(
            found,
            [
                ("hardcoded_secret", 1, false),
                ("command_injection", 4, false),
                ("code_eval", 0, true)
            ]
        );
        assert_eq!(report.ignored, 1);
        let secret = &report.findings[0];
        assert!(
            !secret.context.contains("aBcDeFgHiJkLmNoPq"),
            "{}",
            secret.context
        );
        assert_eq!(report.score(), 100 - 12 - 12 - 3);
        assert_eq!(Report::grade(report.score()), 'C');
        let sarif: serde_json::Value =
            serde_json::from_str(&report.sarif(|id| id.to_owned())).unwrap();
        assert_eq!(sarif["runs"][0]["results"].as_array().unwrap().len(), 3);
        assert_eq!(
            sarif["runs"][0]["results"][0]["locations"][0]["physicalLocation"]["region"]["startLine"],
            2
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
