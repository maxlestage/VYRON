//! The errors a program stops on: which ones to ask the debugger for, and
//! what a stop says of the error, whatever the debugger.
//!
//! Each debugger tells an error its own way: debugpy and Rythme give its
//! name and its message, lldb-dap the name of a signal in a sentence, GDB
//! only that there was a signal. An exception of C++ that nothing catches
//! ends in `abort`, and a panic of Rust in a function of its library. Delve
//! tells a panic of Go and what it is about, cut when it is long.
//!
//! The words of debugpy, Rythme and Delve are those of the program: they may hold
//! the name of a signal, or anything else, that says nothing of the stop.
//! So the debugger that speaks always tells how its words are read.

use crate::adapters::Kind;
use crate::{Value, json};
use vyron_core::Language;

/// What kind of error stopped the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// It read or wrote where it may not.
    Memory,
    /// It stopped itself: `abort`, or an exception that nothing caught.
    Abort,
    /// An impossible calculation, as a division by zero.
    Arithmetic,
    /// An instruction the processor does not know.
    Instruction,
    /// Its stack is full: a function that calls itself without end.
    StackFull,
    /// A panic of Rust.
    Panic,
    /// An exception of C++, where it is thrown.
    Thrown,
    /// Anything else: the words of the debugger say it.
    Other,
}

/// The error the program stopped on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// Its kind.
    pub cause: Cause,
    /// The words of the debugger: a name, a message, a signal. May be empty.
    pub said: String,
}

/// The filters that stop at each error, even one the program catches.
const EVERY: [&str; 3] = ["raised", "cpp_throw", "throw"];

/// The names of the filters the debugger offers, from its answer to
/// `initialize`; and whether each is meant to be on.
fn offered(capabilities: &Value) -> impl Iterator<Item = (&str, bool)> {
    capabilities["exceptionBreakpointFilters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| Some((f["filter"].as_str()?, f["default"] == true)))
}

/// Whether the debugger can stop at an error the program catches.
pub fn can_stop_at_every(capabilities: &Value) -> bool {
    offered(capabilities).any(|(name, _)| EVERY.contains(&name))
}

/// The arguments of `setExceptionBreakpoints`, among what the debugger
/// offers: the errors nothing catches, and each one when `every`. None when
/// it has no filter: it must then not be asked.
pub fn exception_breakpoints(capabilities: &Value, every: bool) -> Option<Value> {
    offered(capabilities).next()?;
    let filters: Vec<&str> = offered(capabilities)
        .filter(|(name, on)| {
            if EVERY.contains(name) {
                every
            } else {
                *on || *name == "uncaught"
            }
        })
        .map(|(name, _)| name)
        .collect();
    Some(json!({ "filters": filters }))
}

/// The functions to stop at for the errors no filter covers: that of the
/// panics of Rust, under its name of today and the one before 1.89.
pub fn functions(language: Language) -> &'static [&'static str] {
    match language {
        Language::Rust => &["rust_panic", "__rustc::rust_panic"],
        _ => &[],
    }
}

/// Whether programs of this language throw errors that they may catch.
pub fn catches(language: Language) -> bool {
    matches!(
        language,
        Language::Python | Language::Cpp | Language::JavaScript | Language::TypeScript
    )
}

/// The kind of error a signal, or its like on macOS and Windows, stands
/// for.
const SIGNS: [(&str, Cause); 14] = [
    ("SIGSEGV", Cause::Memory),
    ("SIGBUS", Cause::Memory),
    ("EXC_BAD_ACCESS", Cause::Memory),
    ("0xc0000005", Cause::Memory),
    ("SIGABRT", Cause::Abort),
    ("SIGFPE", Cause::Arithmetic),
    ("EXC_ARITHMETIC", Cause::Arithmetic),
    ("0xc0000094", Cause::Arithmetic),
    ("SIGILL", Cause::Instruction),
    ("EXC_BAD_INSTRUCTION", Cause::Instruction),
    ("0xc000001d", Cause::Instruction),
    ("0xc00000fd", Cause::StackFull),
    // A filter of lldb-dap, not a signal.
    ("C++ Throw", Cause::Thrown),
    // The exceptions of C++ on Windows.
    ("0xe06d7363", Cause::Thrown),
];

