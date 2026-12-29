//! The command line of someone who writes an extension: a first one to start
//! from, its commands tried on a file, and its folder made ready to be given.
//! What a command answers goes to the standard output, all the rest beside it.

use std::ffi::OsStr;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use vyron_core::i18n::Locale;
use vyron_core::language::Language;
use vyron_core::process::{Ended, Order, Outputs, Step};
use vyron_extensions::author::{self, Kind};
use vyron_extensions::panel::Item;
use vyron_extensions::{Manifest, Package, Panel, Request, SIGNATURE, Sandbox};
use vyron_platform_core::TaskId;

/// What makes the module of an extension, by the file that says so.
struct Compiler {
    file: &'static str,
    name: &'static str,
    command: &'static str,
    env: &'static [(&'static str, &'static str)],
    /// Where it puts the module; Cargo says it itself.
    module: Option<&'static str>,
}

/// Cargo writes the errors for people, and what it made for programs.
const CARGO: Compiler = Compiler {
    file: "Cargo.toml",
    name: "Cargo",
    command: "cargo build --release --target wasm32-unknown-unknown --message-format=json-render-diagnostics",
    env: &[],
    module: None,
};

/// Go is let to add the SDK to go.mod, the first time.
const GO: Compiler = Compiler {
    file: "go.mod",
    name: "Go",
    command: "go build -buildmode=c-shared -trimpath -ldflags=-s -o build/extension.wasm .",
    env: &[
        ("GOOS", "wasip1"),
        ("GOARCH", "wasm"),
        ("GOFLAGS", "-mod=mod"),
    ],
    module: Some("build/extension.wasm"),
};

/// A first extension in a folder: what to do next.
pub fn create(folder: &Path, kind: Kind) -> Result<String, String> {
    author::create(folder, kind)?;
    let shown = folder.display();
    let (code, command) = match kind {
        Kind::Rythme => ("main.ry", "capitals"),
        Kind::Rust => ("src/lib.rs", "upper"),
        Kind::Go => ("main.go", "upper"),
    };
    Ok(format!(
        "{shown}: an extension that works, to change.\n\
         1. what it is and may do: extension.toml, what it does: {code}\n\
         2. vyron --build-extension {shown}\n\
         3. vyron --try-extension {shown} {command} a-text.txt\n\
         4. in VYRON, Extensions, Install from a folder"
    ))
}

/// Builds the extension of a folder, if there is something to build, and
/// looks at it as when it is installed.
pub fn build(folder: &Path) -> Result<String, String> {
    let sandbox = Sandbox::new();
    let mut by = [&CARGO, &GO].into_iter();
    let package = match by.find(|by| folder.join(by.file).exists()) {
        Some(by) => author::take_module(&sandbox, folder, &compile(folder, by)?)?,
        None => author::look(&sandbox, folder)?,
    };
    let signed = if author::is_badly_signed(&sandbox, folder) {
        "\nits signature is of before: sign it again"
    } else if folder.join(SIGNATURE).exists() {
        ""
    } else {
        "\nnot signed: vyron --sign-extension, once it is finished"
    };
    Ok(format!("{}{signed}", ready(&package)))
}

/// Puts the extension of a folder in a catalog: what to do with it next.
pub fn publish(folder: &Path, catalog: &Path) -> Result<String, String> {
    let package = vyron_extensions::publish::publish(&Sandbox::new(), folder, catalog)?;
    let (m, shown) = (&package.manifest, catalog.display());
    Ok(format!(
        "{} {} is in {shown}: put this folder on a website\n\
         whoever wants it adds the address of this folder in VYRON, in Extensions",
        m.name, m.version
    ))
}

/// Takes an extension back from a catalog: what to do with it next.
pub fn withdraw(id: &str, catalog: &Path, why: &str) -> Result<String, String> {
    let (name, version) = vyron_extensions::publish::withdraw(id, catalog, why)?;
    let (shown, files) = (catalog.display(), catalog.join(id));
    Ok(format!(
        "{name} {version} is taken back from {shown}: put this folder on your website again\n\
         whoever has it, or one before, is told why; its files are still in {}",
        files.display()
    ))
}

/// Looks at an extension as the catalog of VYRON does before a person reads
/// it: what is to be corrected is an error.
pub fn check(folder: &Path, catalog: Option<&Path>) -> Result<String, String> {
    let report = vyron_extensions::proposed::check(&Sandbox::new(), folder, catalog);
    let list = |title: &str, all: &[String]| match all.is_empty() {
        true => String::new(),
        false => format!("\n{title}\n  - {}", all.join("\n  - ")),
    };
    let faults = list("to correct:", &report.faults);
    let remarks = list(
        "the person who accepts it will look at this:",
        &report.remarks,
    );
    let shown = folder.display();
    match report.is_ready() {
        true => Ok(format!("{shown}: ready to be proposed{remarks}")),
        false => Err(format!("{shown}: not ready{faults}{remarks}")),
    }
}

/// What an extension is, for the one who makes it.
fn ready(package: &Package) -> String {
    let m = &package.manifest;
    let kilobytes = package.wasm.len().div_ceil(1024);
    let mut text = format!(
        "{} {} ({}), extension API {}: ready, {} {kilobytes} KiB\nit may:",
        m.name, m.version, m.id, m.api, m.main
    );
    let permissions = m.permissions_sorted();
    if permissions.is_empty() {
        text.push_str(" nothing");
    }
    for permission in permissions {
        let _ = write!(text, " {}", permission.key());
    }
    text + "\n" + &commands(m)
}

