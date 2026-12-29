//! What runs an extension written in Rythme: the interpreter of the language,
//! as the one module VYRON keeps for all of them. It is sent the program with
//! the command, and is no extension by itself.
//!
//! A program has a function `run(cx)`. `cx` has the texts `command`,
//! `language`, `locale`, `selection`, `text` and `path`, empty when there is
//! none, `cx.file(path)`, a file of the project in a Result, `cx.files()`, the
//! paths of all of them, in a Result too, and what it keeps:
//! `cx.kept(name)`, `cx.keep(name text)`, `cx.names()`, and the same for the
//! project open, `cx.kept_here`, `cx.keep_here` and `cx.names_here`; run from
//! its panel, `cx.field(name)`, what a field holds, and `cx.pressed`, what was
//! clicked, empty otherwise. With its service, `cx.get(path)`, `cx.post(path
//! text)` and `cx.ask(method path text)`, each `Ok({status type body})` or
//! `Err(reason)`. It gives a text, put in place of the selection; or
//! a record with `replace`, `notify`, `panel`, the panel to show, `problems`, a
//! list of `{line text}`, with `file` for another than the document, `from` and
//! `to` for its characters in the line, and `kind`, `"error"`, `"warning"` or
//! `"info"`; or several of them; or `()` for nothing. Each may be in `Ok` or `Some`, and `None` is
//! nothing; `Err(message)` tells the person why not.
//!
//! Sent without a command, the program is only checked: it is read, and must
//! have its `run`.

use rythme::builtins::{Builtin, BuiltinFn, Category};
use rythme::diagnostic::{Diagnostic, keep_shown, take_kept};
use rythme::driver::Driver;
use rythme::interp::{Interp, Mode, Wrap};
use rythme::lang::{self, Lang};
use rythme::source::Span;
use rythme::symbol::Sym;
use rythme::value::{Record, Value};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

// The SDK by its file, not as a dependency: with one outside this workspace,
// the module changes with the folder it is built in, and could not be checked.
#[allow(dead_code)]
#[path = "../../../crates/vyron-extension-sdk/src/lib.rs"]
mod sdk;
// Used here, and named by its code as things of the root of the crate.
use sdk::{__alloc, __take};

/// The calls a program may nest, before the stack of the sandbox ends: a
/// message then says where.
const DEPTH: usize = 600;

/// What the language says of a program, in Spanish: only English and French are
/// in its code. Made by `scripts/rythme-spanish.py`.
const SPANISH: &str = include_str!("../es.txt");

thread_local! {
    /// The language of the person: its place in the texts of [`said`].
    static LOCALE: Cell<usize> = const { Cell::new(0) };
    /// The name of the file of the program, for what is told of it.
    static PROGRAM: RefCell<String> = const { RefCell::new(String::new()) };
}

fn program() -> String {
    PROGRAM.with_borrow(String::clone)
}

