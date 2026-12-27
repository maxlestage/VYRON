//! Projects on another computer.
//!
//! The `ssh` of the system makes the connection: it reads the settings of the
//! person, asks their agent for a key and knows the computers they accepted.
//! VYRON holds no cryptography for that. Through it, VYRON speaks SFTP: to
//! list, read and write files, a server runs nothing, and nothing is
//! installed there. Commands are another connection, opened only once the
//! person said yes for this folder.

mod address;
pub mod ask;
pub mod commands;
mod link;
pub mod mirror;
mod settings;
pub mod terminal;
mod wire;

pub use address::{Address, Wrong};
pub use link::{Link, Ssh, Why};
pub use mirror::Mirror;
pub use settings::hosts;
pub use wire::{Attr, Entry, Fault, Kind, Text, Wire};
