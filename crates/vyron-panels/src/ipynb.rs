//! Jupyter notebooks (`.ipynb`): their cells read, and written back as
//! Jupyter writes them (keys in order, one space of indentation, the lines
//! of each text kept as a list); and a Python of the computer to run their
//! code, cell after cell, with the variables kept from one to the next —
//! without Jupyter.

use serde_json::{Map, Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};

/// What a cell holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellKind {
    /// Code, to run.
    Code,
    /// Text, in Markdown.
    Markdown,
    /// Text left as it is.
    Raw,
}

/// What an output shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    /// What was printed; `error` for the error stream.
    Stream {
        /// Whether it is the error stream.
        error: bool,
        /// The text.
        text: String,
    },
    /// A value, as text.
    Text(String),
    /// A picture, in PNG.
    Image(Vec<u8>),
    /// An error, with where it happened.
    Error {
        /// Its name (`ZeroDivisionError`).
        name: String,
        /// Its message.
        value: String,
        /// The calls that led to it, colors taken out.
        trace: String,
    },
}

/// An output of a cell: what it shows, and how it is written in the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    /// What it shows.
    pub shown: Shown,
    raw: Value,
}

/// A cell of a notebook.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// What it holds.
    pub kind: CellKind,
    /// Its text.
    pub source: String,
    /// What running it gave.
    pub outputs: Vec<Output>,
    /// The number of its last run.
    pub count: Option<u64>,
    raw: Map<String, Value>,
}

/// A notebook.
#[derive(Debug, Clone, PartialEq)]
pub struct Notebook {
    /// Its cells, in order.
    pub cells: Vec<Cell>,
    /// The language of its code, as it says (`python`).
    pub language: String,
    raw: Map<String, Value>,
}

/// A text of the format: a string, or a list of strings to join.
fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts.iter().filter_map(Value::as_str).collect(),
        _ => String::new(),
    }
}

/// A text as the format keeps it: one string for each line.
fn lines_of(text: &str) -> Value {
    Value::Array(
        text.split_inclusive('\n')
            .map(|l| Value::String(l.to_owned()))
            .collect(),
    )
}

/// A text without the escape codes that color terminals.
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

