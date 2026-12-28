//! The server a project is on, for the tools: they are given the account
//! VYRON has there, never where its token is kept.

use super::words::forge_kind;
use crate::Workbench;
use std::sync::Arc;
use vyron_forge as forge;
use vyron_git::online::{Address, Kind};
use vyron_panel::servers::Server;

/// The variables where a token of github.com is, for who has no account in
/// VYRON: those of `gh`, the tool of GitHub.
const OF_GH: [&str; 2] = ["GH_TOKEN", "GITHUB_TOKEN"];

/// The token of `gh` for this server, when it is github.com.
fn of_gh(address: &forge::Address, get: impl Fn(&str) -> Option<String>) -> Option<String> {
    let ours = address.web() == "https://github.com";
    let set = |name: &&str| get(name).filter(|value| !value.trim().is_empty());
    OF_GH.iter().find_map(set).filter(|_| ours)
}

/// A host without its port: `[::1]:2222`, `git.example.com:2222`.
fn without_port(host: &str) -> &str {
    match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    }
}

impl Workbench {
    /// Where `remote`, the address Git has of the project, leads.
    pub(crate) fn online_server(&self, remote: &str) -> Option<Server> {
        let git = Address::parse(remote).ok()?;
        let key = match git.is_ssh() {
            // Its keys are not an account: that of the site is, on its usual
            // port.
            true => format!("https://{}", without_port(git.host())),
            false => git.account().to_owned(),
        };
        let account = self.online.account(&key, &self.state);
        let address = match &account {
            Some(account) => account.address.clone(),
            None => forge::Address::parse(&key).ok()?,
        };
        let kind = match &account {
            Some(account) => Some(account.kind),
            None => self
                .online
                .known_kind(&key, &self.state)
                .or_else(|| Kind::of_host(git.host()))
                .and_then(forge_kind),
        };
        // The server can be in a folder of its host: that is not of the
        // project. SSH does not know this folder.
        let whole = git.full_name();
        let folder = address.web()[address.origin().len()..]
            .trim_matches('/')
            .to_owned();
        let path = whole
            .strip_prefix(&folder)
            .and_then(|rest| rest.strip_prefix('/'))
            .filter(|_| !folder.is_empty())
            .unwrap_or(&whole)
            .to_owned();
        let t = self.strings();
        if let Some(way) = self.online.known_token(&key, &self.state) {
            let keys = self.config.keys.clone();
            let login = account.map(|account| account.login).unwrap_or_default();
            let token = move || {
                let (pass, _) = way.clone().pass(&key, &keys).map_err(|w| w.text(t))?;
                let Some(pass) = pass else { return Ok(None) };
                let token = forge::Token::new(&pass.text);
                token.map(Some).map_err(|_| t.ol_f_bad_token.to_owned())
            };
            return Some(Server {
                kind,
                address,
                path,
                login: Some(login),
                token: Arc::new(token),
            });
        }
        let env = of_gh(&address, |name| std::env::var(name).ok());
        Some(Server {
            kind,
            address,
            path,
            login: env.as_ref().map(|_| String::new()),
            token: Arc::new(move || match &env {
                None => Ok(None),
                Some(text) => forge::Token::new(text)
                    .map(Some)
                    .map_err(|_| t.ol_f_bad_token.to_owned()),
            }),
        })
    }

    /// Opens the window that connects an account, on this server.
    pub(crate) fn online_connect_server(&mut self, server: &Server) {
        self.run(vyron_core::CommandId::OpenOnlineProject);
        self.online_other_site();
        self.online.accounts.site = server.address.web();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_of_gh_is_for_github_alone() {
        let get = |name: &str| (name == "GITHUB_TOKEN").then(|| "of-gh".to_owned());
        let at = |web: &str| of_gh(&forge::Address::parse(web).unwrap(), get);
        assert_eq!(at("https://github.com").as_deref(), Some("of-gh"));
        for other in [
            "https://github.example.com",
            "https://gitlab.com",
            "https://github.com:8443",
        ] {
            assert_eq!(at(other), None, "{other}");
        }
        let empty = of_gh(&forge::Address::parse("github.com").unwrap(), |_| {
            Some(" ".into())
        });
        assert_eq!(empty, None);
    }
}
