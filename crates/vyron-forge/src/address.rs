//! The address of a server, as a person types it.

use crate::Fault;
use crate::http::encode;
use crate::project::hidden;
use std::net::{Ipv4Addr, Ipv6Addr};

/// The address of a server: `https://host[:port][/folder]`, checked.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Address {
    origin: String,
    host: String,
    folder: String,
    account: String,
    loopback: bool,
}

/// The public sites, which have no folder: whatever page of theirs is pasted
/// leads to them.
const PUBLIC: &[&str] = &[
    "github.com",
    "gitlab.com",
    "gitea.com",
    "codeberg.org",
    "bitbucket.org",
];

/// The site of Azure DevOps, that all its organizations share. The token of
/// one is not for the others: the organization is part of the address, as
/// the folder of a server is.
const AZURE: &str = "dev.azure.com";

/// The end of the older name of an organization there: `nora` and this.
const AZURE_BEFORE: &str = ".visualstudio.com";

/// The first folder of the pages of Bitbucket Data Center, and of what Git
/// and its API take there. Read on 2026-12-24, in its documentation: the
/// projects, those of a person, the addresses of Git, the menus.
const BITBUCKET_PAGES: &[&str] = &[
    "projects",
    "users",
    "scm",
    "repos",
    "rest",
    "dashboard",
    "account",
    "profile",
    "plugins",
    "admin",
    "login",
];

/// Those of them that are no page when nothing follows: a server can be in a
/// folder of this name, `https://example.com/scm`.
const BITBUCKET_FOLDERS: &[&str] = &["users", "scm", "rest", "plugins"];

/// The most places looked at for the server of a page. The folder of a server
/// is short: what is deeper is a page of it.
const MAX_PARENTS: usize = 6;

