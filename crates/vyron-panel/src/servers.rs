//! The server a project is on, as a tool asks for it: what it runs, whose
//! account VYRON has there, and what a refusal means in words.
//!
//! The token itself stays with the window: a tool is given what asks for it,
//! and calls it in a background task, for a connector and nothing else.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_forge as forge;
use vyron_forge::releases::{self, Publisher};
use vyron_forge::reviews::{self, Reviews};
use vyron_forge::runs::{self, Connector};

/// What the tokens VYRON asks for are to do: the same one lists the
/// projects, opens them and publishes.
pub const PURPOSE: forge::Purpose = forge::Purpose::Publish;

/// What finds the token of an account: it can wait for the keychain. None
/// when there is no account; an error in words when it cannot be read.
pub type Token = dyn Fn() -> Result<Option<forge::Token>, String> + Send + Sync;

/// A project on its server.
#[derive(Clone)]
pub struct Server {
    /// Its software, when VYRON knows it.
    pub kind: Option<forge::Kind>,
    /// Where it is.
    pub address: forge::Address,
    /// The project there: `nora/shop`.
    pub path: String,
    /// Whose account VYRON has there, if any: it is only to be shown and
    /// compared.
    pub login: Option<String>,
    /// What finds its token.
    pub token: Arc<Token>,
}

impl PartialEq for Server {
    /// Whether it is the same project, seen by the same account.
    fn eq(&self, other: &Server) -> bool {
        (self.kind, &self.path, &self.login) == (other.kind, &other.path, &other.login)
            && self.address.web() == other.address.web()
    }
}

impl fmt::Debug for Server {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Server")
            .field("kind", &self.kind)
            .field("web", &self.address.web())
            .field("path", &self.path)
            .field("signed", &self.login.is_some())
            .finish()
    }
}

/// Why there is no connector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoConnector {
    /// The token cannot be read, in words.
    Token(String),
    /// The server is not one that can be asked.
    Fault(forge::Fault),
    /// What is asked for is not something VYRON does there.
    NotFollowed,
}

impl Server {
    /// Whether an account is known there.
    pub fn is_signed(&self) -> bool {
        self.login.is_some()
    }

    /// What follows its runs. It can wait for the keychain: in a task.
    pub fn connector(&self) -> Result<Arc<dyn Connector>, NoConnector> {
        let kind = self.kind.ok_or(NoConnector::NotFollowed)?;
        let token = (self.token)().map_err(NoConnector::Token)?;
        runs::follow(kind, &self.address, &self.path, token.as_ref())
            .map_err(NoConnector::Fault)?
            .ok_or(NoConnector::NotFollowed)
    }

    /// Whether VYRON reads what people propose there.
    pub fn has_reviews(&self) -> bool {
        self.kind.is_some_and(reviews::read)
    }

    /// What reads the proposals, and answers them. It can wait for the
    /// keychain: in a task.
    pub fn reviews(&self) -> Result<Arc<dyn Reviews>, NoConnector> {
        let kind = self.kind.ok_or(NoConnector::NotFollowed)?;
        let token = (self.token)().map_err(NoConnector::Token)?;
        reviews::reviews(kind, &self.address, &self.path, token.as_ref())
            .map_err(NoConnector::Fault)?
            .ok_or(NoConnector::NotFollowed)
    }

    /// Whether VYRON can make the page of a release there.
    pub fn has_releases(&self) -> bool {
        self.kind.is_some_and(releases::shown)
    }

    /// What makes the page of a release. It can wait for the keychain: in a
    /// task.
    pub fn publisher(&self) -> Result<Arc<dyn Publisher>, NoConnector> {
        let kind = self.kind.ok_or(NoConnector::NotFollowed)?;
        let token = (self.token)().map_err(NoConnector::Token)?;
        releases::publisher(kind, &self.address, &self.path, token.as_ref())
            .map_err(NoConnector::Fault)?
            .ok_or(NoConnector::NotFollowed)
    }
}