/// A text in the language of the person: English, French or Spanish.
fn said(texts: [&'static str; 3]) -> &'static str {
    texts[LOCALE.get()]
}

/// `cx.file(path)`.
const READ: BuiltinFn = |it, args, _| {
    let read = match &args[0] {
        Value::Text(path) => sdk::read_file(path.as_str()),
        _ => Err(sdk::ReadError::NotFound),
    };
    Ok(match read {
        Ok(text) => it.ok(Value::text(&text)),
        Err(why) => it.err(Value::text(not_read(why))),
    })
};

/// Why a file, or the list of them, could not be read.
fn not_read(why: sdk::ReadError) -> &'static str {
    said(match why {
        sdk::ReadError::Refused => [
            "the extension has no permission project.read",
            "l'extension n'a pas la permission project.read",
            "la extensión no tiene el permiso project.read",
        ],
        sdk::ReadError::NotFound => [
            "no such file in the project",
            "ce fichier n'est pas dans le projet",
            "ese archivo no está en el proyecto",
        ],
        sdk::ReadError::TooBig => [
            "the file is too large",
            "le fichier est trop gros",
            "el archivo es demasiado grande",
        ],
    })
}

/// `cx.files()`.
static FILES: Builtin = Builtin {
    name: "files",
    sig: "files()",
    min: 0,
    max: 0,
    cat: Category::Files,
    en: "",
    fr: "",
    example: "",
    func: |it, _, _| {
        Ok(match sdk::files() {
            Ok(files) => {
                let files = files.iter().map(|file| Value::text(file)).collect();
                it.ok(Value::list(files))
            }
            Err(sdk::ReadError::Refused) => it.err(Value::text(not_read(sdk::ReadError::Refused))),
            Err(_) => it.err(Value::text(why_not(sdk::KeepError::NoProject))),
        })
    },
};

static READ_FILE: Builtin = Builtin {
    name: "file",
    sig: "file(path)",
    min: 1,
    max: 1,
    cat: Category::Files,
    en: "",
    fr: "",
    example: "",
    func: READ,
};

/// What an extension keeps: for every project, or for the one open.
macro_rules! keeps {
    ($($name:ident $call:literal $args:literal $does:ident $place:ident)*) => {
        [$(Builtin {
            name: stringify!($name),
            sig: $call,
            min: $args,
            max: $args,
            cat: Category::Files,
            en: "",
            fr: "",
            example: "",
            func: |it, args, span| $does(it, sdk::Place::$place, args, span),
        }),*]
    };
}

static KEEPS: [Builtin; 6] = keeps!(
    kept "kept(name)" 1 kept Everywhere
    keep "keep(name text)" 2 keep Everywhere
    names "names()" 0 names Everywhere
    kept_here "kept_here(name)" 1 kept Project
    keep_here "keep_here(name text)" 2 keep Project
    names_here "names_here()" 0 names Project
);

/// `cx.field(name)`.
static FIELD: Builtin = Builtin {
    name: "field",
    sig: "field(name)",
    min: 1,
    max: 1,
    cat: Category::Files,
    en: "",
    fr: "",
    example: "",
    func: |_, args, span| {
        let held = sdk::panel::field(a_text(&args[0], span)?);
        Ok(Value::text(&held.unwrap_or_default()))
    },
};

/// What it asks of its service.
static ASKS: [Builtin; 3] = [
    Builtin {
        name: "get",
        sig: "get(path)",
        min: 1,
        max: 1,
        cat: Category::Files,
        en: "",
        fr: "",
        example: "",
        func: |it, args, span| ask(it, "GET", &args[0], None, span),
    },
    Builtin {
        name: "post",
        sig: "post(path text)",
        min: 2,
        max: 2,
        cat: Category::Files,
        en: "",
        fr: "",
        example: "",
        func: |it, args, span| ask(it, "POST", &args[0], args.get(1), span),
    },
    Builtin {
        name: "ask",
        sig: "ask(method path text)",
        min: 2,
        max: 3,
        cat: Category::Files,
        en: "",
        fr: "",
        example: "",
        func: |it, args, span| ask(it, a_text(&args[0], span)?, &args[1], args.get(2), span),
    },
];

type Given = Result<Value, Box<Diagnostic>>;

/// `Ok({status type body})`, or `Err(reason)`.
fn ask(it: &mut Interp, method: &str, path: &Value, body: Option<&Value>, span: Span) -> Given {
    let body = body.map(|body| a_text(body, span)).transpose()?;
    Ok(
        match sdk::service::call(method, a_text(path, span)?, body, None) {
            Ok(answer) => {
                let mut given = Record::new();
                given.set("status".into(), Value::Int(answer.status.into()));
                given.set("type".into(), Value::text(&answer.kind));
                given.set("body".into(), Value::text(&answer.body));
                it.ok(Value::Record(Rc::new(given)))
            }
            Err(why) => it.err(Value::text(&why)),
        },
    )
}

/// `Some(text)`, or `None`: of a project when none is open, too.
fn kept(it: &mut Interp, place: sdk::Place, args: &[Value], span: Span) -> Given {
    let name = a_text(&args[0], span)?;
    match sdk::kept(place, name) {
        Ok(Some(text)) => Ok(it.some(Value::text(&text))),
        Err(sdk::KeepError::Refused) => Err(wrong(why_not(sdk::KeepError::Refused), span)),
        Ok(None) | Err(_) => Ok(it.none()),
    }
}

/// `Ok(())`, or `Err(reason)`. `()` in place of the text forgets it.
fn keep(it: &mut Interp, place: sdk::Place, args: &[Value], span: Span) -> Given {
    let name = a_text(&args[0], span)?;
    let done = match &args[1] {
        Value::Unit => sdk::forget(place, name),
        text => sdk::keep(place, name, a_text(text, span)?),
    };
    match done {
        Ok(()) => Ok(it.ok(Value::Unit)),
        Err(sdk::KeepError::Refused) => Err(wrong(why_not(sdk::KeepError::Refused), span)),
        Err(why) => Ok(it.err(Value::text(why_not(why)))),
    }
}

/// The names of what is kept, in their order.
fn names(_: &mut Interp, place: sdk::Place, _: &[Value], span: Span) -> Given {
    match sdk::kept_names(place) {
        Err(sdk::KeepError::Refused) => Err(wrong(why_not(sdk::KeepError::Refused), span)),
        names => {
            let names = names.unwrap_or_default();
            Ok(Value::list(names.iter().map(|n| Value::text(n)).collect()))
        }
    }
}

/// Only a text is kept: a program says how it writes anything else.
fn a_text(value: &Value, span: Span) -> Result<&str, Box<Diagnostic>> {
    match value {
        Value::Text(text) => Ok(text.as_str()),
        _ => {
            let why = said([
                "a name, what is kept and what is sent are texts",
                "un nom, ce qui est gardé et ce qui est envoyé sont des textes",
                "un nombre, lo que se guarda y lo que se envía son textos",
            ]);
            Err(wrong(why, span))
        }
    }
}

/// An error of the program, at its place.
fn wrong(why: &str, span: Span) -> Box<Diagnostic> {
    Diagnostic::error("E021", why.to_owned()).at(span).boxed()
}

fn why_not(why: sdk::KeepError) -> &'static str {
    said(match why {
        sdk::KeepError::Refused => [
            "the extension has no permission storage",
            "l'extension n'a pas la permission storage",
            "la extensión no tiene el permiso storage",
        ],
        sdk::KeepError::NoProject => [
            "no project is open",
            "aucun projet n'est ouvert",
            "no hay ningún proyecto abierto",
        ],
        sdk::KeepError::Full => [
            "there is no room left for what it keeps",
            "il n'y a plus de place pour ce qu'elle garde",
            "no queda sitio para lo que guarda",
        ],
        sdk::KeepError::BadName => [
            "a name has 1 to 200 bytes, on one line",
            "un nom a de 1 à 200 octets, sur une ligne",
            "un nombre tiene de 1 a 200 bytes, en una línea",
        ],
    })
}

