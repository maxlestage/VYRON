//! The two error types of webpki 0.22 that the `mysql` crate names.
//!
//! `mysql` 28 checks certificates with rustls, as the rest of VYRON does,
//! but the errors of its API still name those of webpki 0.22, an old crate
//! that brings a whole second engine of cryptography (`ring`) with it. This
//! crate takes its place (`[patch.crates-io]` in the `Cargo.toml` of the
//! workspace): the same two types, and nothing that checks a certificate.
//! If `mysql` comes to need more of webpki, it no longer compiles.
//!
//! To remove as soon as `mysql` no longer depends on webpki 0.22.

use std::fmt;

/// A certificate refused by webpki: it never happens, nothing here checks
/// one. `mysql` only converts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {}

impl fmt::Display for Error {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {}
    }
}

impl std::error::Error for Error {}

/// The name of a server is not one a certificate can carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidDnsNameError;

impl fmt::Display for InvalidDnsNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for InvalidDnsNameError {}