/// The sentence of a fault of the server that lists the projects. Every case
/// is written: a new one stops the build here.
pub fn forge_text(
    fault: &forge::Fault,
    host: &str,
    kind: Option<forge::Kind>,
    t: &'static Strings,
) -> String {
    use forge::{Fault as F, Why as W};
    match fault {
        F::BadAddress => t.ac_site_bad.to_owned(),
        F::NoOrganization => t.ac_azure_org.to_owned(),
        F::NotSecure => t.ol_bad_not_secure.to_owned(),
        // It refuses in the same way a token of another organization, or one
        // that lacks the right.
        F::BadToken => match kind {
            Some(kind @ forge::Kind::Azure) => fill(t.ac_f_token_azure, &[&host, &needs(kind)]),
            Some(kind @ forge::Kind::BitbucketServer) => {
                fill(t.ac_f_token_server, &[&host, &needs(kind)])
            }
            _ => fill(t.ac_f_token, &[&host]),
        },
        F::MissingRight { needs: Some(right) } => fill(t.ac_f_right, &[right]),
        F::MissingRight { needs: None } => t.ac_f_right_unsaid.to_owned(),
        F::KeptOut => match kind {
            Some(forge::Kind::BitbucketServer) => fill(t.ac_f_kept_out_server, &[&host]),
            _ => fill(t.ac_f_kept_out, &[&host]),
        },
        F::TooMany { wait } => fill(t.ac_f_too_many, &[&host, &wait_text(*wait)]),
        F::NotFound => match kind {
            Some(forge::Kind::Azure) => fill(t.ac_f_no_org, &[&host]),
            _ => fill(t.ac_f_not_found, &[&host]),
        },
        F::Moved { to: Some(to) } => fill(t.ac_f_moved, &[to]),
        F::Moved { to: None } => t.ac_f_moved_unsaid.to_owned(),
        F::Unreachable(W::Name) => fill(t.ac_f_name, &[&host]),
        F::Unreachable(W::Refused) => fill(t.ac_f_refused, &[&host]),
        F::Unreachable(W::Slow) => fill(t.ac_f_slow, &[&host]),
        F::Unreachable(W::Certificate) => t.ol_f_certificate.to_owned(),
        F::Unreachable(W::NotSecure) => fill(t.ac_f_not_https, &[&host]),
        F::Unreachable(W::Proxy) => t.ac_f_proxy.to_owned(),
        F::Unreachable(W::Other) => t.ol_f_network.to_owned(),
        F::NoFile => t.nv_page_no_file.to_owned(),
        F::NoLog => t.vp_f_no_log.to_owned(),
        F::NotNow => fill(t.vp_f_not_now, &[&host]),
        F::Stopped => t.ol_f_cancelled.to_owned(),
        F::NotThisServer => {
            let software = kind.map_or("Git", forge::Kind::name);
            fill(t.ac_f_kind, &[&host, &software])
        }
        F::Unreadable => fill(t.ac_f_unreadable, &[&host]),
        F::Status(401 | 403) => fill(t.ac_f_wall, &[&host]),
        F::Status(status) => fill(t.ac_f_status, &[&host, status]),
    }
}

/// How long to wait, rounded up: `45 s`, `3 min`, `2 h`.
pub fn wait_text(wait: Duration) -> String {
    let seconds = wait.as_millis().div_ceil(1000).max(1);
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min", seconds.div_ceil(60)),
        _ => format!("{} h", seconds.div_ceil(3600)),
    }
}

/// The rights a token takes there, one after the other.
pub fn needs(kind: forge::Kind) -> String {
    forge::boxes(kind, PURPOSE).join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_is_told_in_few_figures_and_never_too_short() {
        for (millis, said) in [
            (0, "1 s"),
            (44_100, "45 s"),
            (59_900, "1 min"),
            (90_000, "2 min"),
            (3_600_000, "1 h"),
            (3_601_000, "2 h"),
        ] {
            assert_eq!(wait_text(Duration::from_millis(millis)), said);
        }
    }
}
