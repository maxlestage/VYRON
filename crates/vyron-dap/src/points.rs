//! Breakpoints that stop only sometimes, or that write a line and let the
//! program go on. The debugger does it when it can; else it is told of a plain
//! breakpoint, and VYRON judges each stop itself.

use crate::adapters::Kind;
use serde_json::{Value, json};

/// A breakpoint, as the person wants it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Point<'a> {
    /// Its line, from 0.
    pub line: usize,
    /// It stops only when this is true; empty: always.
    pub condition: &'a str,
    /// It stops from this time on; 0 and 1: the first.
    pub hits: u32,
    /// It writes this instead of stopping, `{…}` being an expression; empty:
    /// it stops.
    pub says: &'a str,
}

impl Point<'_> {
    /// Whether the debugger, from what it can do (its answer to
    /// `initialize`), leaves it to VYRON to judge.
    pub fn is_ours(&self, kind: Kind, capabilities: &Value) -> bool {
        let lacks = |what: &str| capabilities[what] != true;
        // debugpy counts the times the condition is false too.
        if kind == Kind::Debugpy && self.hits > 1 && !self.condition.is_empty() {
            return true;
        }
        (!self.condition.is_empty() && lacks("supportsConditionalBreakpoints"))
            || (self.hits > 1 && lacks("supportsHitConditionalBreakpoints"))
            || (!self.says.is_empty() && lacks("supportsLogPoints"))
    }

    /// What `setBreakpoints` says of it.
    pub fn asked(&self, kind: Kind, capabilities: &Value) -> Value {
        let mut asked = json!({ "line": self.line + 1 });
        if self.is_ours(kind, capabilities) {
            return asked;
        }
        if !self.condition.is_empty() {
            asked["condition"] = json!(self.condition);
        }
        if self.hits > 1 {
            asked["hitCondition"] = json!(hits(kind, self.hits));
        }
        if !self.says.is_empty() {
            // GDB writes it as it is, and the next line follows it.
            let end = if kind == Kind::Gdb { "\n" } else { "" };
            asked["logMessage"] = json!(format!("{}{end}", self.says));
        }
        asked
    }
}

/// From the time `n` on, as each debugger wants it said.
fn hits(kind: Kind, n: u32) -> String {
    match kind {
        // How many to let go first.
        Kind::Gdb => (n - 1).to_string(),
        Kind::Debugpy | Kind::Delve => format!(">= {n}"),
        // The first that stops; the others follow.
        Kind::Lldb | Kind::Rythme | Kind::Node => n.to_string(),
    }
}

/// Whether the value of a condition is true, as the debugger writes it.
pub fn is_true(value: &str) -> bool {
    let value = value.trim();
    let no = ["false", "nil", "null", "none", "undefined", "0", ""];
    !no.iter().any(|no| value.eq_ignore_ascii_case(no))
}

/// The expression that makes the line to write, for the languages whose texts
/// take a value with `{…}`: Rythme, and Python after an `f`.
pub fn as_text(kind: Kind, says: &str) -> String {
    let mut out = String::from(if kind == Kind::Debugpy { "f\"" } else { "\"" });
    let mut depth = 0usize;
    for c in says.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '"' | '\\' if depth == 0 => out.push('\\'),
            _ => {}
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// A text without the quotes the debugger puts around it.
pub fn unquoted(value: &str) -> &str {
    let within = |quote| value.strip_prefix(quote)?.strip_suffix(quote);
    within('"').or(within('\'')).unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: &str = r#"{"supportsConditionalBreakpoints":true,
        "supportsHitConditionalBreakpoints":true,"supportsLogPoints":true}"#;

    #[test]
    fn each_debugger_hears_the_third_time_its_own_way() {
        let all: Value = serde_json::from_str(ALL).unwrap();
        let point = Point {
            line: 4,
            condition: "total > 2",
            hits: 3,
            says: "",
        };
        let said = |kind| point.asked(kind, &all)["hitCondition"].clone();
        assert_eq!(said(Kind::Gdb), "2");
        assert_eq!(said(Kind::Lldb), "3");
        assert_eq!(said(Kind::Delve), ">= 3");
        // debugpy would count the times the condition is false too.
        assert!(point.is_ours(Kind::Debugpy, &all));
        let any = Point {
            condition: "",
            ..point
        };
        assert_eq!(any.asked(Kind::Debugpy, &all)["hitCondition"], ">= 3");
        let whole = point.asked(Kind::Lldb, &all);
        assert_eq!(whole["condition"], "total > 2");
        assert_eq!(whole["line"], 5);
        assert!(whole.get("logMessage").is_none());
    }

    #[test]
    fn what_a_debugger_cannot_do_is_left_to_vyron() {
        let point = Point {
            line: 0,
            condition: "x",
            hits: 1,
            says: "",
        };
        assert!(point.is_ours(Kind::Rythme, &Value::Null));
        assert_eq!(point.asked(Kind::Rythme, &Value::Null), json!({"line": 1}));
        // A plain one is never ours.
        assert!(!Point::default().is_ours(Kind::Rythme, &Value::Null));
        // It knows conditions, not messages: all of it is ours.
        let some = json!({ "supportsConditionalBreakpoints": true });
        assert!(!point.is_ours(Kind::Rythme, &some));
        let says = Point {
            says: "x = {x}",
            ..point
        };
        assert!(says.is_ours(Kind::Rythme, &some));
        assert_eq!(says.asked(Kind::Rythme, &some), json!({"line": 1}));
    }

    #[test]
    fn false_is_said_in_many_ways() {
        for no in ["false", "False", " nil", "None", "0", "null", ""] {
            assert!(!is_true(no), "{no}");
        }
        for yes in ["true", "True", "1", "\"a\"", "[]", "-1"] {
            assert!(is_true(yes), "{yes}");
        }
    }

    #[test]
    fn a_message_becomes_a_text_of_the_language() {
        assert_eq!(as_text(Kind::Rythme, "x = {x}"), r#""x = {x}""#);
        assert_eq!(
            as_text(Kind::Debugpy, r#"a "b" {t["c"]}"#),
            r#"f"a \"b\" {t["c"]}""#
        );
        assert_eq!(unquoted("\"x = 3\""), "x = 3");
        assert_eq!(unquoted("'x = 3'"), "x = 3");
        assert_eq!(unquoted("3"), "3");
    }
}