/// What the language does on a computer or in a web page, and that an
/// extension does not have: each answers that it is not here.
macro_rules! not_here {
    ($($name:ident)*) => {
        [$(Builtin {
            name: stringify!($name),
            sig: stringify!($name),
            min: 0,
            max: usize::MAX,
            cat: Category::Files,
            en: "",
            fr: "",
            example: "",
            func: |it, _, _| Ok(it.err(Value::text(&not_available(stringify!($name))))),
        }),*]
    };
}

static NOT_HERE: [Builtin; 17] = not_here!(
    read_file read write_file append_file list_folder create_folder delete_file
    file_info save_png input_lines read_key read_key_timeout http_get http_post serve
    play app
);

/// The time does not pass here: it would wait until it is stopped.
static SLEEP: Builtin = Builtin {
    name: "sleep",
    sig: "sleep(seconds)",
    min: 1,
    max: 1,
    cat: Category::Dates,
    en: "",
    fr: "",
    example: "",
    func: |_, _, span| {
        let why = said([
            "`sleep` is not available in an extension: it has no clock",
            "`sleep` n'est pas disponible dans une extension : elle n'a pas d'horloge",
            "`sleep` no está disponible en una extensión: no tiene reloj",
        ]);
        Err(Diagnostic::error("E021", why.to_owned()).at(span).boxed())
    },
};