/// What a pause asked by the person looks like to lldb-dap, which takes it
/// for an error.
const PAUSES: [&str; 3] = ["SIGSTOP", "SIGINT", "0x80000003"];

/// Whether a debugger tells the signals of the system, in its own words.
fn tells_signals(kind: Kind) -> bool {
    matches!(kind, Kind::Lldb | Kind::Gdb)
}

/// Why the program stopped, from the event `stopped` of a debugger: the
/// word of the protocol, put right for those that take a pause for an error.
pub fn reason(kind: Kind, body: &Value) -> &str {
    let reason = body["reason"].as_str().unwrap_or("pause");
    // A step asked while another was cut short: nothing went wrong in the
    // program.
    if kind == Kind::Delve && body["description"] == "invalid command" {
        return "pause";
    }
    let paused = |said: &str| PAUSES.iter().any(|p| said.contains(p));
    if reason == "exception"
        && tells_signals(kind)
        && body["description"].as_str().is_some_and(paused)
    {
        "pause"
    } else {
        reason
    }
}

/// The error of a stop, from the event `stopped`; none when it is not one.
pub fn of_stop(kind: Kind, body: &Value) -> Option<Fault> {
    if !matches!(reason(kind, body), "exception" | "signal") {
        return None;
    }
    let text = body["text"].as_str().unwrap_or_default().trim();
    let more = body["description"].as_str().unwrap_or_default().trim();
    if kind == Kind::Delve {
        return Some(of_go(more, text));
    }
    Some(of_words(kind, text, more))
}

/// The error of a program of Go, from its kind (`panic`, `fatal error`) and
/// what it is about: as Go writes it. A text comes in quotes, as in a
/// program.
fn of_go(what: &str, about: &str) -> Fault {
    let about = unquoted(about);
    let said = match (what, about.lines().next().unwrap_or_default()) {
        (what, "") => what.to_owned(),
        // What the system refused, already in words.
        ("runtime error" | "", first) => first.to_owned(),
        (what, _) => format!("{what}: {about}"),
    };
    Fault {
        cause: Cause::Other,
        said,
    }
}