impl Output {
    /// An output read from the file.
    fn read(raw: Value) -> Option<Output> {
        let kind = raw.get("output_type")?.as_str()?;
        let shown = match kind {
            "stream" => Shown::Stream {
                error: raw.get("name").and_then(Value::as_str) == Some("stderr"),
                text: text_of(raw.get("text")?),
            },
            "execute_result" | "display_data" => {
                let data = raw.get("data")?;
                let png = data
                    .get("image/png")
                    .map(text_of)
                    .and_then(|b| decode_base64(&b));
                match png {
                    Some(bytes) => Shown::Image(bytes),
                    None => Shown::Text(data.get("text/plain").map(text_of).unwrap_or_default()),
                }
            }
            "error" => Shown::Error {
                name: raw.get("ename").and_then(Value::as_str)?.to_owned(),
                value: raw
                    .get("evalue")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                trace: raw
                    .get("traceback")
                    .and_then(Value::as_array)
                    .map(|lines| {
                        lines
                            .iter()
                            .filter_map(Value::as_str)
                            .map(strip_ansi)
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default(),
            },
            _ => return None,
        };
        Some(Output { shown, raw })
    }

    /// What was printed.
    pub fn stream(error: bool, text: &str) -> Output {
        let name = if error { "stderr" } else { "stdout" };
        Output {
            shown: Shown::Stream {
                error,
                text: text.to_owned(),
            },
            raw: json!({"output_type": "stream", "name": name, "text": lines_of(text)}),
        }
    }

    /// The value of the last line of a cell, run as number `count`.
    pub fn result(text: &str, count: u64) -> Output {
        Output {
            shown: Shown::Text(text.to_owned()),
            raw: json!({
                "output_type": "execute_result",
                "execution_count": count,
                "data": {"text/plain": lines_of(text)},
                "metadata": {},
            }),
        }
    }

    /// A picture, given in base64.
    pub fn image(base64: &str) -> Option<Output> {
        let bytes = decode_base64(base64)?;
        Some(Output {
            shown: Shown::Image(bytes),
            raw: json!({
                "output_type": "display_data",
                "data": {"image/png": base64, "text/plain": ["<Figure>"]},
                "metadata": {},
            }),
        })
    }

    /// An error.
    pub fn error(name: &str, value: &str, trace: &str) -> Output {
        Output {
            shown: Shown::Error {
                name: name.to_owned(),
                value: value.to_owned(),
                trace: trace.to_owned(),
            },
            raw: json!({
                "output_type": "error",
                "ename": name,
                "evalue": value,
                "traceback": trace.lines().collect::<Vec<_>>(),
            }),
        }
    }
}

/// A value with the keys of each object in order, as Jupyter writes them.
fn sorted(v: Value) -> Value {
    match v {
        Value::Object(o) => {
            let mut pairs: Vec<(String, Value)> = o.into_iter().collect();
            pairs.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(pairs.into_iter().map(|(k, v)| (k, sorted(v))).collect())
        }
        Value::Array(a) => Value::Array(a.into_iter().map(sorted).collect()),
        other => other,
    }
}

/// Bytes written in base64, line breaks allowed.
fn decode_base64(text: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let clean: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD.decode(clean).ok()
}

impl Cell {
    /// A new empty cell.
    pub fn new(kind: CellKind) -> Cell {
        let mut id = [0u8; 4];
        let _ = getrandom::fill(&mut id);
        let mut raw = Map::new();
        raw.insert(
            "id".into(),
            Value::String(id.iter().map(|b| format!("{b:02x}")).collect()),
        );
        raw.insert("metadata".into(), json!({}));
        Cell {
            kind,
            source: String::new(),
            outputs: Vec::new(),
            count: None,
            raw,
        }
    }

    /// Adds an output; what is printed joins what was printed just before.
    pub fn push_output(&mut self, output: Output) {
        if let (
            Some(Output {
                shown: Shown::Stream { error, text },
                ..
            }),
            Shown::Stream {
                error: e2,
                text: more,
            },
        ) = (self.outputs.last(), &output.shown)
            && error == e2
        {
            let joined = format!("{text}{more}");
            let error = *error;
            self.outputs.pop();
            self.outputs.push(Output::stream(error, &joined));
            return;
        }
        self.outputs.push(output);
    }

    fn read(v: &Value) -> Option<Cell> {
        let raw = v.as_object()?.clone();
        let kind = match raw.get("cell_type")?.as_str()? {
            "code" => CellKind::Code,
            "markdown" => CellKind::Markdown,
            _ => CellKind::Raw,
        };
        Some(Cell {
            kind,
            source: raw.get("source").map(text_of).unwrap_or_default(),
            outputs: raw
                .get("outputs")
                .and_then(Value::as_array)
                .map(|o| o.iter().cloned().filter_map(Output::read).collect())
                .unwrap_or_default(),
            count: raw.get("execution_count").and_then(Value::as_u64),
            raw,
        })
    }

    fn write(&self, with_ids: bool) -> Value {
        let mut o = self.raw.clone();
        let kind = match self.kind {
            CellKind::Code => "code",
            CellKind::Markdown => "markdown",
            CellKind::Raw => "raw",
        };
        o.insert("cell_type".into(), kind.into());
        o.insert("source".into(), lines_of(&self.source));
        o.entry("metadata").or_insert_with(|| json!({}));
        if !with_ids {
            o.remove("id");
        }
        if self.kind == CellKind::Code {
            o.insert(
                "outputs".into(),
                Value::Array(self.outputs.iter().map(|x| x.raw.clone()).collect()),
            );
            o.insert(
                "execution_count".into(),
                self.count.map_or(Value::Null, Value::from),
            );
        } else {
            o.remove("outputs");
            o.remove("execution_count");
        }
        Value::Object(o)
    }
}

impl Notebook {
    /// A new notebook in Python, with one empty cell of code.
    pub fn new() -> Notebook {
        let raw = json!({
            "nbformat": 4,
            "nbformat_minor": 5,
            "metadata": {
                "kernelspec": {"display_name": "Python 3", "language": "python", "name": "python3"},
                "language_info": {"name": "python"},
            },
        });
        Notebook {
            cells: vec![Cell::new(CellKind::Code)],
            language: "python".into(),
            raw: raw.as_object().cloned().unwrap_or_default(),
        }
    }

    /// Reads a notebook; says what is wrong with one it cannot read.
    pub fn parse(text: &str) -> Result<Notebook, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let mut raw = v.as_object().ok_or("not a notebook")?.clone();
        let format = raw.get("nbformat").and_then(Value::as_u64).unwrap_or(0);
        if format < 4 {
            return Err(format!("nbformat {format}: only version 4 is read"));
        }
        let cells = raw
            .get("cells")
            .and_then(Value::as_array)
            .ok_or("no cells")?
            .iter()
            .filter_map(Cell::read)
            .collect();
        let meta = raw.get("metadata");
        let language = meta
            .and_then(|m| m.pointer("/kernelspec/language"))
            .or_else(|| meta.and_then(|m| m.pointer("/language_info/name")))
            .and_then(Value::as_str)
            .unwrap_or("python")
            .to_ascii_lowercase();
        raw.remove("cells");
        Ok(Notebook {
            cells,
            language,
            raw,
        })
    }

    /// The notebook as Jupyter writes it.
    pub fn to_json(&self) -> String {
        let minor = self
            .raw
            .get("nbformat_minor")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let mut o = self.raw.clone();
        o.insert(
            "cells".into(),
            Value::Array(self.cells.iter().map(|c| c.write(minor >= 5)).collect()),
        );
        let mut out = Vec::new();
        let formatter = serde_json::ser::PrettyFormatter::with_indent(b" ");
        let mut ser = serde_json::Serializer::with_formatter(&mut out, formatter);
        let _ = serde::Serialize::serialize(&sorted(Value::Object(o)), &mut ser);
        let mut text = String::from_utf8(out).unwrap_or_default();
        text.push('\n');
        text
    }

    /// Whether its code is Python, the language VYRON runs.
    pub fn is_python(&self) -> bool {
        self.language.starts_with("python")
    }
}

impl Default for Notebook {
    fn default() -> Self {
        Notebook::new()
    }
}

// ── Running the code ────────────────────────────────────────────────────

/// What the Python running the cells says.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// An output of the cell being run.
    Output(Output),
    /// The cell is done: it was run as number `count`.
    Done {
        /// Its number.
        count: u64,
    },
    /// The Python stopped.
    Stopped(String),
}