fn not_available(name: &str) -> String {
    let why = said([
        "is not available in an extension: it has no network, no window, no keyboard, and no file but those `cx.file(path)` reads",
        "n'est pas disponible dans une extension : elle n'a ni réseau, ni fenêtre, ni clavier, ni fichier autre que ceux que lit `cx.file(path)`",
        "no está disponible en una extensión: no tiene red, ni ventana, ni teclado, ni más archivos que los que lee `cx.file(path)`",
    ]);
    format!("`{name}` {why}")
}

/// An error on one line, with its place, for the person; all of it, with the
/// code it is about, goes to the log.
fn told(error: &Diagnostic) -> String {
    error.render(false).lines().for_each(sdk::log);
    let place = error.span.map(rythme::source::location);
    format!("{}: {}", place.unwrap_or_else(program), error.message)
}

/// The errors kept since the program was read, or run.
fn first_kept() -> String {
    let told: Vec<String> = take_kept().iter().map(told).collect();
    told.into_iter().next().unwrap_or_else(program)
}

/// What the program answers to a command.
#[derive(Default)]
struct Reply {
    /// The reply VYRON reads.
    record: Record,
    /// The panel to show.
    panel: Option<Value>,
}

/// What the program answers to a command, or why it has no answer.
fn answer(driver: &mut Driver, asked: &[(String, sdk::Value)]) -> Result<Reply, String> {
    let text = |key: &str| {
        let value = asked.iter().find(|(k, _)| k == key).map(|(_, v)| v);
        match value {
            Some(sdk::Value::String(text)) => text.as_str(),
            _ => "",
        }
    };
    PROGRAM.set(text("main").to_owned());
    // Before it is read: it may give these names to functions of its own.
    for builtin in NOT_HERE.iter().chain([&SLEEP]) {
        let globals = &mut driver.interp.globals;
        globals.insert(Sym::new(builtin.name), Value::Builtin(builtin));
    }
    let module = driver
        .load_source(&program(), text("program"), None, Path::new("."))
        .ok_or_else(first_kept)?;
    driver
        .execute(&module, Mode::Run)
        .map_err(|_| first_kept())?;
    let name = driver.interp.stored(Sym::new("run"));
    let Some(run) = driver.interp.globals.get(&name).cloned() else {
        let why = said([
            "it has no function run(cx)",
            "il n'a pas de fonction run(cx)",
            "no tiene ninguna función run(cx)",
        ]);
        return Err(format!("{}: {why}", program()));
    };
    if text("command").is_empty() {
        return Ok(Reply::default());
    }
    let mut cx = Record::new();
    for key in ["command", "language", "locale", "selection", "text", "path"] {
        cx.set(key.into(), Value::text(text(key)));
    }
    let pressed = sdk::panel::pressed().unwrap_or_default();
    cx.set("pressed".into(), Value::text(&pressed));
    cx.set("field".into(), Value::Builtin(&FIELD));
    // Not `read`: the language has a function of that name.
    cx.set("file".into(), Value::Builtin(&READ_FILE));
    cx.set("files".into(), Value::Builtin(&FILES));
    for builtin in KEEPS.iter().chain(&ASKS) {
        cx.set(builtin.name.into(), Value::Builtin(builtin));
    }
    let given = driver
        .interp
        .call(run, vec![Value::Record(Rc::new(cx))], Default::default())
        .map_err(|e| told(&e))?;
    reply(&driver.interp, &given)
}