impl Address {
    /// Reads what a person typed: `git.example.com`, a full address, or one
    /// with a folder (`https://example.com/git`). HTTPS is meant when nothing
    /// is said, and nothing else is accepted, except on this machine.
    ///
    /// An address with a name or a password in it is refused: a token typed
    /// there would be kept and shown as an address. Only Azure DevOps writes
    /// a name in the addresses it gives, that of the organization: it says
    /// nothing more, and is left out.
    ///
    /// There, a page leads to its organization, `https://dev.azure.com/nora`.
    pub fn parse(typed: &str) -> Result<Address, Fault> {
        let typed = typed.trim();
        let (scheme, rest) = typed.split_once("://").unwrap_or(("https", typed));
        let secure = match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => false,
            _ => return Err(Fault::BadAddress),
        };
        // What follows is about a page, not about the server.
        let rest = rest.split(['?', '#']).next().unwrap_or_default();
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let (name, place) = match authority.rsplit_once('@') {
            Some((name, place)) => (Some(name), place),
            None => (None, authority),
        };
        let (mut host, port) = host_and_port(place).ok_or(Fault::BadAddress)?;
        if secure
            && port.is_none_or(|port| port == 443)
            && let Some(organization) = organization(&host, path)?
        {
            if name.is_some_and(|name| !is_named(name, &organization)) {
                return Err(Fault::BadAddress);
            }
            let origin = format!("https://{AZURE}");
            let folder = format!("/{organization}");
            return Ok(Address {
                account: format!("{origin}{folder}"),
                origin,
                host: AZURE.to_owned(),
                folder,
                loopback: false,
            });
        }
        if name.is_some() {
            return Err(Fault::BadAddress);
        }
        // The same site, that only sends to the other name.
        if host == "www.github.com" {
            host = "github.com".to_owned();
        }
        let loopback = is_loopback(&host);
        if !secure && !loopback {
            return Err(Fault::NotSecure);
        }
        let folder = if PUBLIC.contains(&host.as_str()) || host.ends_with(".ghe.com") {
            String::new()
        } else {
            folder(path).ok_or(Fault::BadAddress)?
        };
        let scheme = if secure { "https" } else { "http" };
        let usual = if secure { 443 } else { 80 };
        let origin = match port.filter(|port| *port != usual) {
            Some(port) => format!("{scheme}://{host}:{port}"),
            None => format!("{scheme}://{host}"),
        };
        Ok(Address {
            account: origin.clone(),
            origin,
            host,
            folder,
            loopback,
        })
    }

    /// What a token is kept for: the scheme, the host and the port; on the
    /// site of Azure DevOps the organization too, and on a server of it the
    /// collection, once it is said to be one: see [`Address::collection`].
    pub fn account(&self) -> &str {
        &self.account
    }

    /// The address an account has, from what [`Address::account`] gave for
    /// it; none when it is not one.
    pub fn of_account(account: &str) -> Option<Address> {
        let read = Address::parse(account).ok()?;
        // Only a collection has a folder there.
        let read = if read.account == account {
            read
        } else {
            read.collection()
        };
        (read.account == account).then_some(read)
    }

    /// The collection a page of an Azure DevOps Server is in: what comes
    /// before the project, in `https://example.com/tfs/Collection/Project/
    /// _git/app`. A token is for one collection, as it is for one
    /// organization on the site: it is a part of [`Address::account`] here.
    /// The address alone does not tell this server from another one: the
    /// person does, or `_git` in it.
    ///
    /// The page of a project alone does not say that it is one: it is taken
    /// for a collection.
    pub fn collection(&self) -> Address {
        if self.is_azure_site() {
            return self.clone();
        }
        let mut parts: Vec<&str> = self.folder.split('/').filter(|p| !p.is_empty()).collect();
        // Only the server itself has names that begin so.
        if let Some(at) = parts.iter().position(|part| part.starts_with('_')) {
            parts.truncate(at);
            // The page of a repository named like its project leaves the
            // project out. `tfs` is the folder many servers have before the
            // collection. vyron-git reads them in the same way.
            let folder = parts
                .first()
                .is_some_and(|part| part.eq_ignore_ascii_case("tfs"));
            if at > 1 + usize::from(folder) {
                parts.pop();
            }
        }
        let mut found = Address {
            folder: String::new(),
            account: self.origin.clone(),
            ..self.clone()
        };
        for part in parts {
            found.folder = format!("{}/{part}", found.folder);
            // Its capitals change nothing there.
            let small = decode(part).map(|part| encode(&part.to_lowercase()));
            let small = small.unwrap_or_else(|| part.to_owned());
            found.account = format!("{}/{small}", found.account);
        }
        found
    }

    /// The collection above this one, and the name this one has in it, in
    /// small letters: those of a project, when its page was taken for a
    /// collection. None when nothing can be above.
    pub(crate) fn above(&self) -> Option<(Address, String)> {
        if self.is_azure_site() {
            return None;
        }
        let (before, last) = self.folder.rsplit_once('/')?;
        let above = Address {
            folder: before.to_owned(),
            ..self.clone()
        };
        let name = decode(last)?.to_lowercase();
        above.has_folder().then(|| (above.collection(), name))
    }

    /// The server a page of Bitbucket Data Center is on: what comes before
    /// the first folder that only its pages have, `projects` in
    /// `https://example.com/bitbucket/projects/KEY/repos/app`. Its own
    /// folder stays. The address alone does not tell this server from
    /// another one: the person does. Nor does it tell a server in a folder
    /// of such a name, but for a name that is no page alone, as `scm`.
    pub fn bitbucket_server(&self) -> Address {
        let mut folder = String::new();
        let mut parts = self.folder.split('/').filter(|part| !part.is_empty());
        let mut next = parts.next();
        while let Some(part) = next {
            next = parts.next();
            let alone = next.is_none() && BITBUCKET_FOLDERS.contains(&part);
            if BITBUCKET_PAGES.contains(&part) && !alone {
                break;
            }
            folder.push('/');
            folder.push_str(part);
        }
        Address {
            folder,
            ..self.clone()
        }
    }

    /// Whether it is on the site of Azure DevOps, that its organizations
    /// share.
    pub(crate) fn is_azure_site(&self) -> bool {
        self.origin.strip_prefix("https://") == Some(AZURE)
    }

    /// The scheme, the host and the port. A token is not kept under it: see
    /// [`Address::account`].
    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// The host alone.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Where the pages of the server are, without a final `/`.
    pub fn web(&self) -> String {
        format!("{}{}", self.origin, self.folder)
    }

    /// Whether there is a folder after the host: that of the server, or what
    /// a page of it has there. The address alone does not tell.
    pub fn has_folder(&self) -> bool {
        !self.folder.is_empty()
    }

    /// Where the server of a page may be: the address itself, then without
    /// its last folder, and so on up to the host alone.
    pub(crate) fn parents(&self) -> Vec<Address> {
        // The site above an organization is not a server of its own.
        if self.is_azure_site() {
            return vec![self.clone()];
        }
        let mut folders = vec![self.folder.as_str()];
        while let Some((before, _)) = folders.last().and_then(|f| f.rsplit_once('/')) {
            folders.push(before);
        }
        let deep = folders.len().saturating_sub(MAX_PARENTS);
        folders
            .into_iter()
            .skip(deep)
            .map(|folder| Address {
                folder: folder.to_owned(),
                ..self.clone()
            })
            .collect()
    }

    /// Whether the server is on this machine.
    pub(crate) fn loopback(&self) -> bool {
        self.loopback
    }
}

