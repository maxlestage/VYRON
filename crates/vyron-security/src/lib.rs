//! What keeps a project safe, read from its code and its sites; never by
//! attacking.
//!
//! - [`secrets`]: the keys, tokens and passwords written in a text, and
//!   the same text with them masked (Code Radar, the agent, bug reports).
//! - [`veil`]: what a model reads of a text that holds secrets, and the
//!   real values put back in the code it answers (every question to a model).
//! - [`secret_history`]: the secrets every commit of the history ever
//!   added, those deleted from the code included, and how to clean them
//!   up (Secret History).
//! - [`security`]: the weaknesses of its own code, each with its CWE and
//!   its category of the OWASP Top 10, and a score (Security Scanner).
//! - [`threat`]: what a project exposes, summed up for a model of threats,
//!   and the threats read from the answer of the model (Threat Model).
//! - [`websec`]: what one of its web sites tells browsers about protecting
//!   its visitors: HTTPS, security headers, cookies, CORS, and the
//!   configuration that fixes what is missing (Web Security Check).
//! - [`seclab`]: one of its web sites visited inside its origin, every
//!   answer read for what it gives away or forgets, the files that should
//!   never be public asked for, its session tokens measured (Security Lab).
//! - [`decoder`]: what a string holds, layer after layer, the claims of a
//!   JSON Web Token, the kind of a hash, the hashes of a text (Decoder).
//! - [`unicode`]: the characters of its code that are not what they look
//!   like (Unicode Guard).

pub mod decoder;
pub mod seclab;
pub mod secret_history;
pub mod secrets;
pub mod security;
pub mod threat;
pub mod unicode;
pub mod veil;
pub mod websec;

use vyron_core::pattern;
