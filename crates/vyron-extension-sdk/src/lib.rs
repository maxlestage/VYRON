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
//!
//! An extension that keeps something ([`keep`]) is of a later version, that
//! both say: `vyron_extension::extension_for!("1.2", run);` and `api = "1.2"`.
//! One that shows a [`panel`] beside the code is of version 1.4, one that says
//! what is wrong in a file ([`problem`]), of version 1.5, one that talks to a
//! [`service`], of version 1.6, and one that says where in a line it is and how
//! serious ([`problem_at`]), or asks for the [`files`] of the project, of
//! version 1.9.

mod json;
pub mod panel;
pub mod service;

/// The major version of the interface this SDK writes extensions for with
/// [`extension!`]: it changes when something is changed or removed.
pub const API_MAJOR: u16 = 1;
/// The minor version of the interface this SDK writes extensions for with
/// [`extension!`]: it changes when something is only added.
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

/// Says what is wrong in the file the command was given, at a line counted
/// from 1: a step of a workflow that runs the command does not pass, and shows
/// it. 200 at most for a command. Of version 1.5.
#[inline]
pub fn problem(line: u32, what: &str) {
    problem_in("", line, what);
}

/// The same, in another file of the project, by its path in it.
#[inline]
pub fn problem_in(path: &str, line: u32, what: &str) {
    host::problem(path, line, what);
}

/// How serious what a command finds is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// It has to be corrected.
    Error = 1,
    /// Something to look at.
    #[default]
    Warning = 2,
    /// Only to know: a step of a workflow passes with it.
    Info = 3,
}

/// Something a command found, at its exact place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Found<'a> {
    /// The file, by its path in the project; empty for the one the command was
    /// given.
    pub path: &'a str,
    /// The line, from 1.
    pub line: u32,
    /// The first character of the line it is about, from 1; 0 for all of it.
    pub from: u32,
    /// The character after the last; 0 for the end of the line.
    pub to: u32,
    /// How serious it is.
    pub kind: Kind,
    /// What is wrong.
    pub what: &'a str,
}

/// Says what is wrong as [`problem`] does, at its exact place in the line, and
/// how serious it is. Of version 1.9.
#[inline]
pub fn problem_at(found: &Found) {
    host::problem_at(found);
}

/// The files of the open project, by their paths in it, as [`read_file`] takes
/// them: 20,000 at most, but those the settings of VYRON
/// leave out and those that keep secrets.
/// Needs the permission `project.read`. Of version 1.9.
#[inline]
pub fn files() -> Result<Vec<String>, ReadError> {
    let list = host::list_files()?;
    Ok(list.lines().map(str::to_owned).collect())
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

/// Where a text is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// For every project.
    Everywhere,
    /// For the project open: another does not see it.
    Project,
}

/// Why nothing could be kept, or read of what was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepError {
    /// The extension has no permission `storage`.
    Refused,
    /// It is asked of the project, and none is open.
    NoProject,
    /// There is no room left: 1 MiB and 1,000 texts for every project, and as
    /// much for each.
    Full,
    /// The name is empty, longer than 200 bytes, or has an end of line.
    BadName,
}

// All that keeps something is `inline`: a module that keeps nothing is then
// built as it was before, and the ones published stay those that were signed.

/// The text kept by this name by an earlier command, none when there is none.
/// No other extension sees it. Needs the permission `storage`, as all that
/// keeps something, and `extension_for!("1.2", run)`.
#[inline]
pub fn kept(place: Place, name: &str) -> Result<Option<String>, KeepError> {
    host::kept(place, name)
}

/// Keeps a text for the next commands, in place of the one of this name. It is
/// written once the command has answered: one that fails keeps nothing.
#[inline]
pub fn keep(place: Place, name: &str, text: &str) -> Result<(), KeepError> {
    host::keep(place, name, text)
}

/// Forgets the text kept by this name.
#[inline]
pub fn forget(place: Place, name: &str) -> Result<(), KeepError> {
    host::forget(place, name)
}

/// The names of the texts kept, in their order.
#[inline]
pub fn kept_names(place: Place) -> Result<Vec<String>, KeepError> {
    host::kept_names(place)
}

#[cfg(target_arch = "wasm32")]
mod host {
    use super::{KeepError, Place, ReadError};