/// The organization of Azure DevOps an address leads to, as it is written in
/// one, in small letters; none for another site.
fn organization(host: &str, path: &str) -> Result<Option<String>, Fault> {
    let name = if host == AZURE {
        let first = path.split('/').find(|part| !part.is_empty());
        part(first.ok_or(Fault::NoOrganization)?).ok_or(Fault::BadAddress)?
    } else {
        match host.strip_suffix(AZURE_BEFORE) {
            Some(name) if !name.contains('.') => name.to_owned(),
            _ => return Ok(None),
        }
    };
    // `_git`, `_apis`: a page of the site.
    if name.starts_with('_') {
        return Err(Fault::NoOrganization);
    }
    Ok(Some(encode(&name.to_lowercase())))
}

/// Whether what is before the `@` of an address is the name of the
/// organization, that says nothing. Anything else may be a token.
fn is_named(name: &str, organization: &str) -> bool {
    part(name).is_some_and(|name| encode(&name.to_lowercase()) == organization)
}

/// The host in small letters, and the port if one is written.
pub(crate) fn host_and_port(authority: &str) -> Option<(String, Option<u16>)> {
    let (host, port) = match authority.strip_prefix('[') {
        Some(rest) => {
            let (host, after) = rest.split_once(']')?;
            host.parse::<Ipv6Addr>().ok()?;
            let port = if after.is_empty() {
                None
            } else {
                Some(after.strip_prefix(':')?)
            };
            (format!("[{}]", host.to_ascii_lowercase()), port)
        }
        None => {
            let (host, port) = match authority.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (authority, None),
            };
            let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
            // `@`, spaces, letters of other alphabets: none is a host.
            let sound = |label: &str| {
                !label.is_empty()
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            };
            if host.len() > 253 || !host.split('.').all(sound) {
                return None;
            }
            (host, port)
        }
    };
    let port = match port {
        Some(port) if port.bytes().all(|b| b.is_ascii_digit()) => Some(port.parse().ok()?),
        Some(_) => return None,
        None => None,
    };
    Some((host, port))
}

/// The folder the server is in: empty, or `/a/b`, written the same whatever
/// way it was typed: `é` as `%C3%A9`.
fn folder(path: &str) -> Option<String> {
    let mut out = String::new();
    for text in path.split('/').filter(|part| !part.is_empty()) {
        out.push('/');
        out.push_str(&encode(&part(text)?));
    }
    Some(out)
}

/// What a part of a path says, when it leads nowhere else.
fn part(text: &str) -> Option<String> {
    let part = decode(text)?;
    let wrong = |c: char| matches!(c, '/' | '\\') || hidden(c);
    (part != "." && part != ".." && !part.contains(wrong)).then_some(part)
}

/// The signs a browser leaves as they are in the path of an address, and the
/// space, that a person types: `Équipe (v2)`, `R&D`.
const AS_THEY_ARE: &str = "-._~!$&'()*+,;=:@ ";

/// What a part of an address says: `%20` is a space. None when it is not
/// text, or has a sign that must be written `%XX`. A browser copies an
/// address with its accents: they are read as they are.
pub(crate) fn decode(part: &str) -> Option<String> {
    let mut out = Vec::with_capacity(part.len());
    let mut rest = part.chars();
    while let Some(c) = rest.next() {
        if c == '%' {
            let mut digit = || rest.next()?.to_digit(16);
            let byte = digit()? * 16 + digit()?;
            out.push(u8::try_from(byte).ok()?);
        } else if !c.is_ascii() || c.is_ascii_alphanumeric() || AS_THEY_ARE.contains(c) {
            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        } else {
            return None;
        }
    }
    String::from_utf8(out).ok()
}