/// The commands of an extension, one a line.
fn commands(m: &Manifest) -> String {
    let line = |c: &vyron_extensions::Command| format!("  {}  {}", c.id, c.title);
    let lines: Vec<String> = m.commands.iter().map(line).collect();
    format!("its commands:\n{}", lines.join("\n"))
}

/// Runs a compiler in the folder of an extension, and finds the module it made.
fn compile(folder: &Path, by: &Compiler) -> Result<PathBuf, String> {
    let env = by.env.iter();
    let order = Order {
        id: TaskId::random().map_err(|e| e.to_string())?,
        command: by.command.into(),
        through: Vec::new(),
        folder: folder.to_path_buf(),
        room: None,
        limit: None,
        env: env
            .map(|(name, value)| (name.into(), Some(value.into())))
            .collect(),
        outputs: Outputs::Together,
        may: &|| true,
    };
    let mut module = None;
    // Ctrl+C stops both: they are in the same terminal.
    let done = vyron_core::process::run(order, &AtomicBool::new(false), &mut |step| {
        if let Step::Line(line) = step {
            match author::made_by_cargo(line) {
                Some(made) => module = Some(made),
                None if line.starts_with(b"{\"") => {}
                None => eprintln!("{}", String::from_utf8_lossy(line).trim_end()),
            }
        }
    });
    let name = by.name;
    match done.ended() {
        Ended::Succeeded => by
            .module
            .map(|module| folder.join(module))
            .or(module)
            .ok_or_else(|| format!("{name} made no module: crate-type = [\"cdylib\"]?")),
        Ended::NotStarted(why) => Err(format!("{name} did not start: {why}")),
        Ended::Failed(_) => Err(format!("{name} could not build it")),
        Ended::Stopped | Ended::TimedOut | Ended::Lost => Err(format!("{name} was stopped")),
    }
}

/// Runs a command of the extension of a folder on the text of a file, all of
/// it selected; without a command, says those it has.
pub fn try_out(
    folder: &Path,
    command: Option<&OsStr>,
    file: Option<&Path>,
) -> Result<String, String> {
    let sandbox = Sandbox::new();
    let package = author::look(&sandbox, folder)?;
    let m = &package.manifest;
    let Some(command) = command.map(OsStr::to_string_lossy) else {
        return Ok(commands(m) + "\n");
    };
    if !m.commands.iter().any(|c| c.id == command) {
        return Err(format!("no command {command:?}\n{}", commands(m)));
    }
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let request = request(&here, &command, file)?;
    let (reply, logs) = author::try_out(&sandbox, folder, &package, &here, request)?;
    for line in logs {
        eprintln!("log: {line}");
    }
    let reply = reply.map_err(|e| e.to_string())?;
    if let Some(text) = &reply.notify {
        eprintln!("message: {text}");
    }
    for p in &reply.problems {
        let shown = file.map(|file| file.display().to_string());
        let path = match p.path.is_empty() {
            true => shown.unwrap_or_default(),
            false => p.path.clone(),
        };
        eprintln!("problem: {path}:{}: {}", p.line, p.what);
    }
    if let Some(panel) = &reply.panel {
        eprint!("{}", shown(panel));
    }
    Ok(reply.replace_selection.unwrap_or_default())
}

/// What the command is given: a file as if it were open, in the project of
/// this folder.
fn request(here: &Path, command: &str, file: Option<&Path>) -> Result<Request, String> {
    let locale = match Locale::of_system() {
        Locale::Fr => "fr",
        Locale::En => "en",
        Locale::Es => "es",
    };
    let mut request = Request {
        command: command.to_owned(),
        locale: locale.to_owned(),
        ..Request::default()
    };
    if let Some(file) = file {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let path = file.strip_prefix(here).unwrap_or(file);
        request.language = Language::from_path(file).name().to_lowercase();
        request.path = Some(path.to_string_lossy().replace('\\', "/"));
        request.selection = Some(text.clone());
        request.text = Some(text);
    }
    Ok(request)
}

/// A panel, in lines.
fn shown(panel: &Panel) -> String {
    let mut text = format!("panel: {}\n", panel.title);
    for item in &panel.items {
        let line = match item {
            Item::Text { text, .. } => text.clone(),
            Item::Heading(title) => format!("== {title}"),
            Item::Line => "--".into(),
            Item::Button { label, runs } => format!("[{label}] runs {}", runs.command),
            Item::Row { label, detail, .. } => format!("- {label}  {detail}"),
            Item::Field { label, value, .. } => {
                format!("{label}: {}", value.as_deref().unwrap_or_default())
            }
            Item::Check { label, on, .. } => match on {
                Some(true) => format!("[x] {label}"),
                _ => format!("[ ] {label}"),
            },
            Item::Choice {
                label, of, value, ..
            } => format!(
                "{label}: {} ({})",
                value.as_deref().unwrap_or_default(),
                of.join(", ")
            ),
        };
        let _ = writeln!(text, "  {}", line.trim_end());
    }
    text
}