/// A text of Go without its quotes; another value, as it is.
fn unquoted(text: &str) -> String {
    let inside = text.strip_prefix('"').and_then(|t| t.strip_suffix('"'));
    let Some(inside) = inside else {
        return text.to_owned();
    };
    let mut out = String::with_capacity(inside.len());
    let mut letters = inside.chars();
    while let Some(letter) = letters.next() {
        if letter != '\\' {
            out.push(letter);
            continue;
        }
        match letters.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(size @ ('x' | 'u' | 'U')) => {
                let digits = match size {
                    'x' => 2,
                    'u' => 4,
                    _ => 8,
                };
                let code: String = letters.by_ref().take(digits).collect();
                let code = u32::from_str_radix(&code, 16).ok();
                out.push(code.and_then(char::from_u32).unwrap_or('\u{fffd}'));
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// What Delve is asked at a panic it does not tell whole: whether it is one
/// that was caught and thrown again, as those of the tests are.
const AGAIN: &str = "(*msgs).link.repanicked";
/// Then what it is about: that of the first of the two, already in words,
const FIRST: &str = "(*msgs).link.arg.(data)";
/// or its own.
const ONLY: &str = "(*msgs).arg.(data)";

/// What is asked first about the error of a stop that is not told whole, in
/// the first frame of its stack; none when all is known. The answer goes to
/// [`next_question`].
pub fn question(kind: Kind, body: &Value) -> Option<&'static str> {
    let text = body["text"].as_str().unwrap_or_default().trim_end();
    let whole = !text.is_empty() && !text.ends_with("...") && !text.ends_with("...\"");
    (kind == Kind::Delve && body["description"] == "panic" && !whole).then_some(AGAIN)
}

/// What the answer to a question gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Learnt {
    /// Something else to ask.
    Ask(&'static str),
    /// The error.
    Known(Fault),
    /// Nothing more than what was known.
    Nothing,
}

/// What to do after the answer to `question`; none when Delve could not
/// tell.
pub fn next_question(question: &str, answer: Option<&str>) -> Learnt {
    match (question, answer) {
        (AGAIN, Some("true")) => Learnt::Ask(FIRST),
        (AGAIN, _) | (FIRST, None) => Learnt::Ask(ONLY),
        (_, Some(about)) if !about.is_empty() => Learnt::Known(of_go("panic", about)),
        _ => Learnt::Nothing,
    }
}

/// The error a debugger tells with a name and a message, each of which may
/// be empty.
fn of_words(kind: Kind, name: &str, message: &str) -> Fault {
    if tells_signals(kind)
        && let Some(fault) = of_sign(message)
    {
        return fault;
    }
    let said = match (name, message) {
        ("", said) | (said, "") => said.to_owned(),
        // Its message comes in the place of the name, and again after
        // the word “error”.
        (said, _) if kind == Kind::Rythme => said.to_owned(),
        // The message with its name before it says it twice.
        (name, message)
            if message
                .strip_prefix(name)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(':')) =>
        {
            message.to_owned()
        }
        (name, message) => format!("{name}: {message}"),
    };
    Fault {
        cause: Cause::Other,
        said,
    }
}

/// The error of a signal, or its like, named in the words of a debugger.
fn of_sign(words: &str) -> Option<Fault> {
    let &(sign, cause) = SIGNS.iter().find(|(sign, _)| words.contains(sign))?;
    Some(Fault {
        cause,
        said: sign.to_owned(),
    })
}

/// The error in the answer of a debugger to `exceptionInfo`.
pub fn of_info(kind: Kind, body: &Value) -> Fault {
    let word = |v: &Value| v.as_str().unwrap_or_default().trim().to_owned();
    let name = word(&body["details"]["typeName"]);
    let name = if name.is_empty() {
        word(&body["exceptionId"])
    } else {
        name
    };
    of_words(kind, &name, &word(&body["description"]))
}

/// What GDB is asked at a signal, which it does not name: its number.
pub const SIGNAL_NUMBER: &str = "$_siginfo.si_signo";

/// The error of a signal of Linux, by its number.
pub fn of_signal(number: &str) -> Option<Fault> {
    let number: u32 = number.trim().parse().ok()?;
    let name = match number {
        4 => "SIGILL",
        6 => "SIGABRT",
        7 => "SIGBUS",
        8 => "SIGFPE",
        11 => "SIGSEGV",
        _ => {
            return Some(Fault {
                cause: Cause::Other,
                said: format!("signal {number}"),
            });
        }
    };
    of_sign(name)
}

/// The error of a stop at a breakpoint, when it is one VYRON or the
/// debugger put where the errors start: the name of the function says it.
pub fn of_function(name: &str) -> Option<Fault> {
    let cause = match name.rsplit("::").next()? {
        "rust_panic" => Cause::Panic,
        "__cxa_throw" | "_CxxThrowException" => Cause::Thrown,
        _ => return None,
    };
    Some(Fault {
        cause,
        said: String::new(),
    })
}

/// The error the program itself wrote before it stopped, from its last
/// lines: the exception of C++ that nothing caught, the panic of Rust, the
/// assertion that failed. The debugger only knows a signal.
pub fn written<'a>(lines: impl DoubleEndedIterator<Item = &'a str>) -> Option<String> {
    // The lines after the one read, the nearest last.
    let mut after: Vec<&str> = Vec::new();
    for line in lines.rev().take(40) {
        let next = after.iter().rev().map(|l| l.trim()).find(|l| !l.is_empty());
        if let Some((_, rest)) = line.split_once("terminate called after throwing an instance of '")
        {
            let name = rest.trim_end().trim_end_matches('\'');
            let what = next.and_then(|l| l.strip_prefix("what():"));
            return Some(match what {
                Some(what) => format!("{name}: {}", what.trim()),
                None => name.to_owned(),
            });
        }
        if let Some((_, rest)) = line.split_once("uncaught exception of type ") {
            return Some(rest.trim().to_owned());
        }
        if line.starts_with("thread '") && line.contains(" panicked at ") {
            return next.map(str::to_owned);
        }
        if line.contains("Assertion ") && line.contains(" failed") {
            return Some(line.trim().to_owned());
        }
        after.push(line);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fault(cause: Cause, said: &str) -> Fault {
        Fault {
            cause,
            said: said.into(),
        }
    }

    /// What debugpy, lldb-dap and GDB offer, as they write it.
    fn offers(filters: &[(&str, bool)]) -> Value {
        let list: Vec<Value> = filters
            .iter()
            .map(|(name, on)| json!({ "filter": name, "label": name, "default": on }))
            .collect();
        json!({ "exceptionBreakpointFilters": list })
    }

    #[test]
    fn the_errors_nothing_catches_are_asked_for_and_the_others_at_choice() {
        let python = offers(&[
            ("raised", false),
            ("uncaught", true),
            ("userUnhandled", false),
        ]);
        let asked = |c: &Value, every| exception_breakpoints(c, every).unwrap()["filters"].clone();
        assert_eq!(asked(&python, false), json!(["uncaught"]));
        assert_eq!(asked(&python, true), json!(["raised", "uncaught"]));
        let lldb = offers(&[
            ("cpp_catch", false),
            ("cpp_throw", false),
            ("swift_throw", false),
        ]);
        assert_eq!(asked(&lldb, false), json!([]));
        assert_eq!(asked(&lldb, true), json!(["cpp_throw"]));
        // Those of Ada would be refused in a program of C++.
        let gdb = json!({ "exceptionBreakpointFilters": [
            { "filter": "assert" }, { "filter": "exception" }, { "filter": "throw" },
        ]});
        assert_eq!(asked(&gdb, true), json!(["throw"]));
        assert!(can_stop_at_every(&gdb) && can_stop_at_every(&python));
        // One without filter is not asked.
        for none in [
            json!({}),
            json!({ "exceptionBreakpointFilters": [] }),
            Value::Null,
        ] {
            assert_eq!(exception_breakpoints(&none, true), None);
            assert!(!can_stop_at_every(&none));
        }
    }

    #[test]
    fn a_panic_of_go_is_told_as_go_writes_it() {
        let of = |what: &str, text: &str| {
            let body = json!({ "reason": "exception", "description": what, "text": text });
            let fault = of_stop(Kind::Delve, &body);
            (
                fault.map(|f| f.said),
                question(Kind::Delve, &body).is_some(),
            )
        };
        let told = |said: &str, more| (Some(said.to_owned()), more);
        let index = "runtime error: index out of range [6] with length 2";
        assert_eq!(
            of("panic", &format!("\"{index}\"")),
            told(&format!("panic: {index}"), false)
        );
        // The name of a signal in it says nothing of the stop.
        assert_eq!(
            of("panic", r#""no \"SIGINT\" \u00e9\n\tC:\\ 100%""#),
            told("panic: no \"SIGINT\" é\n\tC:\\ 100%", false)
        );
        assert_eq!(of("panic", ""), told("panic", true));
        assert_eq!(
            of("panic", "\"no price for the tea of..."),
            told("panic: \"no price for the tea of...", true)
        );
        assert_eq!(
            of("fatal error", "\"all goroutines are asleep - deadlock!\""),
            told("fatal error: all goroutines are asleep - deadlock!", false)
        );
        assert_eq!(of("runtime error", "bad\nmore"), told("bad", false));
        assert_eq!(of("invalid command", "Unable to step"), (None, false));
        for unended in ["\"\\\"", "\"\\u12\"", "\"", "\"\\uZZZZ\""] {
            unquoted(unended);
        }
    }

    #[test]
    fn a_panic_that_is_not_told_whole_is_asked_about() {
        let known = |said: &str| Learnt::Known(fault(Cause::Other, said));
        // One of a program: its own words.
        assert_eq!(next_question(AGAIN, Some("false")), Learnt::Ask(ONLY));
        assert_eq!(
            next_question(ONLY, Some("main.item {Name: \"tea\", Price: 3}")),
            known("panic: main.item {Name: \"tea\", Price: 3}")
        );
        // One of a test, that `testing` caught and threw again.
        assert_eq!(next_question(AGAIN, Some("true")), Learnt::Ask(FIRST));
        assert_eq!(
            next_question(FIRST, Some("\"no tea\"")),
            known("panic: no tea")
        );
        // Another Go, that keeps them another way.
        assert_eq!(next_question(AGAIN, None), Learnt::Ask(ONLY));
        assert_eq!(next_question(FIRST, None), Learnt::Ask(ONLY));
        assert_eq!(next_question(ONLY, None), Learnt::Nothing);
        // What it is about may be a boolean.
        assert_eq!(next_question(ONLY, Some("true")), known("panic: true"));
    }

    #[test]
    fn each_debugger_tells_an_error_its_own_way() {
        let python = json!({ "reason": "exception", "text": "ValueError",
            "description": "invalid literal for int() with base 10: 'a b'" });
        assert_eq!(
            of_stop(Kind::Debugpy, &python),
            Some(fault(
                Cause::Other,
                "ValueError: invalid literal for int() with base 10: 'a b'"
            ))
        );
        let rythme = json!({ "reason": "exception", "text": "index 9 is out of range",
            "description": "error: index 9 is out of range" });
        assert_eq!(
            of_stop(Kind::Rythme, &rythme),
            Some(fault(Cause::Other, "index 9 is out of range"))
        );
        let told = |description: &str| {
            let stop = json!({ "reason": "exception", "description": description });
            of_stop(Kind::Lldb, &stop).unwrap()
        };
        assert_eq!(
            told("signal SIGSEGV: address not mapped to object (fault address=0x0)"),
            fault(Cause::Memory, "SIGSEGV")
        );
        assert_eq!(told("signal SIGABRT"), fault(Cause::Abort, "SIGABRT"));
        assert_eq!(
            told("EXC_BAD_ACCESS (code=1, address=0x0)").cause,
            Cause::Memory
        );
        assert_eq!(
            told("Exception 0xc0000094 encountered at address 0x7ff6").cause,
            Cause::Arithmetic
        );
        assert_eq!(told("C++ Throw").cause, Cause::Thrown);
        assert_eq!(
            told("signal SIGUSR1"),
            fault(Cause::Other, "signal SIGUSR1")
        );
        // GDB does not name the signal: its number comes after.
        let gdb = json!({ "reason": "signal", "threadId": 1 });
        assert_eq!(of_stop(Kind::Gdb, &gdb), Some(fault(Cause::Other, "")));
        assert_eq!(of_signal("11"), Some(fault(Cause::Memory, "SIGSEGV")));
        assert_eq!(of_signal("10"), Some(fault(Cause::Other, "signal 10")));
        assert_eq!(of_signal("void"), None);
        assert_eq!(
            of_info(
                Kind::Debugpy,
                &json!({ "exceptionId": "KeyError", "description": "'total'" })
            ),
            fault(Cause::Other, "KeyError: 'total'")
        );
    }

    /// What an exception says is written by the program: it may name a
    /// signal, or the exception itself, anywhere.
    #[test]
    fn the_words_of_an_exception_are_kept_whole() {
        let said = |kind: Kind, name: &str, message: &str| {
            let stop = json!({ "reason": "exception", "text": name, "description": message });
            assert_eq!(reason(kind, &stop), "exception", "{message}");
            let fault = of_stop(kind, &stop).unwrap();
            assert_eq!(fault.cause, Cause::Other, "{message}");
            let info = json!({ "exceptionId": name, "description": message });
            assert_eq!(of_info(kind, &info), fault);
            fault.said
        };
        // Of `subprocess.run`, when the program it starts dies of a signal.
        for signal in ["SIGSEGV: 11", "SIGINT: 2", "SIGSTOP: 19"] {
            let message = format!("Command '['./shop']' died with <Signals.{signal}>.");
            assert_eq!(
                said(Kind::Debugpy, "CalledProcessError", &message),
                format!("CalledProcessError: {message}")
            );
        }
        for (name, message) in [
            (
                "OperationalError",
                "(sqlite3.OperationalError) no such table: users",
            ),
            ("Exception", "Unhandled Exception in worker 3"),
            ("Error", "Errors in 3 files"),
        ] {
            assert_eq!(
                said(Kind::Debugpy, name, message),
                format!("{name}: {message}")
            );
        }
        // The name alone, or already before the message: it is not said twice.
        for (name, message, whole) in [
            ("KeyError", "", "KeyError"),
            ("KeyError", "KeyError", "KeyError"),
            ("KeyError", "KeyError: 'tea'", "KeyError: 'tea'"),
        ] {
            assert_eq!(said(Kind::Debugpy, name, message), whole);
        }
        assert_eq!(
            said(Kind::Rythme, "no SIGINT here", "error: no SIGINT here"),
            "no SIGINT here"
        );
    }

    #[test]
    fn a_pause_and_a_breakpoint_are_not_errors() {
        let pause = json!({ "reason": "exception", "description": "signal SIGSTOP" });
        assert_eq!(reason(Kind::Lldb, &pause), "pause");
        assert_eq!(of_stop(Kind::Lldb, &pause), None);
        assert_eq!(
            of_stop(Kind::Lldb, &json!({ "reason": "breakpoint" })),
            None
        );
        assert_eq!(of_stop(Kind::Lldb, &json!({})), None);
        assert_eq!(of_function("main"), None);
        assert_eq!(
            of_function("std::panicking::rust_panic").map(|f| f.cause),
            Some(Cause::Panic)
        );
        assert_eq!(
            of_function("__cxa_throw").map(|f| f.cause),
            Some(Cause::Thrown)
        );
    }

    #[test]
    fn the_program_says_more_than_its_signal() {
        let said = |text: &str| written(text.lines());
        assert_eq!(
            said(
                "caught\nterminate called after throwing an instance of 'std::out_of_range'\n  what():  __n (which is 13) >= this->size()\n"
            )
            .as_deref(),
            Some("std::out_of_range: __n (which is 13) >= this->size()")
        );
        assert_eq!(
            said("terminate called after throwing an instance of 'int'\n").as_deref(),
            Some("int")
        );
        assert_eq!(
            said("libc++abi: terminating due to uncaught exception of type std::runtime_error: no stock\n")
                .as_deref(),
            Some("std::runtime_error: no stock")
        );
        for thread in ["thread 'main' (16325)", "thread 'main'"] {
            let text = format!(
                "\n{thread} panicked at src/main.rs:1:50:\nindex out of bounds: the len is 2\nnote: run with `RUST_BACKTRACE=1`\n"
            );
            assert_eq!(
                said(&text).as_deref(),
                Some("index out of bounds: the len is 2")
            );
        }
        assert_eq!(
            said("shop: shop.c:4: main: Assertion `n > 0' failed.\n").as_deref(),
            Some("shop: shop.c:4: main: Assertion `n > 0' failed.")
        );
        assert_eq!(said("10\n"), None);
    }
}
