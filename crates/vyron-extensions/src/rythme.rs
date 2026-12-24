//! The extensions written in Rythme: a program, `main.ry`, and no module of
//! their own.
//!
//! VYRON has one module for all of them, the interpreter of the language
//! (`extensions/rythme`, built by `scripts/build-extensions.sh`). It is kept
//! compressed, and opened and compiled only for the first program of a
//! session: whoever has none pays nothing but its place on the disk.

use crate::sandbox::{MOST_BYTES, RunError};
use std::io::Read;

/// The interpreter, compressed.
const MODULE: &[u8] = include_bytes!("../../../extensions/rythme/rythme.wasm.gz");

/// What it imports and no extension may: the time and the time zone of a web
/// page. It is answered 0.
pub(crate) const CLOCK: [(&str, &str); 2] = [("env", "rythme_now"), ("env", "rythme_offset")];

/// The interpreter, as WebAssembly.
pub(crate) fn module() -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(MODULE)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Rythme: {e}"))?;
    Ok(bytes)
}

/// The program in the file `name` of an extension.
pub(crate) fn program(bytes: Vec<u8>, name: &str) -> Result<String, RunError> {
    if bytes.len() > MOST_BYTES {
        return Err(RunError::Invalid(format!("{name} is too large")));
    }
    String::from_utf8(bytes).map_err(|_| RunError::Invalid(format!("{name} is not text")))
}