/// The program that runs the cells, in the Python of the computer: it runs
/// each cell it reads in the same variables, shows the value of its last
/// line, and the figures of matplotlib as pictures.
const DRIVER: &str = r#"
import ast, base64, builtins, io, json, linecache, os, sys, traceback
_proto = os.fdopen(os.dup(1), "w", encoding="utf-8")
os.dup2(2, 1)
def _emit(obj):
    _proto.write(json.dumps(obj) + "\n")
    _proto.flush()
class _Stream(io.TextIOBase):
    def __init__(self, name):
        self.name = name
    def writable(self):
        return True
    def write(self, s):
        if s:
            _emit({"stream": self.name, "text": s})
        return len(s)
def _show(value):
    if value is None:
        return
    png = getattr(value, "_repr_png_", None)
    if callable(png):
        try:
            data = png()
            if data:
                if isinstance(data, bytes):
                    data = base64.b64encode(data).decode()
                _emit({"png": data})
                return
        except Exception:
            pass
    try:
        text = repr(value)
    except Exception as e:
        text = "<repr failed: %s>" % e
    _emit({"result": text})
def _figures():
    plt = sys.modules.get("matplotlib.pyplot")
    if plt is None:
        return
    for n in plt.get_fignums():
        buf = io.BytesIO()
        plt.figure(n).savefig(buf, format="png", bbox_inches="tight")
        _emit({"png": base64.b64encode(buf.getvalue()).decode()})
    plt.close("all")
def _input(prompt=""):
    raise RuntimeError("input() cannot read the keyboard in a notebook cell")
_ns = {"__name__": "__main__", "display": _show}
builtins.input = _input
sys.stdout = _Stream("stdout")
sys.stderr = _Stream("stderr")
_count = 0
for _line in sys.__stdin__:
    try:
        _code = json.loads(_line)["code"]
    except Exception:
        continue
    _count += 1
    _name = "<cell %d>" % _count
    linecache.cache[_name] = (len(_code), None, _code.splitlines(True), _name)
    try:
        _tree = ast.parse(_code, _name, "exec")
        _last = None
        if _tree.body and isinstance(_tree.body[-1], ast.Expr):
            _last = ast.Expression(_tree.body.pop().value)
        exec(compile(_tree, _name, "exec"), _ns)
        if _last is not None:
            _value = eval(compile(_last, _name, "eval"), _ns)
            _show(_value)
            if _value is not None:
                _ns["_"] = _value
        _figures()
    except BaseException as _e:
        _frames = [f for f in traceback.extract_tb(_e.__traceback__) if f.filename != "<string>"]
        _trace = "".join(traceback.format_list(_frames))
        _trace += "".join(traceback.format_exception_only(type(_e), _e))
        _emit({"error": {"name": type(_e).__name__, "value": str(_e), "trace": _trace}})
    _emit({"done": _count})
