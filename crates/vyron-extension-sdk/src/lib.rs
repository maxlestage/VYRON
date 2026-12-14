//! The official SDK for writing VYRON extensions in Rust.
//!
//! An extension is a WebAssembly module that VYRON runs in a sandbox: it
//! sees nothing of the system, only what a command is run on, and may do
//! only what its `extension.toml` asks and the user accepted.
//!
//! ```ignore
//! use vyron_extension::{Context, Reply};
//!
//! fn run(cx: Context) -> Reply {
//!     match cx.command.as_str() {
//!         "upper" => Reply::replace(cx.selection().to_uppercase()),
//!         _ => Reply::nothing(),
//!     }
//! }
//!
//! vyron_extension::extension!(run);
//! ```
//!
//! Built with `cargo build --release --target wasm32-unknown-unknown`
//! as a `cdylib`, the `.wasm` goes beside the `extension.toml`.
//!
//! This SDK writes extensions for version [`API_MAJOR`].[`API_MINOR`] of
//! the interface: the module says so to VYRON, and the `extension.toml`
//! must say the same, `api = "1.0"`. A VYRON runs an extension made for
//! the same major version and the same or an earlier minor one.

mod json;

/// The major version of the interface this SDK writes extensions for: it
/// changes when something is changed or removed.
pub const API_MAJOR: u16 = 1;
/// The minor version of the interface this SDK writes extensions for: it
/// changes when something is only added.
pub const API_MINOR: u16 = 0;

pub use json::{Value, parse_object};

/// What a command is run on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Context {
    /// The command, by its id in `extension.toml`.
    pub command: String,
    /// The language of the document: `rust`, `python`… empty for none.
    pub language: String,
    /// The language of the interface, to write messages in: `en`, `fr`,
    /// `es`.
    pub locale: String,
    /// The selected text, or the word at the caret when nothing is
    /// selected, which an answer then replaces; with the permission `editor.read` only.
    pub selection: Option<String>,
    /// The whole document; with the permission `editor.read` only.
    pub text: Option<String>,
    /// The path of the document in the project; with `editor.read` only.
    pub path: Option<String>,
}

impl Context {
    /// Reads what VYRON sends, in JSON.
    pub fn from_json(json: &str) -> Option<Context> {
        let object = parse_object(json)?;
        let get = |key: &str| {
            object
                .iter()
                .find(|(k, _)| k == key)
                .and_then(|(_, v)| match v {
                    Value::String(s) => Some(s.clone()),
                    Value::Null => None,
                })
        };
        Some(Context {
            command: get("command").unwrap_or_default(),
            language: get("language").unwrap_or_default(),
            locale: get("locale").unwrap_or_else(|| "en".into()),
            selection: get("selection"),
            text: get("text"),
            path: get("path"),
        })
    }

    /// The selected text, empty when there is none or it may not be read.
    pub fn selection(&self) -> &str {
        self.selection.as_deref().unwrap_or_default()
    }

    /// The selection, or the whole document when it is empty.
    pub fn selection_or_text(&self) -> &str {
        match self.selection.as_deref() {
            Some(s) if !s.is_empty() => s,
            _ => self.text.as_deref().unwrap_or_default(),
        }
    }
}

/// What a command answers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reply {
    /// The text to put in place of the selection, or at the caret; needs
    /// the permission `editor.write`.
    pub replace_selection: Option<String>,
    /// A message to show; needs the permission `notify`.
    pub notify: Option<String>,
}

impl Reply {
    /// Nothing to do.
    pub fn nothing() -> Reply {
        Reply::default()
    }

    /// Puts a text in place of the selection, or at the caret.
    pub fn replace(text: impl Into<String>) -> Reply {
        Reply {
            replace_selection: Some(text.into()),
            notify: None,
        }
    }

    /// Shows a message.
    pub fn notify(message: impl Into<String>) -> Reply {
        Reply {
            replace_selection: None,
            notify: Some(message.into()),
        }
    }

    /// Also shows a message.
    pub fn and_notify(mut self, message: impl Into<String>) -> Reply {
        self.notify = Some(message.into());
        self
    }

    /// The answer, in JSON.
    pub fn to_json(&self) -> String {
        let mut out = String::from("{");
        let mut first = true;
        for (key, value) in [
            ("replace_selection", &self.replace_selection),
            ("notify", &self.notify),
        ] {
            if let Some(value) = value {
                if !first {
                    out.push(',');
                }
                first = false;
                json::write_string(&mut out, key);
                out.push(':');
                json::write_string(&mut out, value);
            }
        }
        out.push('}');
        out
    }
}

/// Why a file of the project could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    /// The extension has no permission `project.read`.
    Refused,
    /// There is no such file in the project, or no project.
    NotFound,
    /// The file is too large.
    TooBig,
}

/// Writes a line in the log of VYRON.
pub fn log(line: &str) {
    host::log(line);
}

/// Reads a file of the open project, by its path in it; needs the
/// permission `project.read`.
pub fn read_file(path: &str) -> Result<String, ReadError> {
    host::read_file(path)
}

#[cfg(target_arch = "wasm32")]
mod host {
    use super::ReadError;

