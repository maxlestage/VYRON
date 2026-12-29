//! The extensions of VYRON.
//!
//! An extension is a WebAssembly module, or a program in Rythme, and its
//! `extension.toml` ([`Manifest`]): the commands it adds and the
//! [`Permission`]s it asks for. It runs in a Wasmtime [`Sandbox`], a fresh
//! instance for every command, with no access to the system but what its
//! permissions allow, and a budget of work and memory. The extensions
//! installed are kept in a [`Library`]; some come with VYRON in its
//! [`catalog`]. Which extensions this VYRON runs is said by the version of
//! their interface, [`API`]. More are in the catalog [`online`].

pub mod address;
pub mod api;
pub mod author;
pub mod catalog;
mod go;
mod kept;
pub mod library;
pub mod manifest;
pub mod needs;
pub mod online;
pub mod panel;
pub mod proposed;
pub mod publish;
mod rythme;
pub mod sandbox;
pub mod service;
pub mod signature;
pub mod storage;
pub mod used;

pub use api::{API, Api, Side};
pub use catalog::catalog;
pub use library::{Change, InstallError, Installed, Library, Package, Runner};
pub use manifest::{
    Category, Command, MANIFEST, Manifest, ManifestError, Moment, Permission, VYRON_VERSION,
};
pub use needs::Unmet;
pub use online::{CATALOG_URL, Entry, Index, OnlineError, Withdrawn};
pub use panel::{Panel, Pressed};
pub use sandbox::{
    Kind, Outcome, Problem, Reply, Request, RunError, Sandbox, TABLE_ELEMENTS, TIME,
};
pub use service::{Reach, Service, Talk};
pub use signature::{AuthorKey, BadSignature, SIGNATURE, Signer};
pub use used::{Use, Uses};