"#;

/// A line of the driver, read.
fn event_of(line: &str, count: &mut u64) -> Option<Event> {
    let v: Value = serde_json::from_str(line).ok()?;
    if let Some(text) = v.get("text").and_then(Value::as_str) {
        let error = v.get("stream").and_then(Value::as_str) == Some("stderr");
        return Some(Event::Output(Output::stream(error, text)));
    }
    if let Some(text) = v.get("result").and_then(Value::as_str) {
        return Some(Event::Output(Output::result(text, *count + 1)));
    }
    if let Some(png) = v.get("png").and_then(Value::as_str) {
        return Output::image(png).map(Event::Output);
    }
    if let Some(e) = v.get("error") {
        let s = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or_default();
        return Some(Event::Output(Output::error(
            s("name"),
            s("value"),
            s("trace"),
        )));
    }
    let done = v.get("done").and_then(Value::as_u64)?;
    *count = done;
    Some(Event::Done { count: done })
}

/// The Python to run the cells of a notebook in `dir`: the virtual
/// environment of the project first, then the one of the computer.
pub fn python_for(dir: &Path) -> Option<PathBuf> {
    let mut d = Some(dir);
    while let Some(here) = d {
        for venv in [".venv", "venv", "env"] {
            let p = if cfg!(windows) {
                here.join(venv).join("Scripts").join("python.exe")
            } else {
                here.join(venv).join("bin").join("python")
            };
            if p.is_file() {
                return Some(p);
            }
        }
        d = here.parent();
    }
    // On Windows, `python3` is often the stub that opens the Store.
    let names = if cfg!(windows) {
        ["python", "python3"]
    } else {
        ["python3", "python"]
    };
    names.into_iter().find_map(vyron_core::process::find)
}

/// A Python running the cells of one notebook.
pub struct Kernel {
    child: Child,
    stdin: ChildStdin,
    events: Receiver<Event>,
    /// The Python it runs.
    pub python: PathBuf,
}