    #[link(wasm_import_module = "vyron")]
    unsafe extern "C" {
        #[link_name = "log"]
        fn vyron_log(ptr: *const u8, len: usize);
        #[link_name = "read_file"]
        fn vyron_read_file(ptr: *const u8, len: usize) -> i64;
        #[link_name = "kept_get"]
        fn vyron_kept_get(place: u32, ptr: *const u8, len: usize) -> i64;
        #[link_name = "kept_set"]
        fn vyron_kept_set(
            place: u32,
            ptr: *const u8,
            len: usize,
            text: *const u8,
            text_len: usize,
        ) -> i64;
        #[link_name = "kept_forget"]
        fn vyron_kept_forget(place: u32, ptr: *const u8, len: usize) -> i64;
        #[link_name = "kept_names"]
        fn vyron_kept_names(place: u32) -> i64;
        #[link_name = "panel_show"]
        fn vyron_panel_show(ptr: *const u8, len: usize) -> i64;
        #[link_name = "panel_field"]
        fn vyron_panel_field(ptr: *const u8, len: usize) -> i64;
        #[link_name = "panel_pressed"]
        fn vyron_panel_pressed() -> i64;
        #[link_name = "problem"]
        fn vyron_problem(path: *const u8, path_len: usize, line: u32, ptr: *const u8, len: usize);
        #[link_name = "problem_at"]
        fn vyron_problem_at(
            path: *const u8,
            path_len: usize,
            line: u32,
            from: u32,
            to: u32,
            kind: u32,
            ptr: *const u8,
            len: usize,
        );
        #[link_name = "list_files"]
        fn vyron_list_files() -> i64;
        #[link_name = "service_call"]
        fn vyron_service_call(ptr: *const u8, len: usize) -> i64;
    }

    #[inline]
    pub fn problem(path: &str, line: u32, what: &str) {
        // SAFETY: VYRON reads the bytes of the two texts before it returns.
        unsafe { vyron_problem(path.as_ptr(), path.len(), line, what.as_ptr(), what.len()) }
    }

    #[inline]
    pub fn problem_at(found: &super::Found) {
        let super::Found { path, what, .. } = found;
        // SAFETY: VYRON reads the bytes of the two texts before it returns.
        unsafe {
            vyron_problem_at(
                path.as_ptr(),
                path.len(),
                found.line,
                found.from,
                found.to,
                found.kind as u32,
                what.as_ptr(),
                what.len(),
            )
        }
    }

    #[inline]
    pub fn list_files() -> Result<String, ReadError> {
        // SAFETY: nothing of the memory is read.
        let packed = unsafe { vyron_list_files() };
        match packed {
            -1 => Err(ReadError::Refused),
            p if p < 0 => Err(ReadError::NotFound),
            p => {
                let bytes = super::__take(p as u64);
                Ok(String::from_utf8_lossy(&bytes).into_owned())
            }
        }
    }