/// The reply that what `run` gave stands for.
fn reply(it: &Interp, given: &Value) -> Result<Reply, String> {
    let mut reply = Reply::default();
    match (it.wrap(given), given) {
        (Wrap::Err, _) => return Err(Interp::payload(given).display()),
        (Wrap::Ok | Wrap::Some, _) => return self::reply(it, &Interp::payload(given)),
        (Wrap::None, _) | (_, Value::Unit) => {}
        (_, Value::Text(_)) => {
            let record = &mut reply.record;
            record.set("replace_selection".into(), given.clone());
        }
        (_, Value::Record(fields)) => {
            for (name, value) in fields.iter() {
                let key = match &**name {
                    "replace" => "replace_selection",
                    "notify" => "notify",
                    "panel" => {
                        reply.panel = panel(it, value)?;
                        continue;
                    }
                    "problems" => {
                        problems(it, value)?;
                        continue;
                    }
                    _ => return Err(not_a_reply(&format!("{{{name}}}"))),
                };
                if let Some(text) = field(it, name, value)? {
                    reply.record.set(key.into(), text);
                }
            }
        }
        _ => return Err(not_a_reply(&given.type_name())),
    }
    Ok(reply)
}

/// The text of a field of the reply, none for nothing. Only a text is one:
/// another value would be written as code in the document of the person.
fn field(it: &Interp, name: &str, value: &Value) -> Result<Option<Value>, String> {
    match (it.wrap(value), value) {
        (Wrap::Err, _) => Err(Interp::payload(value).display()),
        (Wrap::Ok | Wrap::Some, _) => field(it, name, &Interp::payload(value)),
        (Wrap::None, _) | (_, Value::Unit) => Ok(None),
        (_, Value::Text(_)) => Ok(Some(value.clone())),
        _ => Err(not_a_reply(&format!("{{{name}: {}}}", value.type_name()))),
    }
}

/// Says each problem of the reply.
fn problems(it: &Interp, value: &Value) -> Result<(), String> {
    let all = match (it.wrap(value), value) {
        (Wrap::Err, _) => return Err(Interp::payload(value).display()),
        (Wrap::Ok | Wrap::Some, _) => return problems(it, &Interp::payload(value)),
        (Wrap::None, _) | (_, Value::Unit) => return Ok(()),
        (_, Value::List(all)) => all,
        _ => {
            let what = format!("{{problems: {}}}", value.type_name());
            return Err(not_a_reply(&what));
        }
    };
    for one in all.iter() {
        let Value::Record(one) = one else {
            let what = format!("{{problems: [{}]}}", one.type_name());
            return Err(not_a_reply(&what));
        };
        let (mut file, mut line, mut text) = (None, 1, None);
        // What says more than a line is of a later version of the interface.
        let mut exact: Option<sdk::Found> = None;
        for (name, value) in one.iter() {
            match (&**name, value) {
                ("file", _) => file = field(it, name, value)?,
                ("text", _) => text = field(it, name, value)?,
                ("line", Value::Int(at)) => line = u32::try_from(*at).unwrap_or(1),
                ("from", Value::Int(at)) => {
                    exact.get_or_insert_default().from = u32::try_from(*at).unwrap_or(0);
                }
                ("to", Value::Int(at)) => {
                    exact.get_or_insert_default().to = u32::try_from(*at).unwrap_or(0);
                }
                ("kind", Value::Text(kind)) => {
                    exact.get_or_insert_default().kind = match kind.as_str() {
                        "error" => sdk::Kind::Error,
                        "warning" => sdk::Kind::Warning,
                        "info" => sdk::Kind::Info,
                        _ => {
                            let what = format!("{{problems: [{{kind: \"{}\"}}]}}", kind.as_str());
                            return Err(not_a_reply(&what));
                        }
                    };
                }
                _ => {
                    let what = format!("{{problems: [{{{name}: {}}}]}}", value.type_name());
                    return Err(not_a_reply(&what));
                }
            }
        }
        let said = |text: &Option<Value>| match text {
            Some(Value::Text(text)) => text.as_str().to_owned(),
            _ => String::new(),
        };
        let (path, what) = (&said(&file), &said(&text));
        match exact {
            None => sdk::problem_in(path, line, what),
            Some(found) => sdk::problem_at(&sdk::Found {
                path,
                line,
                what,
                ..found
            }),
        }
    }
    Ok(())
}

/// The panel of the reply, none for nothing.
fn panel(it: &Interp, value: &Value) -> Result<Option<Value>, String> {
    match (it.wrap(value), value) {
        (Wrap::Err, _) => Err(Interp::payload(value).display()),
        (Wrap::Ok | Wrap::Some, _) => panel(it, &Interp::payload(value)),
        (Wrap::None, _) | (_, Value::Unit) => Ok(None),
        (_, Value::Record(_)) => Ok(Some(value.clone())),
        _ => Err(not_a_reply(&format!("{{panel: {}}}", value.type_name()))),
    }
}