impl Kernel {
    /// Starts a Python in `dir`; `wake` is called when it says something.
    pub fn start(
        dir: &Path,
        wake: impl Fn() + Send + Sync + Clone + 'static,
    ) -> Result<Kernel, String> {
        let python = python_for(dir).ok_or("python")?;
        let mut command = Command::new(&python);
        command
            .args(["-u", "-c", DRIVER])
            .current_dir(dir)
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUNBUFFERED", "1")
            .env("MPLBACKEND", "Agg")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let stdin = child.stdin.take().ok_or("stdin")?;
        let stdout = child.stdout.take().ok_or("stdout")?;
        let stderr = child.stderr.take().ok_or("stderr")?;
        let (tx, events) = channel();
        let send = |tx: &Sender<Event>, e: Event, wake: &dyn Fn()| {
            let _ = tx.send(e);
            wake();
        };
        let (tx_out, wake_out) = (tx.clone(), wake.clone());
        let read = std::thread::Builder::new()
            .name("vyron-notebook-stdout".into())
            .spawn(move || {
                let (tx, wake) = (tx_out, wake_out);
                let mut count = 0;
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    if let Some(e) = event_of(&line, &mut count) {
                        send(&tx, e, &wake);
                    }
                }
                send(&tx, Event::Stopped(String::new()), &wake);
            })
            .and_then(|_| {
                std::thread::Builder::new()
                    .name("vyron-notebook-stderr".into())
                    .spawn(move || {
                        // What escapes Python's own streams (a library in C), as errors.
                        for line in BufReader::new(stderr).lines() {
                            let Ok(line) = line else { break };
                            send(
                                &tx,
                                Event::Output(Output::stream(true, &format!("{line}\n"))),
                                &wake,
                            );
                        }
                    })
            });
        if let Err(e) = read {
            // A computer that cannot start a thread: no Python left unread.
            let _ = child.kill();
            let _ = child.wait();
            return Err(e.to_string());
        }
        Ok(Kernel {
            child,
            stdin,
            events,
            python,
        })
    }

    /// Runs the code of a cell; its outputs come as events.
    pub fn run(&mut self, code: &str) -> Result<(), String> {
        let line = json!({ "code": code }).to_string();
        writeln!(self.stdin, "{line}")
            .and_then(|()| self.stdin.flush())
            .map_err(|e| e.to_string())
    }

    /// What it said since the last time.
    pub fn poll(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r##"{
 "cells": [
  {
   "cell_type": "markdown",
   "id": "a1",
   "metadata": {},
   "source": [
    "# Title\n",
    "Some text"
   ]
  },
  {
   "cell_type": "code",
   "execution_count": 3,
   "id": "b2",
   "metadata": {"tags": ["keep"]},
   "outputs": [
    {
     "name": "stdout",
     "output_type": "stream",
     "text": ["hello\n"]
    },
    {
     "ename": "ZeroDivisionError",
     "evalue": "division by zero",
     "output_type": "error",
     "traceback": ["\u001b[0;31mZeroDivisionError\u001b[0m: division by zero"]
    }
   ],
   "source": "print('hello')\n1/0"
  }
 ],
 "metadata": {"kernelspec": {"language": "python", "name": "python3"}},
 "nbformat": 4,
 "nbformat_minor": 5
}"##;

    #[test]
    fn reads_and_writes_back_as_jupyter_does() {
        let nb = Notebook::parse(SAMPLE).unwrap();
        assert!(nb.is_python());
        assert_eq!(nb.cells.len(), 2);
        assert_eq!(nb.cells[0].source, "# Title\nSome text");
        assert_eq!(nb.cells[1].count, Some(3));
        assert_eq!(
            nb.cells[1].outputs[0].shown,
            Shown::Stream {
                error: false,
                text: "hello\n".into()
            }
        );
        let Shown::Error { trace, .. } = &nb.cells[1].outputs[1].shown else {
            panic!("an error");
        };
        assert_eq!(trace, "ZeroDivisionError: division by zero", "colors out");
        // Written back: the same notebook, its metadata kept.
        let text = nb.to_json();
        assert!(text.starts_with("{\n \"cells\": [\n"), "{text}");
        assert!(text.contains("\"tags\""));
        assert!(text.contains("\"print('hello')\\n\",\n"));
        assert_eq!(Notebook::parse(&text).unwrap().to_json(), text, "stable");
        assert_eq!(
            Notebook::parse(&text).unwrap().cells[1].source,
            nb.cells[1].source
        );
        assert!(Notebook::parse("{\"nbformat\": 3, \"cells\": []}").is_err());
    }

    #[test]
    fn new_cells_and_outputs_are_written_in_the_format() {
        let mut nb = Notebook::new();
        nb.cells[0].source = "x = 2\nx * 21".into();
        nb.cells[0].outputs = vec![Output::result("42", 1)];
        nb.cells[0].count = Some(1);
        let mut md = Cell::new(CellKind::Markdown);
        md.source = "Notes".into();
        nb.cells.push(md);
        let back = Notebook::parse(&nb.to_json()).unwrap();
        assert_eq!(back.cells[0].outputs[0].shown, Shown::Text("42".into()));
        assert_eq!(back.cells[1].kind, CellKind::Markdown);
        assert!(nb.to_json().contains("\"id\""), "nbformat 4.5 has ids");
    }

    #[test]
    fn runs_cells_in_the_same_variables() {
        let dir = std::env::temp_dir();
        let Ok(mut k) = Kernel::start(&dir, || {}) else {
            return; // No Python here.
        };
        let wait = |k: &mut Kernel| {
            let mut got = Vec::new();
            let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while std::time::Instant::now() < end {
                for e in k.poll() {
                    let done = matches!(e, Event::Done { .. } | Event::Stopped(_));
                    got.push(e);
                    if done {
                        return got;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            got
        };
        k.run("x = 6\nprint('six')\nx * 7").unwrap();
        let got = wait(&mut k);
        assert!(
            got.contains(&Event::Output(Output::stream(false, "six"))),
            "{got:?}"
        );
        assert!(
            got.contains(&Event::Output(Output::result("42", 1))),
            "{got:?}"
        );
        assert_eq!(got.last(), Some(&Event::Done { count: 1 }));
        k.run("x / 0").unwrap();
        let got = wait(&mut k);
        let error = got.iter().find_map(|e| match e {
            Event::Output(Output {
                shown: Shown::Error { name, trace, .. },
                ..
            }) => Some((name.clone(), trace.clone())),
            _ => None,
        });
        let (name, trace) = error.expect("an error");
        assert_eq!(name, "ZeroDivisionError");
        assert!(trace.contains("<cell 2>"), "{trace}");
        assert!(!trace.contains("<string>"), "the driver is hidden: {trace}");
    }
}