    /// The answer, in JSON; or the number that says why there is none.
    #[inline]
    pub fn service_call(json: &str) -> Result<String, i64> {
        // SAFETY: VYRON only reads `len` bytes at `ptr`.
        let packed = unsafe { vyron_service_call(json.as_ptr(), json.len()) };
        if packed < 0 {
            return Err(packed);
        }
        let bytes = super::__take(packed as u64);
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    #[inline]
    pub fn panel_show(json: &str) -> i64 {
        // SAFETY: VYRON only reads `len` bytes at `ptr`.
        unsafe { vyron_panel_show(json.as_ptr(), json.len()) }
    }

    #[inline]
    pub fn panel_field(name: &str) -> Option<String> {
        // SAFETY: VYRON only reads `len` bytes at `ptr`.
        given(unsafe { vyron_panel_field(name.as_ptr(), name.len()) }).unwrap_or_default()
    }

    #[inline]
    pub fn panel_pressed() -> Option<String> {
        // SAFETY: nothing of the memory is read.
        given(unsafe { vyron_panel_pressed() }).unwrap_or_default()
    }

    #[inline]
    fn at(place: Place) -> u32 {
        match place {
            Place::Everywhere => 0,
            Place::Project => 1,
        }
    }

    /// What VYRON gives, or the number that says why not.
    #[inline]
    fn given(packed: i64) -> Result<Option<String>, KeepError> {
        match packed {
            -2 => Ok(None),
            -1 => Err(KeepError::Refused),
            -5 => Err(KeepError::Full),
            -6 => Err(KeepError::BadName),
            p if p < 0 => Err(KeepError::NoProject),
            p => {
                let bytes = super::__take(p as u64);
                Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
            }
        }
    }

    /// 0 for what was done, or the number that says why not.
    #[inline]
    fn done(said: i64) -> Result<(), KeepError> {
        if said == 0 {
            return Ok(());
        }
        given(said.min(-1)).map(|_| ())
    }

    #[inline]
    pub fn kept(place: Place, name: &str) -> Result<Option<String>, KeepError> {
        // SAFETY: VYRON only reads `len` bytes at `ptr`.
        given(unsafe { vyron_kept_get(at(place), name.as_ptr(), name.len()) })
    }

    #[inline]
    pub fn keep(place: Place, name: &str, text: &str) -> Result<(), KeepError> {
        // SAFETY: VYRON only reads `len` bytes at `ptr`, for the name and for
        // the text.
        done(unsafe {
            vyron_kept_set(
                at(place),
                name.as_ptr(),
                name.len(),
                text.as_ptr(),
                text.len(),
            )
        })
    }

    #[inline]
    pub fn forget(place: Place, name: &str) -> Result<(), KeepError> {
        // SAFETY: VYRON only reads `len` bytes at `ptr`.
        done(unsafe { vyron_kept_forget(at(place), name.as_ptr(), name.len()) })
    }

    #[inline]
    pub fn kept_names(place: Place) -> Result<Vec<String>, KeepError> {
        // SAFETY: nothing of the memory is read.
        let names = given(unsafe { vyron_kept_names(at(place)) })?;
        Ok(names
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect())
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

/// Outside VYRON, in the tests of an extension: no file, and what is kept is
/// for the thread of the test.
#[cfg(not(target_arch = "wasm32"))]
mod host {
    use super::{KeepError, Place, ReadError};
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    thread_local! {
        static KEPT: RefCell<BTreeMap<(bool, String), String>> =
            const { RefCell::new(BTreeMap::new()) };
    }

    fn key(place: Place, name: &str) -> Result<(bool, String), KeepError> {
        if name.is_empty() || name.len() > 200 || name.contains(char::is_control) {
            return Err(KeepError::BadName);
        }
        Ok((place == Place::Project, name.to_owned()))
    }

    #[inline]
    pub fn kept(place: Place, name: &str) -> Result<Option<String>, KeepError> {
        let key = key(place, name);
        Ok(key.map_or(None, |key| KEPT.with_borrow(|kept| kept.get(&key).cloned())))
    }

    #[inline]
    pub fn keep(place: Place, name: &str, text: &str) -> Result<(), KeepError> {
        let key = key(place, name)?;
        KEPT.with_borrow_mut(|kept| kept.insert(key, text.to_owned()));
        Ok(())
    }

    #[inline]
    pub fn forget(place: Place, name: &str) -> Result<(), KeepError> {
        let key = key(place, name)?;
        KEPT.with_borrow_mut(|kept| kept.remove(&key));
        Ok(())
    }

    #[inline]
    pub fn kept_names(place: Place) -> Result<Vec<String>, KeepError> {
        let of_project = place == Place::Project;
        Ok(KEPT.with_borrow(|kept| {
            kept.keys()
                .filter(|(project, _)| *project == of_project)
                .map(|(_, name)| name.clone())
                .collect()
        }))
    }

    /// A test reads the panel itself: [`super::panel::Panel::to_json`].
    #[inline]
    pub fn panel_show(_json: &str) -> i64 {
        0
    }

    #[inline]
    pub fn panel_field(_name: &str) -> Option<String> {
        None
    }

    #[inline]
    pub fn panel_pressed() -> Option<String> {
        None
    }

    #[inline]
    pub fn problem(_path: &str, _line: u32, _what: &str) {}

    pub fn problem_at(_found: &super::Found) {}

    pub fn list_files() -> Result<String, ReadError> {
        Err(ReadError::NotFound)
    }

    /// A test has no service.
    #[inline]
    pub fn service_call(_json: &str) -> Result<String, i64> {
        Err(-1)
    }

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

/// The version an extension says to [`extension_for!`], as VYRON reads it.
#[doc(hidden)]
#[inline]
pub const fn __api_of(version: &str) -> u32 {
    let bytes = version.as_bytes();
    let (mut packed, mut number, mut digits, mut at) = (0, 0, 0, 0);
    while at < bytes.len() {
        match bytes[at] {
            b'.' if digits > 0 && packed == 0 => {
                packed = number << 16;
                (number, digits) = (0, 0);
            }
            digit @ b'0'..=b'9' if digits < 4 => {
                number = number * 10 + (digit - b'0') as u32;
                digits += 1;
            }
            _ => panic!("the version of the interface is like \"1.2\""),
        }
        at += 1;
    }
    assert!(
        packed > 0 && digits > 0,
        "the version of the interface is like \"1.2\""
    );
    packed | number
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

/// The same as [`extension!`], for a later version of the interface, the one
/// its `extension.toml` says: `extension_for!("1.2", run)` for an extension
/// that keeps something.
#[macro_export]
macro_rules! extension_for {
    ($api:literal, $run:path) => {
        /// The version of the interface this extension was made for.
        #[unsafe(no_mangle)]
        pub extern "C" fn vyron_api() -> u32 {
            const { $crate::__api_of($api) }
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
    fn a_later_version_is_said_as_vyron_reads_it() {
        assert_eq!(__api_of("1.0"), __api());
        assert_eq!(__api_of("1.2"), 0x0001_0002);
        assert_eq!(__api_of("12.345"), (12 << 16) | 345);
        for bad in ["", "1", "1.", ".1", "1.2.3", "a.b"] {
            assert!(std::panic::catch_unwind(|| __api_of(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_test_of_an_extension_keeps_for_itself() {
        let everywhere = Place::Everywhere;
        assert_eq!(kept(everywhere, "count"), Ok(None));
        keep(everywhere, "count", "1").unwrap();
        keep(Place::Project, "todo", "tea").unwrap();
        assert_eq!(kept(everywhere, "count"), Ok(Some("1".into())));
        assert_eq!(kept_names(Place::Project), Ok(vec!["todo".to_owned()]));
        forget(everywhere, "count").unwrap();
        assert_eq!(kept_names(everywhere), Ok(vec![]));
        assert_eq!(keep(everywhere, "a\nb", ""), Err(KeepError::BadName));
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