/// Shows a panel, or says why not.
fn show(driver: &mut Driver, to_json: Option<Value>, panel: Value) -> Result<(), String> {
    let write = to_json.ok_or_else(program)?;
    let written = driver.interp.call(write, vec![panel], Default::default());
    let json = match written.map_err(|e| told(&e))? {
        Value::Text(json) => json,
        other => return Err(not_a_reply(&format!("{{panel: {}}}", other.type_name()))),
    };
    let why = match sdk::panel::show_json(json.as_str()) {
        Ok(()) => return Ok(()),
        Err(sdk::panel::PanelError::Refused) => [
            "the extension has no permission panel",
            "l'extension n'a pas la permission panel",
            "la extensión no tiene el permiso panel",
        ],
        Err(sdk::panel::PanelError::TooBig) => [
            "the panel is too large",
            "le panneau est trop gros",
            "el panel es demasiado grande",
        ],
    };
    Err(format!("{}: {}", program(), said(why)))
}

/// `run` gave something VYRON can do nothing with.
fn not_a_reply(what: &str) -> String {
    let why = said([
        "run(cx) gives a text, {replace notify panel problems} or (), not",
        "run(cx) donne un texte, {replace notify panel problems} ou (), pas",
        "run(cx) da un texto, {replace notify panel problems} o (), no",
    ]);
    format!("{}: {why} {what}", program())
}

/// Room for what VYRON sends.
#[unsafe(no_mangle)]
pub extern "C" fn vyron_alloc(len: u32) -> u32 {
    __alloc(len)
}

/// Runs a command of the program it is sent.
#[unsafe(no_mangle)]
pub extern "C" fn vyron_run(ptr: u32, len: u32) -> u64 {
    let input = __take((u64::from(ptr) << 32) | u64::from(len));
    let asked = std::str::from_utf8(&input)
        .ok()
        .and_then(sdk::parse_object)
        .unwrap_or_default();
    let locale = asked.iter().find_map(|(key, value)| match value {
        sdk::Value::String(code) if key == "locale" => Some(code.as_str()),
        _ => None,
    });
    let locale = locale.unwrap_or_default();
    LOCALE.set(
        ["en", "fr", "es"]
            .iter()
            .position(|l| *l == locale)
            .unwrap_or(0),
    );
    lang::set(lang::parse(locale).unwrap_or(Lang::En));
    if locale == "es" {
        // What is missing from it is said in English.
        let _ = lang::register(SPANISH);
    }
    rythme::interp::set_max_depth(DEPTH);
    rythme::interp::set_stack_budget(12 << 20);
    // What the program prints is its log, like what goes wrong in it.
    rythme::io::set_sink(Box::new(|text, _| text.lines().for_each(sdk::log)));
    keep_shown();
    let mut driver = Driver::new();
    driver.hide_warnings = true;
    // Before the program, which may give this name to something else.
    let to_json = driver.interp.globals.get(&Sym::new("to_json")).cloned();
    let said = answer(&mut driver, &asked).and_then(|reply| {
        if let Some(panel) = reply.panel {
            show(&mut driver, to_json.clone(), panel)?;
        }
        Ok(reply.record)
    });
    let reply = said.unwrap_or_else(|why| {
        let mut reply = Record::new();
        reply.set("error".into(), Value::text(&why));
        reply
    });
    if reply.is_empty() {
        return 0;
    }
    let json = to_json.and_then(|write| {
        let reply = vec![Value::Record(Rc::new(reply))];
        driver.interp.call(write, reply, Default::default()).ok()
    });
    let Some(Value::Text(json)) = json else {
        return 0;
    };
    let out = json.as_bytes().to_vec().into_boxed_slice();
    let len = out.len() as u64;
    let at = Box::leak(out).as_ptr() as usize as u64;
    (at << 32) | len
}