    #[link(wasm_import_module = "vyron")]
    unsafe extern "C" {
        #[link_name = "log"]
        fn vyron_log(ptr: *const u8, len: usize);
        #[link_name = "read_file"]
        fn vyron_read_file(ptr: *const u8, len: usize) -> i64;
    }

    pub fn log(line: &str) {
        // SAFETY: VYRON only reads `len` bytes at `ptr`.
        unsafe { vyron_log(line.as_ptr(), line.len()) }
    }

    pub fn read_file(path: &str) -> Result<String, ReadError> {
        // SAFETY: VYRON only reads `len` bytes at `ptr`.
        let packed = unsafe { vyron_read_file(path.as_ptr(), path.len()) };
        match packed {
            -1 => Err(ReadError::Refused),
            -3 => Err(ReadError::TooBig),
            p if p < 0 => Err(ReadError::NotFound),
            p => {
                let bytes = crate::__take(p as u64);
                Ok(String::from_utf8_lossy(&bytes).into_owned())
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod host {
    use super::ReadError;

    pub fn log(_line: &str) {}

    pub fn read_file(_path: &str) -> Result<String, ReadError> {
        Err(ReadError::NotFound)
    }
}

/// The version of the interface, as VYRON reads it: the major version in
/// the 16 high bits, the minor one in the 16 low bits. Called by
/// [`extension!`].
#[doc(hidden)]
pub fn __api() -> u32 {
    (u32::from(API_MAJOR) << 16) | u32::from(API_MINOR)
}

/// Room for `len` bytes, that VYRON fills: called by [`extension!`].
#[doc(hidden)]
pub fn __alloc(len: u32) -> u32 {
    let mut bytes = Vec::<u8>::with_capacity(len as usize);
    let at = bytes.as_mut_ptr();
    std::mem::forget(bytes);
    at as usize as u32
}

/// The bytes VYRON wrote where [`__alloc`] made room: `packed` holds their
/// address in its 32 high bits and their length in its 32 low bits.
#[doc(hidden)]
pub fn __take(packed: u64) -> Vec<u8> {
    let (at, len) = ((packed >> 32) as usize, (packed & 0xFFFF_FFFF) as usize);
    // SAFETY: `at` comes from `__alloc(len)`, whose capacity is `len`, and
    // VYRON wrote `len` bytes there; the instance ends after the command.
    unsafe { Vec::from_raw_parts(at as *mut u8, len, len) }
}

/// Runs a command: called by [`extension!`].
#[doc(hidden)]
pub fn __run(ptr: u32, len: u32, run: fn(Context) -> Reply) -> u64 {
    let input = __take((u64::from(ptr) << 32) | u64::from(len));
    let Some(cx) = std::str::from_utf8(&input)
        .ok()
        .and_then(Context::from_json)
    else {
        return 0;
    };
    let reply = run(cx);
    if reply == Reply::nothing() {
        return 0;
    }
    let out = reply.to_json().into_bytes().into_boxed_slice();
    let len = out.len() as u64;
    let at = Box::leak(out).as_ptr() as usize as u64;
    (at << 32) | len
}

/// Makes a function `fn(Context) -> Reply` the extension: it exports what
/// VYRON calls.
#[macro_export]
macro_rules! extension {
    ($run:path) => {
        /// The version of the interface this extension was made for.
        #[unsafe(no_mangle)]
        pub extern "C" fn vyron_api() -> u32 {
            $crate::__api()
        }

        /// Room for what VYRON sends.
        #[unsafe(no_mangle)]
        pub extern "C" fn vyron_alloc(len: u32) -> u32 {
            $crate::__alloc(len)
        }

        /// Runs a command.
        #[unsafe(no_mangle)]
        pub extern "C" fn vyron_run(ptr: u32, len: u32) -> u64 {
            $crate::__run(ptr, len, $run)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_vyron_sends() {
        let cx = Context::from_json(
            r#"{"command":"upper","language":"rust","locale":"fr","selection":"a\"b\\cé😀","path":null}"#,
        )
        .unwrap();
        assert_eq!(cx.command, "upper");
        assert_eq!(cx.language, "rust");
        assert_eq!(cx.locale, "fr");
        assert_eq!(cx.selection(), "a\"b\\cé😀");
        assert_eq!(cx.path, None);
        assert_eq!(cx.selection_or_text(), "a\"b\\cé😀");
        assert_eq!(Context::from_json("[1]"), None);
        assert_eq!(Context::from_json(r#"{"a":"b""#), None);
    }

    #[test]
    fn says_the_version_of_its_interface() {
        assert_eq!(__api(), 0x0001_0000);
        assert_eq!(__api() >> 16, u32::from(API_MAJOR));
        assert_eq!(__api() & 0xFFFF, u32::from(API_MINOR));
    }

    #[test]
    fn answers_in_json() {
        assert_eq!(Reply::nothing().to_json(), "{}");
        assert_eq!(
            Reply::replace("a\n\"é\"\u{1}").and_notify("ok").to_json(),
            r#"{"replace_selection":"a\n\"é\"\u0001","notify":"ok"}"#
        );
        let back = parse_object(&Reply::replace("x\ty").to_json()).unwrap();
        assert_eq!(
            back,
            [("replace_selection".into(), Value::String("x\ty".into()))]
        );
    }
}