pub(crate) fn is_loopback(host: &str) -> bool {
    host == "localhost"
        || host == "[::1]"
        || host
            .parse::<Ipv4Addr>()
            .is_ok_and(|address| address.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn web(typed: &str) -> Result<String, Fault> {
        Address::parse(typed).map(|address| address.web())
    }

    #[test]
    fn an_address_is_read_as_people_type_it() {
        for (typed, expected) in [
            ("git.example.com", "https://git.example.com"),
            (" HTTPS://Git.Example.com/ ", "https://git.example.com"),
            ("https://git.example.com:443", "https://git.example.com"),
            ("git.example.com:3000", "https://git.example.com:3000"),
            (
                "https://example.com/tools/git/",
                "https://example.com/tools/git",
            ),
            // A page of a public site leads to the site.
            ("https://github.com/nora/app?tab=code", "https://github.com"),
            ("gitlab.com/dashboard#top", "https://gitlab.com"),
            (
                "https://bitbucket.org/nora/workspace/repositories/",
                "https://bitbucket.org",
            ),
            ("http://localhost:3000", "http://localhost:3000"),
            ("http://127.0.0.1:80/git", "http://127.0.0.1/git"),
            ("http://[::1]:3000", "http://[::1]:3000"),
        ] {
            assert_eq!(web(typed).as_deref(), Ok(expected), "{typed}");
        }
    }

    #[test]
    fn a_folder_is_read_with_its_spaces_and_accents() {
        for (typed, expected) in [
            ("example.com/my%20git", "https://example.com/my%20git"),
            // Pasted from a browser, and from a page.
            ("example.com/été", "https://example.com/%C3%A9t%C3%A9"),
            (
                "example.com/%c3%a9t%c3%a9/app",
                "https://example.com/%C3%A9t%C3%A9/app",
            ),
            // The accent written apart, as some systems do.
            ("example.com/e\u{301}", "https://example.com/e%CC%81"),
            // What needs no sign loses it.
            ("example.com/%67it", "https://example.com/git"),
            ("example.com/R%26D%25", "https://example.com/R%26D%25"),
            // What a browser does not write in another way, and a person
            // neither.
            (
                "https://azure.example.com/tfs/Équipe%20(v2)/_git/app",
                "https://azure.example.com/tfs/%C3%89quipe%20%28v2%29/_git/app",
            ),
            (
                "example.com/R&D/app+tools",
                "https://example.com/R%26D/app%2Btools",
            ),
            ("example.com/L'atelier", "https://example.com/L%27atelier"),
            (
                "https://azure.example.com/tfs/Équipe web",
                "https://azure.example.com/tfs/%C3%89quipe%20web",
            ),
            (
                "example.com/!$*,;=:@",
                "https://example.com/%21%24%2A%2C%3B%3D%3A%40",
            ),
        ] {
            let read = web(typed);
            assert_eq!(read.as_deref(), Ok(expected), "{typed}");
            // Kept in a file, it reads back the same.
            assert_eq!(web(expected).as_deref(), Ok(expected));
        }
    }

    #[test]
    fn a_coded_folder_leads_nowhere_else() {
        for part in [
            "%2F",
            "a%2Fb",
            "a%5Cb",
            "%2e%2e",
            "%2E",
            ".%2e",
            "%zz",
            "%",
            "%2",
            "%+1",
            "%0A",
            "%00",
            // Not text, and a sign that turns what is around it.
            "%C3",
            "%E2%80%AE",
            "\u{202E}",
            // What no browser leaves so.
            "a\\b",
            "a\tb",
            "<b>",
            "a\"b",
            "a|b",
        ] {
            let typed = format!("https://git.example.com/{part}/app");
            assert_eq!(web(&typed), Err(Fault::BadAddress), "{typed}");
        }
    }

    #[test]
    fn www_leads_to_the_site() {
        for typed in ["www.github.com", "https://WWW.GitHub.com/nora/app"] {
            assert_eq!(web(typed).as_deref(), Ok("https://github.com"), "{typed}");
        }
        // The others keep their name.
        assert_eq!(
            web("www.example.com").as_deref(),
            Ok("https://www.example.com")
        );
    }

    #[test]
    fn a_site_of_github_never_has_a_folder() {
        let site = Address::parse("https://nora.ghe.com/org/app/tree/main").unwrap();
        assert_eq!(site.web(), "https://nora.ghe.com");
        assert!(!site.has_folder());
        // A name that only ends so.
        assert_eq!(web("ghe.com/x").as_deref(), Ok("https://ghe.com/x"));
    }

    #[test]
    fn a_token_is_for_the_account_and_not_always_for_the_server() {
        let table = include_str!("../tests/accounts.txt");
        let lines = table
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'));
        let mut seen = 0;
        for line in lines {
            let (typed, expected) = line.split_once(' ').unwrap();
            let address = Address::parse(typed).unwrap();
            // Such a page says that its server is that of Azure DevOps.
            let is_azure = typed.contains("/_git/");
            let known = |address: Address| match is_azure {
                true => address.collection(),
                false => address,
            };
            let address = known(address);
            assert_eq!(address.account(), expected, "{typed}");
            // Kept in a file, it reads back the same.
            let again = Address::parse(&address.web()).unwrap();
            assert_eq!(known(again), address);
            let again = Address::of_account(expected).unwrap();
            assert_eq!(again.account(), expected);
            seen += 1;
        }
        assert!(seen > 20);
    }

    #[test]
    fn the_server_of_a_page_of_bitbucket_is_what_comes_before_its_folders() {
        for (typed, expected) in [
            (
                "https://bitbucket.example.com/projects/WEB/repos/app/browse/src?at=main",
                "https://bitbucket.example.com",
            ),
            (
                "https://git.example.com/bitbucket/users/nora/repos/app",
                "https://git.example.com/bitbucket",
            ),
            (
                "https://git.example.com/bitbucket/scm/~nora/app.git",
                "https://git.example.com/bitbucket",
            ),
            // As a browser leaves it.
            (
                "https://git.example.com/Équipe (v2)/projects/R&D/repos/app",
                "https://git.example.com/%C3%89quipe%20%28v2%29",
            ),
            // The server itself.
            (
                "https://git.example.com/bitbucket",
                "https://git.example.com/bitbucket",
            ),
            (
                "bitbucket.example.com:7990",
                "https://bitbucket.example.com:7990",
            ),
            // Its menus, and a folder that is no page of it.
            (
                "https://git.example.com/bitbucket/dashboard",
                "https://git.example.com/bitbucket",
            ),
            (
                "https://git.example.com/scm/",
                "https://git.example.com/scm",
            ),
            // A folder that only begins so.
            (
                "https://git.example.com/projects-web/dashboard",
                "https://git.example.com/projects-web",
            ),
        ] {
            let page = Address::parse(typed).unwrap();
            let server = page.bitbucket_server();
            assert_eq!(server.web(), expected, "{typed}");
            assert_eq!(server.account(), page.account());
            assert_eq!(server, Address::parse(expected).unwrap());
        }
    }

    #[test]
    fn the_collection_of_a_page_is_what_comes_before_the_project() {
        let server = "https://azure.example.com:8080";
        for (page, expected) in [
            ("", ""),
            ("/tfs/Nora%20Petit", "/tfs/Nora%20Petit"),
            ("/tfs/Nora%20Petit/Web/_git/app", "/tfs/Nora%20Petit"),
            ("/tfs/Nora/Équipe%20(v2)/_git/R&D", "/tfs/Nora"),
            ("/Nora/Web/_git/app?version=GBmain", "/Nora"),
            ("/Nora/Web/_workitems/edit/7", "/Nora"),
            // The repository has the name of its project.
            ("/Nora/_git/app", "/Nora"),
            ("/tfs/Nora/_git/app", "/tfs/Nora"),
            ("/tfs", "/tfs"),
            ("/_git/app", ""),
        ] {
            let address = Address::parse(&format!("{server}{page}")).unwrap();
            let collection = address.collection();
            assert_eq!(collection.web(), format!("{server}{expected}"), "{page}");
            let small = expected.to_lowercase();
            assert_eq!(collection.account(), format!("{server}{small}"), "{page}");
            assert_eq!(collection.collection(), collection);
        }
    }

    #[test]
    fn two_collections_of_a_server_are_two_accounts() {
        let account = |typed: &str| {
            let address = Address::parse(typed).unwrap();
            // Until it is said to be one, it is the server, as for any other.
            assert_eq!(address.account(), "https://azure.example.com");
            address.collection().account().to_owned()
        };
        let sales = account("https://azure.example.com/tfs/Ventes");
        assert_eq!(sales, "https://azure.example.com/tfs/ventes");
        assert_eq!(
            sales,
            account("https://azure.example.com/TFS/ventes/Web/_git/app")
        );
        assert_ne!(sales, account("https://azure.example.com/tfs/Technique"));
        assert_ne!(sales, account("https://azure.example.com/Ventes"));
        // What is no key is not read as one.
        for text in [
            "https://azure.example.com/tfs/Ventes",
            "https://azure.example.com/",
            "https://nora.visualstudio.com",
            "https://dev.azure.com",
            "azure.example.com",
            "",
        ] {
            assert_eq!(Address::of_account(text), None, "{text}");
        }
    }

    #[test]
    fn a_page_of_azure_leads_to_its_organization() {
        for typed in [
            "dev.azure.com/nora",
            "https://dev.azure.com/Nora/",
            "https://dev.azure.com/nora/Web%20site/_git/app?path=/a.txt",
            "https://nora@dev.azure.com/nora/Web/_git/app",
            "nora.visualstudio.com",
            "https://nora.visualstudio.com/DefaultCollection/_apis",
        ] {
            let address = Address::parse(typed).unwrap();
            assert_eq!(address.web(), "https://dev.azure.com/nora", "{typed}");
            assert_eq!(address.host(), "dev.azure.com");
            assert_eq!(address.origin(), "https://dev.azure.com");
            // The site above it is no server.
            assert_eq!(address.parents().as_slice(), std::slice::from_ref(&address));
        }
        for typed in [
            "dev.azure.com",
            "https://dev.azure.com//",
            "https://dev.azure.com/?a=nora",
            "https://dev.azure.com/_git/app",
            "https://nora@dev.azure.com",
        ] {
            assert_eq!(web(typed), Err(Fault::NoOrganization), "{typed}");
        }
        assert_eq!(web("http://dev.azure.com/nora"), Err(Fault::NotSecure));
    }

    #[test]
    fn what_may_be_a_token_is_never_taken_for_a_name() {
        for typed in [
            // Another name, a password, and the name of nobody.
            "https://other@dev.azure.com/nora/Web/_git/app",
            "https://nora:word@dev.azure.com/nora/Web/_git/app",
            "https://nora%3Aword@dev.azure.com/nora/Web/_git/app",
            "https://:word@dev.azure.com/nora",
            "https://@dev.azure.com/nora",
            "https://a@nora@dev.azure.com/nora",
            // Only there.
            "https://other@nora.visualstudio.com/Web/_git/app",
            "https://nora@git.example.com/nora/app",
            "https://nora@github.com/nora/app",
            "https://nora@dev.azure.com:8443/nora/Web/_git/app",
            // A part that leads elsewhere.
            "https://dev.azure.com/../nora",
            "https://dev.azure.com/no%2Fra",
        ] {
            assert_eq!(web(typed), Err(Fault::BadAddress), "{typed}");
        }
    }

    #[test]
    fn a_page_has_the_places_its_server_may_be_at() {
        let parents = |typed: &str| -> Vec<String> {
            let address = Address::parse(typed).unwrap();
            address.parents().iter().map(Address::web).collect()
        };
        assert_eq!(parents("git.example.com"), ["https://git.example.com"]);
        assert_eq!(
            parents("example.com:3000/git/nora/app"),
            [
                "https://example.com:3000/git/nora/app",
                "https://example.com:3000/git/nora",
                "https://example.com:3000/git",
                "https://example.com:3000",
            ]
        );
        // Of a deep page, those near the host.
        let deep = parents("example.com/a/b/c/d/e/f/g/h");
        assert_eq!(deep.len(), MAX_PARENTS);
        assert_eq!(deep[0], "https://example.com/a/b/c/d/e");
        assert_eq!(deep[MAX_PARENTS - 1], "https://example.com");
    }

    #[test]
    fn an_address_without_https_is_refused_except_on_this_machine() {
        for typed in [
            "http://git.example.com",
            "http://localhost.example.com",
            "http://127.0.0.1.example.com",
            "http://10.0.0.1",
            "http://[::2]",
        ] {
            assert_eq!(web(typed), Err(Fault::NotSecure), "{typed}");
        }
    }

    #[test]
    fn what_is_not_the_address_of_a_server_is_refused() {
        for typed in [
            "",
            "https://",
            "ssh://git.example.com",
            "git@git.example.com:nora/app.git",
            "https://nora:word@git.example.com",
            "https://git.example.com:99999",
            "https://git.example.com:x",
            "https://git..example.com",
            "https://git.example.com\\@other.example.com",
            "https://git.example.com/../admin",
            "https://git.example.com/%2e%2e",
            "git example",
            "https://[::1",
            "https://[nothing]",
        ] {
            assert_eq!(web(typed), Err(Fault::BadAddress), "{typed}");
        }
    }
}
