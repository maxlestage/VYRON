//! What can go wrong with a server, in a few cases a window can explain.
//!
//! No case holds the text of an answer: a server may repeat in it what it
//! was sent, the token too.

use std::fmt;
use std::time::Duration;

/// Why a server did not give what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// This is not the address of a server.
    BadAddress,
    /// The site is shared by organizations, and the address names none: it
    /// is Azure DevOps, where a token is for one of them.
    NoOrganization,
    /// The address is not in HTTPS: the token would travel in clear.
    NotSecure,
    /// The server does not know this token: mistyped, expired or revoked.
    BadToken,
    /// The token is good, but may not do this.
    MissingRight {
        /// The right it takes, as the page of tokens of the server names
        /// it, when it is known.
        needs: Option<&'static str>,
    },
    /// The server knows the token, and keeps it out without saying that a
    /// right is missing: some only let in a few networks, or those who sign
    /// in in two steps.
    KeptOut,
    /// The server asks to wait: too many requests.
    TooMany {
        /// How long before trying again. A minute when the server does not
        /// say.
        wait: Duration,
    },
    /// What was asked is not there, or the server hides that it is.
    NotFound,
    /// The server has not this log: its job is not over, or the log is too
    /// old and was erased.
    NoLog,
    /// The server does not run this once more: it is not over, is being run
    /// again, or is too old.
    NotNow,
    /// A file to send cannot be read, or changed while it was being sent.
    NoFile,
    /// The person stopped waiting.
    Stopped,
    /// The server sends to another address. It was not followed.
    Moved {
        /// The server it leads to, when it is another one, in HTTPS.
        to: Option<String>,
    },
    /// No answer.
    Unreachable(Why),
    /// Something answers, but not a server of this kind.
    NotThisServer,
    /// The answer is too large, cut or not made as it should be.
    Unreadable,
    /// The server answers with this status, which says nothing more. With
    /// 401 or 403, something in front of the server refuses (a firewall, a
    /// page against robots): the server never read the token.
    Status(u16),
}

/// Why a server could not be reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// No server has this name; or this machine is offline.
    Name,
    /// The machine is there, but nothing answers at this port.
    Refused,
    /// It takes too long.
    Slow,
    /// Its certificate is not trusted.
    Certificate,
    /// It does not answer in HTTPS, or not in a way that can be used: a
    /// server without a certificate, often.
    NotSecure,
    /// The proxy set on this machine is not there, or did not let it
    /// through: the server itself was not reached.
    Proxy,
    /// Something else.
    Other,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fault::BadAddress => f.write_str("this is not the address of a server"),
            Fault::NoOrganization => f.write_str("the address names no organization"),
            Fault::NotSecure => f.write_str("the address must start with https://"),
            Fault::BadToken => f.write_str("the server refuses this token"),
            Fault::MissingRight { needs: Some(needs) } => {
                write!(f, "the token lacks a right: {needs}")
            }
            Fault::MissingRight { needs: None } => f.write_str("the token lacks a right"),
            Fault::KeptOut => f.write_str("a rule of the server keeps this token out"),
            Fault::TooMany { wait } => {
                write!(f, "too many requests: try again in {} s", wait.as_secs())
            }
            Fault::NotFound => f.write_str("the server does not find this"),
            Fault::NoLog => f.write_str("the server has no such log"),
            Fault::NotNow => f.write_str("the server does not run this again"),
            Fault::NoFile => f.write_str("the file to send cannot be read"),
            Fault::Stopped => f.write_str("it was stopped"),
            Fault::Moved { to: Some(to) } => write!(f, "the server sends to {to}"),
            Fault::Moved { to: None } => f.write_str("the server sends to another address"),
            Fault::Unreachable(why) => write!(f, "the server cannot be reached: {why}"),
            Fault::NotThisServer => f.write_str("this is not a server of this kind"),
            Fault::Unreadable => f.write_str("the answer of the server cannot be read"),
            Fault::Status(status) => write!(f, "the server answers with an error ({status})"),
        }
    }
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Why::Name => "its name is not found",
            Why::Refused => "nothing answers at this address",
            Why::Slow => "it takes too long to answer",
            Why::Certificate => "its certificate is not trusted",
            Why::NotSecure => "it does not answer in HTTPS",
            Why::Proxy => "the proxy of this machine does not answer, or refuses",
            Why::Other => "the connection failed",
        })
    }
}

impl std::error::Error for Fault {}
