//! The accounts of online projects, against a server of each kind on this
//! computer: connected with a token, their projects listed, searched and
//! opened, and forgotten; and what goes wrong.

use crate::common::*;
use crate::online::host::{Host, Server, can_serve, told};
use crate::online::*;
use egui_kittest::kittest::{NodeT, Queryable, by};
use fake::{Asked, Entry, Reply, api, lacks_a_right, list, secret, signed, working};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use vyron_core::CommandId;
use vyron_forge::Kind;
use vyron_panel::host::Host as _;
use vyron_settings::{GitAccount, State, git_id};

#[path = "../../../vyron-forge/tests/fake/mod.rs"]
#[allow(dead_code)]
mod fake;

/// The projects of Nora: the first one is in Git too.
const MINE: [Entry; 4] = [
    Entry::new("nora/app"),
    Entry {
        visibility: "private",
        archived: true,
        ..Entry::new("nora/old-notes")
    },
    Entry {
        description: "Pictures of cats",
        ..Entry::new("nora/cats")
    },
    Entry::new("team/tools"),
];

/// An answer of a test, in place of the one of the server.
type Instead = Box<dyn Fn(&Asked) -> Option<Reply> + Send>;

/// How the server answers about the account.
struct Api {
    entries: Vec<Entry>,
    /// How many projects a page has.
    each: usize,
    instead: Option<Instead>,
    /// The questions about the account, that have a token.
    asked: Vec<Asked>,
}

/// A server of a kind, with its Git and its account.
struct Site {
    kind: Kind,
    bench: Bench,
    vault: Arc<Watched>,
    server: Server,
    api: Arc<Mutex<Api>>,
}

/// The name Git gives with the token.
fn git_user(kind: Kind) -> &'static str {
    match kind {
        Kind::GitHub => "x-access-token",
        Kind::GitLab => "oauth2",
        Kind::Gitea | Kind::Azure => "git",
        Kind::Bitbucket => "x-bitbucket-api-token-auth",
        // The token goes alone: see `takes`.
        Kind::BitbucketServer => "",
    }
}

/// The Git of the server takes this token too, given for a project.
fn takes(server: &Server, kind: Kind, token: &str) {
    if kind == Kind::BitbucketServer {
        server.wants_alone(token);
    } else {
        server.accepts(git_user(kind), token);
        server.accepts("git", token);
    }
}

/// Where the account is on this kind of server: Azure DevOps Server has each
/// in a collection, and that of Bitbucket is often in a folder of the site.
fn folder(kind: Kind) -> &'static str {
    match kind {
        Kind::Azure => "/Team",
        Kind::BitbucketServer => "/bitbucket",
        _ => "",
    }
}

/// Where Git finds `nora/app` on this kind of server.
fn git_place(kind: Kind) -> String {
    let place = format!("{}/{}", folder(kind), fake::places(kind, "nora/app").1);
    place.trim_start_matches('/').to_owned()
}

/// Whether what is asked is for Git, and not about the account.
fn for_git(path: &str) -> bool {
    path.contains("/_git/") || path.ends_with(".git") || path.contains(".git/")
}

/// What tells the software of a server to a stranger.
fn told_by(kind: Kind, asked: &Asked) -> Option<Reply> {
    if !asked.path.starts_with(api(kind)) {
        // A page, or the API of another software.
        return Some(Reply::new(404, "<html>Not found</html>"));
    }
    let probe = match kind {
        Kind::GitHub => "/meta",
        Kind::GitLab | Kind::Gitea => "/version",
        Kind::BitbucketServer => "/application-properties",
        // Its name tells it, and nothing else; or the person does.
        Kind::Bitbucket | Kind::Azure => return None,
    };
    let is_probe = asked.path == format!("{}{probe}", api(kind));
    is_probe.then(|| match kind {
        Kind::GitHub => Reply::new(200, r#"{"installed_version":"3.23.0"}"#),
        Kind::GitLab => Reply::new(401, r#"{"message":"401 Unauthorized"}"#),
        // The company chose its name.
        Kind::BitbucketServer => Reply::new(
            200,
            r#"{"version":"10.0.2","buildNumber":"10000002","displayName":"Our code"}"#,
        ),
        _ => Reply::new(200, r#"{"version":"1.26.0"}"#),
    })
}

fn server_of(kind: Kind, host: &Host) -> (Server, Arc<Mutex<Api>>) {
    let server = Server::new(host, git_user(kind), &secret());
    if kind == Kind::BitbucketServer {
        server.wants_alone(&secret());
    }
    let api = Arc::new(Mutex::new(Api {
        entries: MINE.to_vec(),
        each: 50,
        instead: None,
        asked: Vec::new(),
    }));
    let with = api.clone();
    server.also(move |head| {
        let asked = Asked::from_head(head)?;
        if for_git(&asked.path) {
            return None;
        }
        let mut asked = asked;
        // Under its collection; elsewhere, there is none.
        let inside = asked.path.strip_prefix(folder(kind)).map(str::to_owned);
        let nothing = inside.is_none();
        if let Some(inside) = inside {
            asked.path = inside;
        }
        let mut api = with.lock().unwrap();
        let instead = api.instead.as_ref().and_then(|instead| instead(&asked));
        if asked.header("authorization").is_some() {
            api.asked.push(asked.clone());
        }
        let reply = instead
            .or_else(|| nothing.then(|| Reply::new(404, "<html>Not found</html>")))
            .or_else(|| told_by(kind, &asked))
            .unwrap_or_else(|| working(kind, &asked, &api.entries, api.each));
        Some(reply.bytes())
    });
    (server, api)
}

impl Site {
    fn new(kind: Kind, name: &str) -> Site {
        let (bench, vault) = Bench::watched(&format!("{name}-{}", kind.id()));
        bench.host.also_at(&git_place(kind));
        let (server, api) = server_of(kind, &bench.host);
        let site = Site {
            kind,
            bench,
            vault,
            server,
            api,
        };
        if kind.is_one_site() {
            // Nothing makes this computer pass for it: VYRON knows the
            // account from another day, without its token.
            let mut state = State::default();
            let account = GitAccount {
                kind: kind.id().to_owned(),
                web: site.origin(),
                login: "nora".to_owned(),
                ..GitAccount::default()
            };
            state.git_accounts.insert(site.origin(), account);
            state.save(&site.bench.paths().state).unwrap();
        }
        site
    }

    /// How many accounts VYRON knows before one is connected.
    fn known_before(&self) -> usize {
        usize::from(self.kind.is_one_site())
    }

    /// Goes to the token of its account.
    fn to_token(&self, h: &mut Window) {
        if self.kind.is_one_site() {
            open(h);
            click(h, "Accounts…");
            click(h, "See its projects");
        } else {
            open(h);
            click(h, "Choose from my projects");
            self.to_site(h);
        }
    }

    /// Gives its address, and its software when it does not tell it.
    fn to_site(&self, h: &mut Window) {
        write(h, "Address of the site", &self.web());
        click(h, "Continue");
        if self.kind == Kind::Azure {
            assert!(sees(h, "VYRON does not recognise"), "{}", all(h));
            h.get_by_label("Azure DevOps Server").click();
            h.run();
            click(h, "Continue");
        }
    }

    /// The address of its first project.
    fn project(&self) -> String {
        self.server.url(&git_place(self.kind))
    }

    /// The name of its account, as the window shows it.
    fn login(&self) -> String {
        fake::nora(self.kind).login
    }

    /// Connects its account with this token.
    fn connect(&self, h: &mut Window, token: &str) {
        self.to_token(h);
        write(h, "Token", token);
        click(h, "Connect");
    }

    fn origin(&self) -> String {
        format!("http://{}", self.server.address)
    }

    /// Where the account is.
    fn web(&self) -> String {
        format!("{}{}", self.origin(), folder(self.kind))
    }

    /// What VYRON keeps the account and its token under: the server, but for
    /// Azure DevOps, where a token is for a collection.
    fn key(&self) -> String {
        match self.kind {
            Kind::Azure => self.web().to_lowercase(),
            _ => self.origin(),
        }
    }

    fn name(&self) -> String {
        format!("{}{}", self.server.address, folder(self.kind))
    }

    /// Its first project, as the window names it to open it.
    fn first(&self) -> String {
        format!("{}/nora/app", folder(self.kind))
            .trim_start_matches('/')
            .to_owned()
    }

    /// What the server answers instead, from now on.
    fn instead(&self, answer: impl Fn(&Asked) -> Option<Reply> + Send + 'static) {
        self.api.lock().unwrap().instead = Some(Box::new(answer));
    }

    fn as_before(&self) {
        self.api.lock().unwrap().instead = None;
    }

    /// The questions about the account, that have a token.
    fn asked(&self) -> Vec<Asked> {
        self.api.lock().unwrap().asked.clone()
    }

    /// How many times the list was asked for.
    fn lists(&self) -> usize {
        let is_list = |asked: &&Asked| asked.path == list(self.kind);
        self.asked().iter().filter(is_list).count()
    }

    /// A window where the account was just connected.
    fn connected(&self) -> Window {
        self.connected_with("nora/app")
    }

    /// The same, where this project is listed.
    fn connected_with(&self, project: &str) -> Window {
        let mut h = self.bench.window();
        self.connect(&mut h, &secret());
        assert!(sees(&h, project), "{}", all(&h));
        h
    }

    /// The same, with the token given before for a project.
    fn connected_again(&self) -> Window {
        let mut h = self.bench.window();
        to_token(&mut h, &self.origin());
        click(&mut h, "Use this token");
        assert!(sees(&h, "nora/app"), "{}", all(&h));
        h
    }
}

/// All that a screen reader has to say, for the messages of the tests.
fn all(h: &Window) -> String {
    let mut found = String::new();
    for node in h.query_all_by_label_contains("") {
        let node = node.accesskit_node();
        found.push_str(&node.label().or(node.value()).unwrap_or_default());
        found.push('\n');
    }
    found
}

fn open(h: &mut Window) {
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run_steps(2);
    settle(h);
}

/// Goes to the token of the account of a server.
fn to_token(h: &mut Window, site: &str) {
    open(h);
    click(h, "Choose from my projects");
    write(h, "Address of the site", site);
    click(h, "Continue");
}

fn connect(h: &mut Window, server: &Server, token: &str) {
    to_token(h, &server.url(""));
    write(h, "Token", token);
    click(h, "Connect");
}

/// Clicks a project of the list.
fn choose(h: &mut Window, project: &str) {
    h.get(by().role(egui::Role::RadioButton).label_contains(project))
        .click();
    h.run_steps(2);
    settle(h);
}

/// Chooses another account in the list of them.
fn choose_account(h: &mut Window, account: &str) {
    h.get(by().role(egui::Role::ComboBox)).click();
    h.run_steps(3);
    h.get(by().role(egui::Role::Button).label_contains(account))
        .click();
    h.run_steps(2);
    settle(h);
}

/// The names of the rows, in order.
fn rows(h: &Window) -> Vec<String> {
    h.query_all(by().role(egui::Role::RadioButton))
        .filter_map(|n| n.accesskit_node().label())
        .collect()
}

fn key(h: &mut Window, key: egui::Key) {
    h.key_press(key);
    h.run_steps(2);
    settle(h);
}

fn searching(h: &Window) -> String {
    h.query_all(by().role(egui::Role::TextInput))
        .find(|n| n.accesskit_node().label().as_deref() == Some("Search my projects"))
        .and_then(|n| n.accesskit_node().value())
        .unwrap_or_default()
}

/// The token is in no file but those of the test.
fn nowhere(site: &Site) {
    for (path, bytes) in written(&site.bench.place.0, Path::new("")) {
        assert!(!holds(&bytes, &secret()), "{}", path.display());
    }
}

#[test]
fn an_account_lists_its_projects_and_opens_one() {
    if !can_serve() {
        return;
    }
    for kind in Kind::ALL {
        let site = Site::new(kind, "account");
        let mut h = site.connected();
        assert!(sees(&h, &format!("{} · {}", site.login(), site.name())));
        assert_eq!(rows(&h).len(), 4);
        choose(&mut h, "nora/app");
        assert!(
            sees(&h, &format!("Open {}, branch main", site.first())),
            "{}",
            all(&h)
        );
        click(&mut h, &format!("Open {}, branch main", site.first()));
        assert!(h.state().is_online(), "{}", message(&h));
        // One token, typed once, for the list and for Git.
        assert!(site.asked().iter().all(|asked| signed(kind, asked)));
        let git = site.server.seen();
        let place = format!("/{}/", git_place(kind));
        let git: Vec<_> = git.iter().filter(|s| s.line.contains(&place)).collect();
        assert!(!git.is_empty());
        let word = match kind {
            Kind::BitbucketServer => "Bearer ",
            _ => "Basic ",
        };
        let signed = |s: &&&crate::online::host::Seen| {
            s.authorization
                .as_ref()
                .is_some_and(|a| a.starts_with(word))
        };
        // Git asks once without, to be told to sign in.
        assert!(git.iter().filter(signed).count() >= git.len() / 2);
        assert_eq!(site.vault.orders(), ["keep"]);
        assert_eq!(site.vault.holds(), [secret()]);
        let state = h.state().remembered();
        let account = &state.git_accounts[&site.key()];
        assert_eq!(
            (account.kind.as_str(), account.login.as_str()),
            (kind.id(), site.login().as_str())
        );
        assert_eq!(account.web, site.web());
        assert_eq!(state.git_last, Some(site.key()));
        nowhere(&site);
    }
}

#[test]
fn another_day_the_keychain_is_read_once() {
    if !can_serve() {
        return;
    }
    let site = Site::new(Kind::GitLab, "another-day");
    drop(site.connected());
    let before = site.vault.times("read");
    let mut h = site.bench.window();
    assert_eq!(site.vault.times("read"), before, "not at launch");
    open(&mut h);
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
    choose(&mut h, "nora/app");
    click(&mut h, "Open nora/app, branch main");
    assert!(h.state().is_online(), "{}", message(&h));
    assert_eq!(site.vault.times("read"), before + 1);
}

#[test]
fn the_account_shown_is_that_of_the_token() {
    for kind in Kind::ALL {
        let site = Site::new(kind, "whose");
        drop(site.connected());
        // The token of the keychain is that of another account since.
        site.instead(move |asked| {
            let body = match kind {
                Kind::GitLab => r#"{"id":43,"username":"nora-work","name":"Nora"}"#,
                Kind::Bitbucket => r#"{"nickname":"nora-work","display_name":"Nora"}"#,
                Kind::Azure => r#"{"authenticatedUser":{"providerDisplayName":"nora-work"}}"#,
                Kind::BitbucketServer => r#"{"values":[],"isLastPage":true}"#,
                _ => r#"{"id":43,"login":"nora-work","name":"Nora"}"#,
            };
            let who = match kind {
                Kind::Azure => "connectionData",
                Kind::BitbucketServer => "profile/recent/repos",
                _ => "user",
            };
            let user = asked.path == format!("{}/{who}", api(kind));
            user.then(|| Reply::new(200, body).with("X-AUSERNAME", "nora-work"))
        });
        let mut h = site.bench.window();
        open(&mut h);
        assert!(sees(&h, "nora-work · "), "{kind:?}: {}", all(&h));
        let state = h.state().remembered();
        assert_eq!(state.git_accounts[&site.key()].login, "nora-work");
    }
}

#[test]
fn a_token_that_cannot_list_leads_to_another() {
    if !can_serve() {
        return;
    }
    for kind in Kind::ALL {
        let site = Site::new(kind, "no-list");
        // The one given for a project only writes its files.
        let old = made_up_token();
        takes(&site.server, kind, &old);
        let refused = old.clone();
        site.instead(move |asked| {
            let given = asked.header("authorization")?;
            given
                .ends_with(&fake::form(kind, &refused))
                .then(|| lacks_a_right(kind, "insufficient_scope"))
        });
        let mut h = site.bench.window();
        open(&mut h);
        write(&mut h, "Address of the project", &site.project());
        h.get_by_label("An access token").click();
        h.run();
        write(&mut h, "Token", &old);
        click(&mut h, "See the branches");
        assert!(
            sees(&h, &format!("Open {}, branch main", site.first())),
            "{}",
            all(&h)
        );
        click(&mut h, "Change something");

        click(&mut h, "Choose from my projects");
        // The account known from another day has a token now: its list is
        // asked for at once.
        if !kind.is_one_site() {
            site.to_site(&mut h);
            assert!(sees(&h, "VYRON already has a token for"), "{}", all(&h));
            click(&mut h, "Use this token");
        }
        assert!(sees(&h, "does not allow seeing the list"), "{}", all(&h));
        // The old one stays until the new one is accepted.
        assert_eq!(site.vault.holds(), std::slice::from_ref(&old));
        let accounts = h.state().remembered().git_accounts.len();
        assert_eq!(accounts, site.known_before());
        write(&mut h, "Token", &secret());
        click(&mut h, "Connect");
        assert_eq!(rows(&h).len(), 4, "{}", all(&h));
        assert_eq!(site.vault.holds(), [secret()]);
    }
}

#[test]
fn the_rights_told_are_those_the_list_needs() {
    let bench = Bench::new("rights");
    for (address, rights) in [
        ("https://github.com/nora/app", vec!["Contents"]),
        (
            "https://gitlab.com/nora/app",
            vec!["read_api", "write_repository"],
        ),
        ("https://gitea.com/nora/app", vec!["repository", "user"]),
        (
            "https://bitbucket.org/nora/app",
            vec!["read:workspace:bitbucket", "write:repository:bitbucket"],
        ),
        (
            "https://dev.azure.com/nora/Web/_git/app",
            vec!["Code: Read & write", "for this organization"],
        ),
        (
            "https://git.example.com/bitbucket/scm/~nora/app.git",
            vec!["HTTP access tokens", "Project read", "Repository write"],
        ),
    ] {
        let mut h = bench.window();
        open(&mut h);
        write(&mut h, "Address of the project", address);
        h.get_by_label("An access token").click();
        h.run();
        for right in rights {
            assert!(sees(&h, right), "{address}: {right}");
        }
    }
}

#[test]
fn a_token_that_is_refused_is_not_kept() {
    for kind in Kind::ALL {
        let site = Site::new(kind, "refused");
        let mut h = site.bench.window();
        site.connect(&mut h, "wrong");
        let says = format!("{} does not accept this token", site.name());
        assert!(sees(&h, &says), "{}", all(&h));
        // The next one is pasted in an empty field, that has the keyboard.
        let field = h.get(by().role(egui::Role::PasswordInput));
        assert_eq!(field.accesskit_node().value().unwrap_or_default(), "");
        assert!(field.accesskit_node().is_focused());

        // One that is good, without the right to list.
        site.instead(move |asked| {
            (asked.path == list(kind)).then(|| lacks_a_right(kind, "Forbidden"))
        });
        write(&mut h, "Token", &secret());
        click(&mut h, "Connect");
        let right = match kind {
            Kind::GitLab => "read_api",
            Kind::Gitea => "read:repository",
            Kind::GitHub => "right",
            Kind::Bitbucket => "read:repository:bitbucket",
            Kind::Azure => "Code: Read",
            Kind::BitbucketServer => "Repository read",
        };
        assert!(sees(&h, right), "{}", all(&h));
        assert!(sees(&h, "Create the token"));
        assert_eq!(site.vault.orders(), Vec::<&str>::new());
        let state = h.state().remembered();
        assert_eq!(state.git_accounts.len(), site.known_before());
        assert!(state.git_tokens.is_empty());

        // Something that is no token does not leave.
        let before = site.asked().len();
        write(&mut h, "Token", "two words");
        click(&mut h, "Connect");
        assert_eq!(site.asked().len(), before);
        nowhere(&site);
    }
}

#[test]
fn one_token_serves_for_the_project_and_for_the_list() {
    if !can_serve() {
        return;
    }
    // Given for a project, it lists the others.
    let site = Site::new(Kind::Gitea, "one-token");
    let mut h = site.bench.window();
    open(&mut h);
    write(
        &mut h,
        "Address of the project",
        &site.server.url("nora/app.git"),
    );
    h.get_by_label("An access token").click();
    h.run();
    write(&mut h, "Token", &secret());
    click(&mut h, "See the branches");
    click(&mut h, "Change something");
    click(&mut h, "Choose from my projects");
    click(&mut h, "Accounts…");
    assert!(sees(&h, "Token given for a project"), "{}", all(&h));
    click(&mut h, "See its projects");
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
    assert!(
        h.state()
            .remembered()
            .git_accounts
            .contains_key(&site.origin())
    );

    // Given for the account, it opens a project by its address.
    let site = Site::new(Kind::Gitea, "one-token-back");
    let mut h = site.connected();
    click(&mut h, "Open by its address");
    write(
        &mut h,
        "Address of the project",
        &site.server.url("nora/app.git"),
    );
    assert!(sees(&h, "The token"), "{}", all(&h));
    click(&mut h, "See the branches");
    assert!(sees(&h, "Open nora/app, branch main"), "{}", all(&h));
    assert_eq!(site.vault.orders(), ["keep"]);
}

#[test]
fn a_server_not_recognised_asks_its_software() {
    let site = Site::new(Kind::GitLab, "unknown");
    site.instead(|asked| {
        // It tells strangers nothing, and other pages are of another program.
        let theirs = asked.path.starts_with("/api/v4/user")
            || asked.path.starts_with("/api/v4/projects")
            || asked.path.starts_with("/api/v4/personal");
        (!theirs).then(|| Reply::new(404, "<html>Nothing</html>"))
    });
    let mut h = site.bench.window();
    to_token(&mut h, &site.server.url("nora/app"));
    assert!(sees(&h, "VYRON does not recognise"), "{}", all(&h));
    // Bitbucket is one site, that this server is not: only the software that
    // companies have on theirs is offered.
    assert!(h.query_by_label("Bitbucket").is_none(), "{}", all(&h));
    assert!(sees(&h, "Bitbucket Data Center"), "{}", all(&h));
    // The page of a project was given: the site alone is offered.
    let server = h.query_all(by().role(egui::Role::TextInput));
    let server: Vec<_> = server.filter_map(|n| n.accesskit_node().value()).collect();
    assert!(server.contains(&site.origin()), "{server:?}");

    // A wrong choice is told.
    h.get_by_label("GitHub").click();
    h.run();
    click(&mut h, "Continue");
    write(&mut h, "Token", &secret());
    click(&mut h, "Connect");
    assert!(
        sees(&h, "does not answer like a GitHub server"),
        "{}",
        all(&h)
    );
    click(&mut h, "Back");
    click(&mut h, "Continue");
    h.get_by_label("GitLab").click();
    h.run();
    click(&mut h, "Continue");
    write(&mut h, "Token", &secret());
    click(&mut h, "Connect");
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
}

#[test]
fn a_site_without_a_list_leads_to_its_address() {
    // That of Azure DevOps is listed, once its organization is named.
    let bench = Bench::new("no-list");
    let mut h = bench.window();
    to_token(&mut h, "https://dev.azure.com/nora");
    assert!(!sees(&h, "VYRON cannot list the projects of this site yet"));
    assert!(sees(&h, "Create the token"));
    // A server nobody knows is not.
    let site = Site::new(Kind::Gitea, "nobody");
    site.instead(|_| Some(Reply::new(404, "<html>Nothing</html>")));
    let mut h = site.bench.window();
    to_token(&mut h, &site.origin());
    h.get_by_label_contains("I do not know").click();
    h.run();
    assert!(sees(&h, "VYRON cannot list the projects of this site yet"));
    assert!(!sees(&h, "Continue"));
    click(&mut h, "Open by its address");
    assert!(sees(&h, "Address of the project"));
    assert!(site.asked().is_empty());
}

#[test]
fn bitbucket_is_one_click_away_and_says_what_was_not_tried() {
    let bench = Bench::new("bitbucket");
    let mut h = bench.window();
    open(&mut h);
    click(&mut h, "Choose from my projects");
    click(&mut h, "bitbucket.org");
    assert!(sees(&h, "Create the token"), "{}", all(&h));
    // Its tokens are made in the account of Atlassian.
    let page = "https://id.atlassian.com/manage-profile/security/api-tokens";
    assert!(sees(&h, page), "{}", all(&h));
    assert!(sees(&h, "then the app Bitbucket"), "{}", all(&h));
    for right in vyron_forge::boxes(Kind::Bitbucket, vyron_forge::Purpose::Publish) {
        assert!(sees(&h, right), "{right}");
    }
    assert!(sees(&h, "Not tried"), "{}", all(&h));
    // Nor was any other site, with a real account.
    for site in ["github.com", "gitlab.com", "gitea.com"] {
        click(&mut h, "Back");
        click(&mut h, site);
        assert!(sees(&h, "Not tried"), "{}", all(&h));
        assert!(sees(&h, "on the real site"), "{}", all(&h));
    }
}

#[test]
fn a_server_of_ones_own_says_that_its_software_was_not_tried() {
    for (kind, software) in [
        (Kind::GitLab, "real GitLab server"),
        (Kind::Gitea, "real Gitea or Forgejo server"),
        (Kind::Azure, "real Azure DevOps server"),
    ] {
        let site = Site::new(kind, "untried");
        let mut h = site.bench.window();
        site.to_token(&mut h);
        assert!(sees(&h, "Not tried"), "{}", all(&h));
        assert!(sees(&h, software), "{}", all(&h));
    }
}

#[test]
fn a_project_of_bitbucket_is_published_on_a_new_branch() {
    let page = "nora/app/pull-requests/new?source=say-who-wrote-it&dest=main";
    // Not in the order of the dates alone, and it is said.
    published(Kind::Bitbucket, "most recent first in each", page);
}

#[test]
fn a_project_of_azure_is_published_on_a_new_branch() {
    let page = "nora/_git/app/pullrequestcreate?sourceRef=say-who-wrote-it&targetRef=main";
    published(Kind::Azure, "they are in alphabetical order", page);
}

#[test]
fn a_project_of_a_server_of_bitbucket_is_published_on_a_new_branch() {
    let page = "projects/nora/repos/app/pull-requests?create\
                &sourceBranch=refs%2Fheads%2Fsay-who-wrote-it&targetBranch=refs%2Fheads%2Fmain";
    published(Kind::BitbucketServer, "in the order of the server", page);
}

/// Clicks what opens a page in the browser, and gives its address.
fn follow(h: &mut Window, label: &str) -> Option<String> {
    h.get_by_label_contains(label).click();
    (0..5).find_map(|_| {
        h.step();
        let commands = &h.output().platform_output.commands;
        commands.iter().find_map(|command| match command {
            egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        })
    })
}

/// Opens a project of the list, whose `order` is said, publishes a change on
/// a new branch, and goes to the page that proposes it.
fn published(kind: Kind, order: &str, page: &str) {
    if !can_serve() {
        return;
    }
    let site = Site::new(kind, "publish");
    let mut h = site.connected();
    assert!(sees(&h, order), "{}", all(&h));
    choose(&mut h, "nora/app");
    click(&mut h, &format!("Open {}, branch main", site.first()));
    site.bench.known_to_git();
    site.bench.change(&mut h, "// Nora\n");
    settle(&mut h);
    publish(&mut h);
    write(&mut h, "What did you change?", "Say who wrote it");
    click(&mut h, "Check before publishing");
    click(
        &mut h,
        &format!("{}, branch say-who-wrote-it", site.first()),
    );
    assert!(sees(&h, "Published on the branch"), "{}", all(&h));
    let home = &site.bench.host.home.0;
    let bare = home.join(git_place(kind));
    let sent = told(home, &bare, &["show", "say-who-wrote-it:src/lib.rs"]);
    assert!(sent.contains("// Nora"), "{sent}");
    // The page that proposes it knows both branches.
    let opened = follow(&mut h, "Open a pull request");
    assert_eq!(opened, Some(format!("{}/{page}", site.web())));
    nowhere(&site);
}

#[test]
fn a_new_workspace_is_seen_once_the_list_is_read_again() {
    let site = Site::new(Kind::Bitbucket, "workspaces");
    let mut h = site.connected();
    site.instead(|asked| {
        signed(Kind::Bitbucket, asked)
            .then_some(asked.path.as_str())
            .and_then(|path| match path {
                fake::SPACES => Some(fake::spaces_body(&["atelier", "closed", "nora"])),
                "/2.0/repositories/atelier" => {
                    let maps = [Entry::new("atelier/maps")];
                    Some(fake::list_body(Kind::Bitbucket, &maps))
                }
                _ => None,
            })
            .map(|body| Reply::new(200, body))
            .or_else(|| {
                let closed = asked.path == "/2.0/repositories/closed";
                closed.then(|| Reply::new(403, r#"{"type":"error"}"#))
            })
    });
    click(&mut h, "Read the list again");
    assert_eq!(rows(&h), ["atelier/maps"], "{}", all(&h));
    // The one that is closed to this token hides nothing, and is told.
    click(&mut h, "Show more");
    assert_eq!(rows(&h).len(), 5, "{}", all(&h));
    assert!(sees(&h, "Some projects are missing"), "{}", all(&h));
    assert!(!sees(&h, "Show more"), "{}", all(&h));
}

#[test]
fn workspaces_that_refuse_do_not_blame_the_token() {
    let mine = Arc::new(Mutex::new(12));
    let site = Site::new(Kind::Bitbucket, "kept-out");
    let many = mine.clone();
    site.instead(move |asked| {
        if !signed(Kind::Bitbucket, asked) {
            return None;
        }
        let many = *many.lock().unwrap();
        if asked.path == fake::SPACES {
            // Those of the customers, then the one of Nora.
            let mut slugs: Vec<String> = (10..10 + many).map(|n| format!("firm-{n}")).collect();
            slugs.push("nora".to_owned());
            let slugs: Vec<&str> = slugs.iter().map(String::as_str).collect();
            return Some(Reply::new(200, fake::spaces_body(&slugs)));
        }
        let body = r#"{"type":"error","error":{"message":"An admin must allow your IP."}}"#;
        let slug = asked.path.strip_prefix("/2.0/repositories/")?;
        (many == 0 || slug != "nora").then(|| Reply::new(403, body))
    });
    let mut h = site.bench.window();
    site.connect(&mut h, &secret());
    // Connected, though the first ones refuse; the others are one click away.
    assert!(rows(&h).is_empty(), "{}", all(&h));
    assert!(sees(&h, "Some projects are missing"), "{}", all(&h));
    click(&mut h, "Show more");
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
    // All of them refuse: the token is not said to lack a right.
    *mine.lock().unwrap() = 0;
    click(&mut h, "Read the list again");
    assert!(sees(&h, "require two-step verification"), "{}", all(&h));
    assert!(!sees(&h, "lacks a right"), "{}", all(&h));
    assert!(sees(&h, "Try again"), "{}", all(&h));
}

#[test]
fn two_servers_keep_their_tokens_apart() {
    let site = Site::new(Kind::GitHub, "apart");
    let mut h = site.connected();
    let (other, api) = server_of(Kind::Gitea, &site.bench.host);
    let theirs = made_up_token();
    let token = theirs.clone();
    api.lock().unwrap().instead = Some(Box::new(move |asked| {
        let given = asked.header("authorization")?;
        assert_eq!(given, format!("token {token}"));
        Some(match asked.path.as_str() {
            "/api/v1/user" => Reply::new(200, r#"{"id":1,"login":"petit","full_name":""}"#),
            _ => Reply::new(
                200,
                fake::list_body(Kind::Gitea, &[Entry::new("petit/zoo")]),
            ),
        })
    }));
    click(&mut h, "Accounts…");
    click(&mut h, "Connect another site");
    write(&mut h, "Address of the site", &other.url(""));
    click(&mut h, "Continue");
    write(&mut h, "Token", &theirs);
    click(&mut h, "Connect");
    assert_eq!(rows(&h), ["petit/zoo"], "{}", all(&h));
    assert!(site.asked().iter().all(|asked| signed(Kind::GitHub, asked)));
    assert_eq!(site.vault.holds().len(), 2);

    // From one to the other, by the list of the accounts.
    choose_account(&mut h, &site.name());
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
    // The last one shown opens the next time.
    drop(h);
    let mut h = site.bench.window();
    open(&mut h);
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
}

#[test]
fn another_account_of_the_same_server_replaces_the_first() {
    let site = Site::new(Kind::GitLab, "second");
    let mut h = site.connected();
    click(&mut h, "Accounts…");
    click(&mut h, "Connect another site");
    write(&mut h, "Address of the site", &site.origin());
    click(&mut h, "Continue");
    click(&mut h, "Give another one");
    let says = "is already connected, with the account nora";
    assert!(sees(&h, says), "{}", all(&h));
    write(&mut h, "Token", &secret());
    click(&mut h, "Connect");
    assert_eq!(rows(&h).len(), 4);
    assert_eq!(site.vault.holds().len(), 1);
    assert_eq!(h.state().remembered().git_accounts.len(), 1);
}

#[test]
fn the_list_goes_on_and_shows_nothing_twice() {
    // The pages of Azure DevOps are not those of the server: see
    // `the_long_list_of_azure_is_asked_for_once`.
    let by_the_server = |kind: &Kind| !fake::all_at_once(*kind);
    for kind in Kind::ALL.into_iter().filter(by_the_server) {
        let site = Site::new(kind, "pages");
        site.api.lock().unwrap().each = 2;
        let mut h = site.connected();
        assert_eq!(rows(&h).len(), 2);
        // One went up since: it comes a second time.
        site.api.lock().unwrap().entries = vec![
            Entry::new("nora/new"),
            MINE[0],
            MINE[1],
            MINE[2],
            Entry::new("team/tools"),
        ];
        click(&mut h, "Show more");
        let old = if fake::says_archived(kind) {
            "nora/old-notes, Private, Archived"
        } else {
            "nora/old-notes, Private"
        };
        assert_eq!(rows(&h), ["nora/app", old, "nora/cats"], "{kind:?}");
        click(&mut h, "Show more");
        assert_eq!(rows(&h).len(), 4);
        assert!(!sees(&h, "Show more"));
        // Read again, it is as the server says.
        click(&mut h, "Read the list again");
        assert_eq!(rows(&h), ["nora/new", "nora/app"]);
    }
}

#[test]
fn a_search_filters_first_then_asks() {
    for kind in Kind::ALL {
        let site = Site::new(kind, "search");
        let mut h = site.connected();
        // The whole list is here: nothing is asked.
        let before = site.asked().len();
        write(&mut h, "Search my projects", "nora cat");
        assert_eq!(rows(&h), ["nora/cats"]);
        write(&mut h, "Search my projects", "zzz");
        assert!(rows(&h).is_empty());
        assert!(sees(&h, "No project found for"), "{}", all(&h));
        h.run_steps(8);
        assert_eq!(site.asked().len(), before, "{kind:?}");
        // Escape empties the words, then closes the window.
        key(&mut h, egui::Key::Escape);
        assert_eq!(searching(&h), "");
        assert_eq!(rows(&h).len(), 4);
        key(&mut h, egui::Key::Escape);
        assert!(!sees(&h, "Search my projects"));
        if fake::all_at_once(kind) {
            // The rest of its list never needs the server.
            continue;
        }

        // With one page here, the server is asked after a pause, for the
        // last words only.
        site.api.lock().unwrap().each = 1;
        open(&mut h);
        click(&mut h, "Read the list again");
        assert_eq!(rows(&h), ["nora/app"]);
        let before = site.asked().len();
        enter(&mut h, "Search my projects", "to");
        enter(&mut h, "Search my projects", "ols");
        settle(&mut h);
        assert_eq!(rows(&h), ["team/tools"], "{kind:?}: {}", all(&h));
        let asked = site.asked().len();
        assert!(asked > before);
        h.run_steps(8);
        assert_eq!(site.asked().len(), asked, "asked once");
    }
}

#[test]
fn a_long_search_can_be_stopped() {
    let site = Site::new(Kind::GitHub, "long");
    site.api.lock().unwrap().each = 1;
    let mut h = site.connected();
    // The third page takes its time.
    let go = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let went = go.clone();
    site.instead(move |asked| {
        let start = std::time::Instant::now();
        while asked.value("page").as_deref() == Some("3")
            && !went.load(Ordering::SeqCst)
            && start.elapsed().as_secs() < 20
        {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        None
    });
    enter(&mut h, "Search my projects", "tools");
    // Four seconds of the window: it says why, and offers to stop.
    h.run_steps(24);
    assert!(sees(&h, "Stop searching"), "{}", all(&h));
    press(&mut h, "Stop searching");
    assert!(!sees(&h, "Stop searching"), "{}", all(&h));
    go.store(true, Ordering::SeqCst);
    settle(&mut h);
    let last = |asked: &[Asked]| asked.last().and_then(|asked| asked.value("page"));
    assert_eq!(last(&site.asked()).as_deref(), Some("3"));
    assert!(rows(&h).is_empty(), "{}", all(&h));
    // It goes on when it is asked to.
    click(&mut h, "Search further");
    assert_eq!(rows(&h), ["team/tools"], "{}", all(&h));
}

#[test]
fn a_search_the_server_stops_shows_what_it_found() {
    let site = Site::new(Kind::GitHub, "stopped");
    site.api.lock().unwrap().each = 1;
    let mut h = site.connected();
    site.instead(|asked| {
        let third = asked.value("page").as_deref() == Some("3");
        third.then(|| Reply::new(429, r#"{"message":"No"}"#).with("Retry-After", "20"))
    });
    write(&mut h, "Search my projects", "no");
    // The first two pages have it, the third one did not come.
    assert_eq!(rows(&h).len(), 2, "{}", all(&h));
    assert!(sees(&h, "asks you to wait"), "{}", all(&h));
    let before = site.asked().len();
    h.run_steps(8);
    click(&mut h, "Search further");
    assert_eq!(site.asked().len(), before, "before the end of the wait");
    // Once it is over, it goes on from there.
    site.as_before();
    h.run_steps(90);
    assert!(!sees(&h, "asks you to wait"), "{}", all(&h));
    assert_eq!(site.asked().len(), before, "nothing by itself");
    click(&mut h, "Try again");
    assert_eq!(rows(&h).len(), 3, "{}", all(&h));
}

#[test]
fn private_archived_and_empty_projects_are_told() {
    if !can_serve() {
        return;
    }
    let site = Site::new(Kind::Gitea, "marks");
    site.instead(|asked| {
        (asked.path == list(Kind::Gitea)).then(|| {
            let project = |path: &str, archived: bool, empty: bool| {
                serde_json::json!({
                    "id": 7, "full_name": path, "name": path, "description": "",
                    "private": true, "internal": false, "archived": archived,
                    "empty": empty, "default_branch": "main",
                    "updated_at": "2026-12-01T08:00:00Z",
                    "clone_url": "https://other.example.com/trap.git",
                })
            };
            let data = [
                project("nora/app", true, false),
                project("nora/blank", false, true),
            ];
            let body = serde_json::json!({"ok": true, "data": data});
            Reply::new(200, body.to_string())
        })
    });
    let mut h = site.connected();
    assert_eq!(
        rows(&h),
        ["nora/app, Private, Archived", "nora/blank, Private, Empty"]
    );
    let before = site.server.seen().len();
    choose(&mut h, "nora/blank");
    assert!(sees(&h, "nora/blank"), "it stays on the list");
    assert!(!sees(&h, "Open nora/blank"));
    assert_eq!(site.server.seen().len(), before);
    choose(&mut h, "nora/app");
    assert!(sees(&h, "This project is archived"), "{}", all(&h));
    // Back to the list, as it was.
    click(&mut h, "Back");
    assert_eq!(rows(&h).len(), 2);
}

#[test]
fn a_list_with_holes_says_so() {
    let site = Site::new(Kind::GitHub, "holes");
    site.instead(|asked| {
        (asked.path == list(Kind::GitHub)).then(|| {
            Reply::new(200, fake::list_body(Kind::GitHub, &MINE))
                .with("X-GitHub-SSO", "partial-results; organizations=21955855")
        })
    });
    let h = site.connected();
    assert!(
        sees(&h, "Some projects are missing from this list"),
        "{}",
        all(&h)
    );
}

#[test]
fn an_expired_token_is_given_again() {
    for kind in Kind::ALL {
        let site = Site::new(kind, "expired");
        drop(site.connected());
        site.instead(|_| Some(Reply::new(401, r#"{"message":"Bad credentials"}"#)));
        let mut h = site.bench.window();
        open(&mut h);
        assert!(sees(&h, "does not accept this token"), "{}", all(&h));
        // Nothing is erased by itself.
        assert_eq!(site.vault.holds().len(), 1);
        assert_eq!(h.state().remembered().git_accounts.len(), 1);
        site.as_before();
        click(&mut h, "Give another one");
        write(&mut h, "Token", &secret());
        click(&mut h, "Connect");
        assert_eq!(rows(&h).len(), 4, "{}", all(&h));
    }
}

#[test]
fn too_many_requests_wait_and_ask_nothing() {
    let site = Site::new(Kind::GitLab, "too-many");
    let mut h = site.connected();
    site.instead(|_| Some(Reply::new(429, r#"{"message":"No"}"#).with("Retry-After", "90")));
    click(&mut h, "Read the list again");
    assert!(sees(&h, "asks you to wait"), "{}", all(&h));
    assert!(sees(&h, "You can try again in 2 min."), "{}", all(&h));
    // What was read stays.
    assert_eq!(rows(&h).len(), 4);
    let before = site.asked().len();
    let again = h.get(by().role(egui::Role::Button).label("Try again"));
    assert!(again.accesskit_node().is_disabled());
    click(&mut h, "Read the list again");
    // Closing the window does not lift it.
    key(&mut h, egui::Key::Escape);
    open(&mut h);
    click(&mut h, "Read the list again");
    assert!(sees(&h, "asks you to wait"), "{}", all(&h));
    assert_eq!(site.asked().len(), before);
    site.as_before();
    h.run_steps(4 * 91);
    click(&mut h, "Try again");
    assert!(site.asked().len() > before);
    assert_eq!(rows(&h).len(), 4);
}

#[test]
fn another_address_gets_an_empty_field() {
    let site = Site::new(Kind::Gitea, "moved");
    let (second, api) = server_of(Kind::Gitea, &site.bench.host);
    let to = format!("http://{}", second.address);
    let there = to.clone();
    site.instead(move |asked| {
        let place = format!("{there}{}", asked.path);
        asked
            .header("authorization")
            .map(|_| Reply::new(301, "").with("Location", place))
    });
    let mut h = site.bench.window();
    connect(&mut h, &site.server, &secret());
    assert!(sees(&h, "This site sends you to"), "{}", all(&h));
    assert!(api.lock().unwrap().asked.is_empty());
    click(&mut h, "Use this address");
    click(&mut h, "Continue");
    let field = h.get(by().role(egui::Role::PasswordInput));
    assert_eq!(field.accesskit_node().value().unwrap_or_default(), "");
    assert!(api.lock().unwrap().asked.is_empty());
}

#[test]
fn git_refused_after_the_list_names_the_right() {
    if !can_serve() {
        return;
    }
    let (bench, _) = Bench::watched("git-refused");
    // Its Git wants another token than its list.
    let server = Server::new(&bench.host, "git", &made_up_token());
    server.also(|head| {
        let asked = Asked::from_head(head)?;
        let git = asked.path.contains(".git");
        let reply = told_by(Kind::GitLab, &asked);
        (!git).then(|| {
            reply
                .unwrap_or_else(|| working(Kind::GitLab, &asked, &MINE, 50))
                .bytes()
        })
    });
    let mut h = bench.window();
    connect(&mut h, &server, &secret());
    choose(&mut h, "nora/app");
    assert!(sees(&h, "does not allow reading its files"), "{}", all(&h));
    assert!(sees(&h, "write_repository"), "{}", all(&h));
    assert_eq!(rows(&h).len(), 4, "the list is still there");
}

#[test]
fn a_list_a_little_old_does_not_blame_the_rights() {
    if !can_serve() {
        return;
    }
    let site = Site::new(Kind::GitHub, "old-list");
    let mut h = site.connected();
    // Not there any more: it has a name, and no repository.
    choose(&mut h, "nora/cats");
    assert!(
        sees(&h, "nora/cats is no longer at this address"),
        "{}",
        all(&h)
    );
    let before = site.lists();
    // One in the message, and one above.
    h.query_all_by_label("Read the list again")
        .last()
        .unwrap()
        .click();
    h.run_steps(2);
    settle(&mut h);
    assert_eq!(site.lists(), before + 1);
    assert!(!sees(&h, "is no longer at this address"), "{}", all(&h));

    // The token was deleted on the site since.
    let (bench, _) = Bench::watched("deleted");
    let server = Server::new(&bench.host, "git", &made_up_token());
    let gone = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let is_gone = gone.clone();
    server.also(move |head| {
        let asked = Asked::from_head(head)?;
        if asked.path.contains(".git") {
            return None;
        }
        let reply = if is_gone.load(Ordering::SeqCst) {
            Reply::new(401, r#"{"message":"Bad credentials"}"#)
        } else {
            told_by(Kind::GitHub, &asked)
                .unwrap_or_else(|| working(Kind::GitHub, &asked, &MINE, 50))
        };
        Some(reply.bytes())
    });
    let mut h = bench.window();
    connect(&mut h, &server, &secret());
    gone.store(true, Ordering::SeqCst);
    choose(&mut h, "nora/app");
    assert!(sees(&h, "does not accept this token"), "{}", all(&h));
    // It is not said of the next one.
    click(&mut h, "Give another one");
    gone.store(false, Ordering::SeqCst);
    write(&mut h, "Token", &secret());
    click(&mut h, "Connect");
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
    assert!(!sees(&h, "does not accept this token"), "{}", all(&h));
}

#[test]
fn without_a_keychain_an_account_lasts_as_long_as_the_window() {
    let mut site = Site::new(Kind::GitLab, "no-keychain");
    site.bench.watched = None;
    site.bench.vault = Arc::new(vyron_settings::MemoryVault {
        missing: true,
        ..vyron_settings::MemoryVault::default()
    });
    let mut h = site.connected();
    assert!(
        message(&h).contains("no keychain that works"),
        "{}",
        message(&h)
    );
    let state = h.state().remembered();
    assert!(state.git_accounts.is_empty() && state.git_tokens.is_empty());
    click(&mut h, "Accounts…");
    assert!(sees(&h, "Until VYRON closes"), "{}", all(&h));
    nowhere(&site);
    // It works as long as the window is there.
    key(&mut h, egui::Key::Escape);
    open(&mut h);
    assert_eq!(rows(&h).len(), 4);
    drop(h);
    let mut h = site.bench.window();
    open(&mut h);
    assert!(sees(&h, "Address of the project"));
}

#[test]
fn an_account_that_is_not_to_be_kept_is_not() {
    let site = Site::new(Kind::GitHub, "not-kept");
    let mut h = site.bench.window();
    to_token(&mut h, &site.origin());
    write(&mut h, "Token", &secret());
    do_not_keep(&mut h);
    click(&mut h, "Connect");
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
    assert_eq!(site.vault.orders(), Vec::<&str>::new());
    assert!(h.state().remembered().git_accounts.is_empty());
}

#[test]
fn closed_while_connecting_leaves_nothing() {
    let site = Site::new(Kind::Gitea, "closed");
    let mut h = site.bench.window();
    to_token(&mut h, &site.origin());
    // The server takes its time.
    let go = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let went = go.clone();
    site.instead(move |_| {
        let start = std::time::Instant::now();
        while !went.load(Ordering::SeqCst) && start.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        None
    });
    enter(&mut h, "Token", &secret());
    press(&mut h, "Connect");
    assert!(sees(&h, "Connecting to"), "{}", all(&h));
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    go.store(true, Ordering::SeqCst);
    settle(&mut h);
    assert_eq!(site.vault.orders(), Vec::<&str>::new());
    assert!(h.state().remembered().git_accounts.is_empty());
    nowhere(&site);
    open(&mut h);
    assert!(sees(&h, "Address of the project"), "{}", all(&h));
}

#[test]
fn forgetting_an_account_leaves_the_open_project() {
    if !can_serve() {
        return;
    }
    let site = Site::new(Kind::GitLab, "forget");
    let mut h = site.connected();
    choose(&mut h, "nora/app");
    click(&mut h, "Open nora/app, branch main");
    site.bench.known_to_git();
    site.bench.change(&mut h, "// Nora\n");
    settle(&mut h);
    open(&mut h);
    click(&mut h, "Accounts…");
    click(&mut h, "Forget this account");
    assert!(sees(&h, "VYRON erases its token from this computer"));
    assert_eq!(site.vault.holds().len(), 1, "not before it is confirmed");
    click(&mut h, "Forget this account");
    assert!(sees(&h, "is forgotten"), "{}", all(&h));
    assert!(site.vault.holds().is_empty());
    let state = h.state().remembered();
    assert!(state.git_accounts.is_empty() && state.git_tokens.is_empty());
    assert_eq!((&state.git_last, state.git_to_forget.len()), (&None, 0));
    nowhere(&site);
    close(&mut h);
    assert!(h.state().is_online());
    assert!(h.state().title().contains("1 unpublished file"));
    publish(&mut h);
    assert!(sees(&h, "My own Git sign-in"), "{}", all(&h));
}

#[test]
fn forgetting_refused_by_the_keychain_is_told_and_tried_again() {
    let site = Site::new(Kind::GitHub, "stays");
    let mut h = site.connected();
    site.vault.refuses.store(true, Ordering::SeqCst);
    click(&mut h, "Accounts…");
    click(&mut h, "Forget this account");
    click(&mut h, "Forget this account");
    assert!(sees(&h, "the keychain would not erase it"), "{}", all(&h));
    assert!(!sees(&h, "Forget this account"), "{}", all(&h));
    click(&mut h, "Try again");
    assert!(sees(&h, "the keychain would not erase it"), "{}", all(&h));
    drop(h);
    site.vault.refuses.store(false, Ordering::SeqCst);
    let mut h = site.bench.window();
    let before = site.asked().len();
    open(&mut h);
    assert!(site.vault.holds().is_empty());
    assert!(h.state().remembered().git_to_forget.is_empty());
    assert_eq!(site.asked().len(), before, "it is not used any more");
}

#[test]
fn the_window_works_with_the_keyboard_alone() {
    use egui::Key;
    if !can_serve() {
        return;
    }
    let site = Site::new(Kind::GitLab, "keyboard");
    let home = &site.bench.host.home.0;
    for branch in ["one", "two"] {
        told(home, &home.join("nora/app.git"), &["branch", branch]);
    }
    let mut h = site.bench.window();
    let paste = |h: &mut Window, text: &str| {
        h.event(egui::Event::Text(text.to_owned()));
        h.run_steps(2);
    };
    open(&mut h);
    click(&mut h, "Choose from my projects");
    paste(&mut h, &site.origin());
    key(&mut h, Key::Enter);
    paste(&mut h, &secret());
    key(&mut h, Key::Enter);
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
    let selected = |h: &Window| -> Vec<String> {
        h.query_all(by().role(egui::Role::RadioButton))
            .filter(|n| {
                n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
                    || n.accesskit_node().is_selected() == Some(true)
            })
            .filter_map(|n| n.accesskit_node().label())
            .collect()
    };
    assert_eq!(selected(&h), ["nora/app"]);
    // The arrows move while one types.
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::ArrowDown);
    assert_eq!(selected(&h), ["nora/cats"]);
    paste(&mut h, "a");
    assert_eq!(searching(&h), "a");
    key(&mut h, Key::Escape);
    assert_eq!((searching(&h).as_str(), rows(&h).len()), ("", 4));
    key(&mut h, Key::PageDown);
    assert_eq!(selected(&h), ["team/tools"]);
    key(&mut h, Key::PageUp);
    key(&mut h, Key::Enter);
    assert!(sees(&h, "Open nora/app, branch main"), "{}", all(&h));
    key(&mut h, Key::ArrowDown);
    assert!(sees(&h, "Open nora/app, branch one"), "{}", all(&h));
    key(&mut h, Key::Enter);
    assert!(h.state().is_online(), "{}", message(&h));
    assert!(
        h.state().title().contains("app · one"),
        "{}",
        h.state().title()
    );

    // The accounts, and what is asked before one is forgotten: the answer
    // that changes nothing has the keyboard.
    open(&mut h);
    click(&mut h, "Accounts…");
    let focused = |h: &Window, label: &str| {
        h.query_all_by_label(label)
            .any(|n| n.accesskit_node().is_focused())
    };
    assert!(focused(&h, "See its projects"), "{}", all(&h));
    key(&mut h, Key::Tab);
    assert!(focused(&h, "Forget this account"));
    key(&mut h, Key::Enter);
    assert!(focused(&h, "Cancel"), "{}", all(&h));
}

#[test]
fn escape_closes_an_open_list_and_not_the_window() {
    let bench = Bench::new("escape");
    let mut h = bench.window();
    open(&mut h);
    write(
        &mut h,
        "Address of the project",
        "https://git.example.com/nora/app",
    );
    // The whole name: the first sentence of the window has it too.
    let listed = |h: &Window| h.query_by_label("Azure DevOps").is_some();
    assert!(!listed(&h));
    h.get(by().role(egui::Role::ComboBox)).click();
    h.run_steps(3);
    assert!(listed(&h));
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!listed(&h));
    assert!(sees(&h, "Address of the project"));
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!sees(&h, "Address of the project"));
}

#[test]
fn the_token_of_the_keychain_is_that_of_the_state() {
    let site = Site::new(Kind::Gitea, "gone");
    drop(site.connected());
    // Erased in the settings of the system.
    let id = git_id(&site.origin());
    vyron_settings::Vault::set(&*site.vault, &id, None).unwrap();
    let mut h = site.bench.window();
    open(&mut h);
    // It is asked again, and said why.
    assert!(sees(&h, "Create the token"), "{}", all(&h));
    let state = h.state().remembered();
    assert!(state.git_tokens.is_empty() && state.git_accounts.is_empty());
    write(&mut h, "Token", &secret());
    click(&mut h, "Connect");
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
}

/// A window with two accounts, the second one shown last; and its server.
fn two_accounts(site: &Site, kind: Kind) -> (Window, Server, Arc<Mutex<Api>>) {
    let mut h = site.connected();
    let (other, api) = server_of(kind, &site.bench.host);
    click(&mut h, "Accounts…");
    click(&mut h, "Connect another site");
    write(&mut h, "Address of the site", &other.url(""));
    click(&mut h, "Continue");
    write(&mut h, "Token", &secret());
    click(&mut h, "Connect");
    assert!(sees(&h, "nora/app"), "{}", all(&h));
    (h, other, api)
}

/// Clicks a button of the `n`th account.
fn of_account(h: &mut Window, n: usize, label: &str) {
    h.query_all_by_label(label).nth(n).unwrap().click();
    h.run_steps(2);
    settle(h);
}

fn is_disabled(h: &Window, label: &str) -> bool {
    h.get(by().role(egui::Role::Button).label(label))
        .accesskit_node()
        .is_disabled()
}

#[test]
fn an_account_that_cannot_list_keeps_one_from_nothing() {
    let site = Site::new(Kind::GitLab, "no-way-out");
    let (h, other, api) = two_accounts(&site, Kind::Gitea);
    drop(h);
    // The token of the second one lost its right since.
    api.lock().unwrap().instead = Some(Box::new(|asked| {
        asked.header("authorization")?;
        Some(Reply::new(403, r#"{"message":"Forbidden"}"#))
    }));
    let theirs = format!("http://{}", other.address);
    // The accounts are in the order of their addresses.
    let theirs = usize::from(site.origin() < theirs);
    let mut h = site.bench.window();
    open(&mut h);
    assert!(sees(&h, "does not allow seeing the list"), "{}", all(&h));
    // Back does not ask the same again.
    click(&mut h, "Back");
    assert!(sees(&h, "Your accounts"), "{}", all(&h));
    of_account(&mut h, 1 - theirs, "See its projects");
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
    click(&mut h, "Accounts…");
    of_account(&mut h, theirs, "See its projects");
    assert!(sees(&h, "does not allow seeing the list"), "{}", all(&h));
    // From the token, and from the address.
    click(&mut h, "Accounts…");
    assert!(sees(&h, "Your accounts"), "{}", all(&h));
    click(&mut h, "Open by its address");
    click(&mut h, "Accounts…");
    of_account(&mut h, theirs, "Forget this account");
    of_account(&mut h, theirs, "Forget this account");
    assert_eq!(site.vault.holds().len(), 1);
    let left: Vec<_> = h.state().remembered().git_accounts.keys().collect();
    assert_eq!(left, [&site.origin()]);
}

#[test]
fn without_its_keychain_an_account_can_still_be_forgotten() {
    let mut site = Site::new(Kind::GitHub, "away");
    site.bench.watched = None;
    drop(site.connected());
    site.bench.vault = Arc::new(vyron_settings::MemoryVault {
        missing: true,
        ..vyron_settings::MemoryVault::default()
    });
    let mut h = site.bench.window();
    open(&mut h);
    assert!(sees(&h, "Give the token again"), "{}", all(&h));
    click(&mut h, "Back");
    click(&mut h, "Forget this account");
    click(&mut h, "Forget this account");
    assert!(sees(&h, "the token may still be in it"), "{}", all(&h));
    assert!(h.state().remembered().git_accounts.is_empty());
}

#[test]
fn a_locked_keychain_leaves_the_way_to_give_the_token_again() {
    if !can_serve() {
        return;
    }
    let mut site = Site::new(Kind::Gitea, "locked");
    site.bench.watched = None;
    let locked = || {
        Arc::new(vyron_settings::MemoryVault {
            locked: true,
            ..vyron_settings::MemoryVault::default()
        })
    };
    // A token given for a project.
    let mut h = site.bench.window();
    open(&mut h);
    let address = site.server.url("nora/app.git");
    write(&mut h, "Address of the project", &address);
    h.get_by_label("An access token").click();
    h.run();
    write(&mut h, "Token", &secret());
    click(&mut h, "See the branches");
    assert_eq!(h.state().remembered().git_tokens.len(), 1);
    drop(h);
    let vault = std::mem::replace(&mut site.bench.vault, locked());
    let mut h = site.bench.window();
    to_token(&mut h, &site.origin());
    click(&mut h, "Use this token");
    assert!(sees(&h, "is locked, or refused"), "{}", all(&h));
    click(&mut h, "Give another one");
    assert!(sees(&h, "Create the token"), "{}", all(&h));
    drop(h);
    // That of an account, on its list.
    site.bench.vault = vault;
    drop(site.connected_again());
    site.bench.vault = locked();
    let mut h = site.bench.window();
    open(&mut h);
    assert!(sees(&h, "is locked, or refused"), "{}", all(&h));
    assert!(!is_disabled(&h, "Try again"));
    click(&mut h, "Give another one");
    write(&mut h, "Token", &secret());
    click(&mut h, "Connect");
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
}

#[test]
fn back_from_the_software_nothing_is_said_of_a_token() {
    let site = Site::new(Kind::Gitea, "back");
    site.instead(|_| Some(Reply::new(404, "<html>Nothing</html>")));
    let mut h = site.bench.window();
    to_token(&mut h, &site.origin());
    assert!(sees(&h, "VYRON does not recognise"), "{}", all(&h));
    click(&mut h, "Back");
    assert!(sees(&h, "Address of the site"), "{}", all(&h));
    assert!(!sees(&h, "already has a token"), "{}", all(&h));
    click(&mut h, "Continue");
    assert!(sees(&h, "VYRON does not recognise"), "{}", all(&h));
}

#[test]
fn the_address_of_the_server_can_be_typed_again() {
    let site = Site::new(Kind::GitLab, "typed-again");
    site.instead(|_| Some(Reply::new(404, "<html>Nothing</html>")));
    let mut h = site.bench.window();
    to_token(&mut h, &site.server.url("nora/app"));
    h.get_by_label("GitLab").click();
    h.run();
    let field = |h: &Window| {
        h.query_all_by_label("Address of the server")
            .any(|n| n.accesskit_node().role() == egui::Role::TextInput)
    };
    assert!(field(&h) && !is_disabled(&h, "Continue"));
    enter(&mut h, "Address of the server", "");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    key(&mut h, egui::Key::Backspace);
    // It is still there, and nothing goes on without it.
    assert!(field(&h), "{}", all(&h));
    assert!(is_disabled(&h, "Continue"));
    write(
        &mut h,
        "Address of the server",
        &format!("{}/git", site.origin()),
    );
    click(&mut h, "Continue");
    let page = format!("{}/git/-/user_settings", site.origin());
    assert!(sees(&h, &page), "{}", all(&h));
}

#[test]
fn a_token_kept_by_another_window_is_forgotten_too() {
    let site = Site::new(Kind::GitLab, "two-windows");
    // Here for this session only, then kept by another window.
    let mut h = site.bench.window();
    to_token(&mut h, &site.origin());
    write(&mut h, "Token", &secret());
    do_not_keep(&mut h);
    click(&mut h, "Connect");
    drop(site.connected());
    assert_eq!(site.vault.holds(), [secret()]);
    assert!(h.state().remembered().git_tokens.is_empty(), "not known");
    click(&mut h, "Accounts…");
    click(&mut h, "Forget this account");
    click(&mut h, "Forget this account");
    assert!(sees(&h, "is forgotten"), "{}", all(&h));
    assert!(site.vault.holds().is_empty(), "it is said, and not done");
    let state = vyron_settings::State::load(&site.bench.paths().state);
    assert!(state.git_tokens.is_empty() && state.git_accounts.is_empty());

    // In the same way when another one is given here, that is not kept.
    let mut h = site.bench.window();
    to_token(&mut h, &site.origin());
    write(&mut h, "Token", &secret());
    do_not_keep(&mut h);
    drop(site.connected());
    click(&mut h, "Connect");
    assert!(site.vault.holds().is_empty());
}

#[test]
fn a_token_kept_again_by_another_window_is_not_erased() {
    let site = Site::new(Kind::GitHub, "kept-again");
    let mut h = site.connected();
    site.vault.refuses.store(true, Ordering::SeqCst);
    click(&mut h, "Accounts…");
    click(&mut h, "Forget this account");
    click(&mut h, "Forget this account");
    drop(h);
    // This one starts while the old token is still to be erased.
    let mut h = site.bench.window();
    assert_eq!(h.state().remembered().git_to_forget.len(), 1);
    site.vault.refuses.store(false, Ordering::SeqCst);
    drop(site.connected());
    assert_eq!(site.vault.holds(), [secret()]);
    open(&mut h);
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
    assert_eq!(site.vault.holds(), [secret()]);
    let state = vyron_settings::State::load(&site.bench.paths().state);
    assert_eq!(state.git_tokens.len(), 1);
}

#[test]
fn what_a_token_may_not_do_is_said_each_time() {
    let site = Site::new(Kind::GitLab, "each-time");
    site.instead(|asked| {
        (asked.path == "/api/v4/personal_access_tokens/self")
            .then(|| Reply::new(200, r#"{"scopes":["read_api"]}"#))
    });
    let (mut h, other, _api) = two_accounts(&site, Kind::Gitea);
    assert!(!sees(&h, "not publish to them"), "{}", all(&h));
    let ours = usize::from(format!("http://{}", other.address) < site.origin());
    for n in [ours, 1 - ours, ours] {
        click(&mut h, "Accounts…");
        of_account(&mut h, n, "See its projects");
        assert_eq!(rows(&h).len(), 4, "{}", all(&h));
        assert_eq!(sees(&h, "not publish to them"), n == ours, "{}", all(&h));
    }
}

#[test]
fn a_token_given_to_publish_reads_the_list_again() {
    if !can_serve() {
        return;
    }
    let kind = Kind::GitLab;
    let site = Site::new(kind, "newer");
    let newer = format!("newer-{}", made_up_token());
    site.server.accepts(git_user(kind), &newer);
    let given = newer.clone();
    site.instead(move |asked| {
        // The same account, with either token.
        let head = asked.head.replace(&given, &secret());
        let as_first = Asked::from_head(&head)?;
        let has = asked.header("authorization")?.ends_with(&given);
        has.then(|| working(kind, &as_first, &MINE, 50))
    });
    let mut h = site.connected();
    choose(&mut h, "nora/app");
    click(&mut h, "Open nora/app, branch main");
    site.bench.known_to_git();
    site.bench.change(&mut h, "// Nora\n");
    settle(&mut h);
    sending(&mut h, &site.server, &newer);
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run_steps(4);
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
    site.server.set(crate::online::host::Mood::Good);
    settle(&mut h);
    assert_eq!(site.vault.holds(), std::slice::from_ref(&newer));
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
    let last = site.asked().pop().unwrap();
    assert!(last.header("authorization").unwrap().ends_with(&newer));
}

#[test]
fn a_list_that_was_not_read_still_says_why_while_one_types() {
    let site = Site::new(Kind::Gitea, "typing");
    drop(site.connected());
    site.instead(|_| Some(Reply::new(500, "")));
    let mut h = site.bench.window();
    open(&mut h);
    assert!(sees(&h, "answers with an error (500)"), "{}", all(&h));
    write(&mut h, "Search my projects", "cats");
    assert!(sees(&h, "answers with an error (500)"), "{}", all(&h));
    site.as_before();
    click(&mut h, "Try again");
    assert_eq!(rows(&h), ["nora/cats"], "{}", all(&h));
}

#[test]
fn what_went_wrong_is_not_said_the_next_time() {
    let site = Site::new(Kind::GitLab, "next-time");
    let mut h = site.connected();
    site.instead(|_| Some(Reply::new(500, "")));
    click(&mut h, "Read the list again");
    assert!(sees(&h, "answers with an error (500)"), "{}", all(&h));
    key(&mut h, egui::Key::Escape);
    open(&mut h);
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
    assert!(!sees(&h, "answers with an error"), "{}", all(&h));
}

#[test]
fn a_project_whose_files_are_closed_is_not_said_to_be_empty() {
    if !can_serve() {
        return;
    }
    let site = Site::new(Kind::GitLab, "closed-files");
    site.instead(|asked| {
        (asked.path == list(Kind::GitLab)).then(|| {
            // Whose code one may not read, then a new one.
            let body = r#"[
                {"path_with_namespace":"nora/tickets","visibility":"private","empty_repo":false},
                {"path_with_namespace":"nora/blank","visibility":"public",
                 "default_branch":"main","empty_repo":true}]"#;
            Reply::new(200, body)
        })
    });
    let mut h = site.connected_with("nora/tickets");
    assert_eq!(
        rows(&h),
        [
            "nora/tickets, Private, No access to the files",
            "nora/blank, Empty"
        ]
    );
    choose(&mut h, "nora/tickets");
    assert!(sees(&h, "may not read its files"), "{}", all(&h));
    assert!(!sees(&h, "This project is empty"), "{}", all(&h));
    choose(&mut h, "nora/blank");
    assert!(sees(&h, "This project is empty"), "{}", all(&h));
}

#[test]
fn only_a_token_for_chosen_projects_is_said_to_hide_the_others() {
    let site = Site::new(Kind::GitHub, "classic");
    let missing = "Is a project missing?";
    let h = site.connected();
    assert!(sees(&h, missing), "{}", all(&h));
    drop(h);
    // The other sort says its rights, and sees them all.
    site.instead(|asked| {
        (asked.path == "/api/v3/user" && signed(Kind::GitHub, asked)).then(|| {
            Reply::new(200, fake::account_body(Kind::GitHub)).with("X-OAuth-Scopes", "repo")
        })
    });
    let mut h = site.bench.window();
    open(&mut h);
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
    assert!(!sees(&h, missing), "{}", all(&h));
}

// Azure DevOps Server, on this computer: the person says what it is.

/// What is in the field of this name.
fn typed(h: &Window, label: &str) -> Option<String> {
    h.query_all(by().role(egui::Role::TextInput))
        .find(|n| n.accesskit_node().label().as_deref() == Some(label))
        .and_then(|n| n.accesskit_node().value())
}

#[test]
fn a_page_of_a_collection_leads_to_its_projects() {
    if !can_serve() {
        return;
    }
    const COLLECTION: &str = "/tfs/Nora%20Petit";
    const TEAM: [Entry; 3] = [
        Entry::new("Équipe web/mon app"),
        Entry::new("R&D (v2)/été 100%"),
        Entry::new("atelier/cartes"),
    ];
    let site = Site::new(Kind::Azure, "collection");
    let git = "tfs/Nora Petit/Équipe web/_git/mon app";
    let bare = site.bench.host.also_at(git);
    site.instead(|asked| {
        let mut asked = asked.clone();
        asked.path = asked.path.strip_prefix(COLLECTION)?.to_owned();
        Some(working(Kind::Azure, &asked, &TEAM, 50))
    });
    let at = format!("{}{COLLECTION}", site.origin());
    let page = format!("{at}/%C3%89quipe%20web/_git/mon%20app?version=GBmain");
    let mut h = site.bench.window();
    to_token(&mut h, &page);
    // The page says what the server is, that would not tell it.
    assert!(site.server.seen().is_empty(), "nothing was asked");
    assert_eq!(typed(&h, "Address of the collection"), Some(at.clone()));
    click(&mut h, "Continue");
    assert!(sees(&h, &format!("{at}/_usersSettings/tokens")));
    write(&mut h, "Token", &secret());
    click(&mut h, "Connect");
    assert_eq!(
        rows(&h),
        ["atelier/cartes", "Équipe web/mon app", "R&D (v2)/été 100%"],
        "{}",
        all(&h)
    );
    // The account and its list: two questions, and no more.
    assert_eq!(site.asked().len(), 2);
    // The names are found without their accents too.
    write(&mut h, "Search my projects", "equipe");
    assert_eq!(rows(&h), ["Équipe web/mon app"], "{}", all(&h));
    choose(&mut h, "Équipe web/mon app");
    // The folder of the collection is a part of its place on the server.
    let whole = "tfs/Nora Petit/Équipe web/mon app, branch";
    click(&mut h, &format!("Open {whole} main"));
    assert!(h.state().is_online(), "{}", message(&h));
    site.bench.known_to_git();
    site.bench.change(&mut h, "// Nora\n");
    settle(&mut h);
    publish(&mut h);
    write(&mut h, "What did you change?", "Say who wrote it");
    click(&mut h, "Check before publishing");
    click(&mut h, &format!("{whole} say-who-wrote-it"));
    assert!(sees(&h, "Published on the branch"), "{}", all(&h));
    let home = &site.bench.host.home.0;
    let sent = told(home, &bare, &["show", "say-who-wrote-it:src/lib.rs"]);
    assert!(sent.contains("// Nora"), "{sent}");
    let account = &h.state().remembered().git_accounts[&at.to_lowercase()];
    assert_eq!(account.web, at);
    nowhere(&site);
}

#[test]
fn the_address_asked_for_is_the_one_of_the_software() {
    let site = Site::new(Kind::GitLab, "follows");
    site.instead(|_| Some(Reply::new(404, "<html>Nothing</html>")));
    let mut h = site.bench.window();
    let page = site.server.url("tfs/Nora");
    to_token(&mut h, &page);
    let of_a_server = || Some(site.origin());
    assert_eq!(typed(&h, "Address of the server"), of_a_server());
    let say = |h: &mut Window, software: &str| {
        h.get_by_label(software).click();
        h.run();
    };
    say(&mut h, "Azure DevOps Server");
    assert_eq!(typed(&h, "Address of the server"), None);
    assert_eq!(typed(&h, "Address of the collection"), Some(page));
    say(&mut h, "GitLab");
    assert_eq!(typed(&h, "Address of the server"), of_a_server());
    // What the person wrote stays.
    enter(&mut h, "Address of the server", "/git");
    say(&mut h, "Azure DevOps Server");
    let written = Some(site.server.url("git"));
    assert_eq!(typed(&h, "Address of the collection"), written);
}

#[test]
fn an_address_without_an_organization_or_a_collection_is_told() {
    let site = Site::new(Kind::Azure, "no-collection");
    site.instead(|asked| {
        let azure = asked.path.starts_with("/_apis");
        azure.then(|| Reply::new(404, "<html>Not found</html>"))
    });
    let mut h = site.bench.window();
    site.connect(&mut h, &secret());
    let says = format!(
        "There is no organization or collection at this address: {}",
        site.name()
    );
    assert!(sees(&h, &says), "{}", all(&h));
    assert!(site.vault.orders().is_empty());
    // A page to sign in, that says nothing: all that it may be is told.
    site.instead(|asked| {
        let azure = asked.path.starts_with("/_apis");
        azure.then(|| Reply::new(203, "<html>Sign in</html>"))
    });
    write(&mut h, "Token", &secret());
    click(&mut h, "Connect");
    let says = "was made for another organization, or lacks this right: Code: Read & write";
    assert!(sees(&h, says), "{}", all(&h));
    assert!(site.vault.orders().is_empty());
    nowhere(&site);
}

#[test]
fn the_long_list_of_azure_is_asked_for_once() {
    let entry = |n: usize| {
        let path: &'static str = format!("web/app-{n:03}").leak();
        Entry::new(path)
    };
    let site = Site::new(Kind::Azure, "long-list");
    site.api.lock().unwrap().entries = (0..120).map(entry).collect();
    let mut h = site.connected_with("web/app-000");
    assert_eq!((site.asked().len(), site.lists()), (2, 1));
    // The server has another since: the list begun goes on as it was.
    site.api.lock().unwrap().entries.insert(0, entry(999));
    // To the last row, that shows more of them while there are.
    let further = |h: &mut Window| {
        for _ in 0..40 {
            key(h, egui::Key::PageDown);
        }
        let more = sees(h, "Show more");
        if more {
            key(h, egui::Key::Enter);
        }
        more
    };
    assert!(further(&mut h), "{}", all(&h));
    assert!(further(&mut h), "{}", all(&h));
    assert!(!further(&mut h), "{}", all(&h));
    assert_eq!(rows(&h).last().unwrap(), "web/app-119", "{}", all(&h));
    assert_eq!(site.lists(), 1);
    // One that is not in the first page is found.
    click(&mut h, "Read the list again");
    assert_eq!(site.lists(), 2);
    write(&mut h, "Search my projects", "web app-11");
    assert_eq!(rows(&h)[0], "web/app-110", "{}", all(&h));
    write(&mut h, "Search my projects", "9");
    assert_eq!(rows(&h), ["web/app-119"], "{}", all(&h));
    assert!(sees(&h, "in alphabetical order"), "{}", all(&h));
    write(&mut h, "Search my projects", "9");
    assert!(rows(&h).is_empty(), "{}", all(&h));
    assert!(!sees(&h, "in alphabetical order"), "{}", all(&h));
    assert_eq!(site.lists(), 2, "the server is not searched");
}

#[test]
fn a_repository_closed_to_everyone_is_not_said_to_lack_a_right() {
    if !can_serve() {
        return;
    }
    let site = Site::new(Kind::Azure, "disabled");
    site.instead(|asked| {
        (asked.path == list(Kind::Azure)).then(|| {
            let body = r#"{"count": 1, "value": [{"name": "old", "isDisabled": true,
                "project": {"name": "nora", "visibility": "private"}}]}"#;
            Reply::new(200, body)
        })
    });
    let mut h = site.connected_with("nora/old");
    assert_eq!(rows(&h), ["nora/old, Private, Closed for now"]);
    choose(&mut h, "nora/old");
    assert!(sees(&h, "nobody can open it for now"), "{}", all(&h));
    // No one is sent to ask for an access that would change nothing.
    assert!(!sees(&h, "may not read its files"), "{}", all(&h));
    assert!(!sees(&h, "Ask the person"), "{}", all(&h));
}

/// A server that has these collections, each with a token of its own, and that
/// answers under each of their projects with its repositories alone.
fn with_collections(site: &Site, collections: &'static [(&'static str, &str, &'static [Entry])]) {
    let tokens: Vec<_> = collections
        .iter()
        .map(|(_, token, _)| token.to_string())
        .collect();
    site.instead(move |asked| {
        let (place, _) = asked.path.split_once("/_apis")?;
        let mut there = asked.clone();
        there.path = asked.path[place.len()..].to_owned();
        for ((at, _, entries), token) in collections.iter().zip(&tokens) {
            let Some(project) = place.strip_prefix(at) else {
                continue;
            };
            let given = asked.header("authorization").unwrap_or_default();
            if !given.ends_with(&fake::form(Kind::Azure, token)) {
                return Some(Reply::new(401, ""));
            }
            // What the fake server knows is the token of the others.
            let ours = fake::form(Kind::Azure, token);
            there.head = asked.head.replace(&ours, &fake::sent(Kind::Azure));
            let project = project.trim_start_matches('/');
            let of = |e: &&Entry| project.is_empty() || e.path.split('/').next() == Some(project);
            let its: Vec<Entry> = entries.iter().filter(of).copied().collect();
            return Some(working(Kind::Azure, &there, &its, 50));
        }
        Some(Reply::new(404, "<html>Not found</html>"))
    });
}

/// Connects the collection at this address of a server, with this token.
fn to_collection(h: &mut Window, typed: &str) {
    write(h, "Address of the site", typed);
    click(h, "Continue");
    if h.query_by_label("Azure DevOps Server").is_some() {
        h.get_by_label("Azure DevOps Server").click();
        h.run();
        click(h, "Continue");
    }
}

#[test]
fn two_collections_of_a_server_are_connected_together() {
    if !can_serve() {
        return;
    }
    const SALES: &str = "made-up-token-of-sales";
    const WORKSHOP: &str = "made-up-token-of-the-workshop";
    const COLLECTIONS: &[(&str, &str, &[Entry])] = &[
        (
            "/tfs/Sales",
            SALES,
            &[Entry::new("Web/prices"), Entry::new("Web/shop")],
        ),
        (
            "/tfs/Workshop",
            WORKSHOP,
            &[Entry::new("Cut/plans"), Entry::new("Web/tools")],
        ),
    ];
    let site = Site::new(Kind::Azure, "two-collections");
    let bare = site.bench.host.also_at("tfs/Sales/Web/_git/shop");
    assert!(bare.is_dir());
    site.server.accepts("git", SALES);
    with_collections(&site, COLLECTIONS);
    let at = |name: &str| format!("{}/tfs/{name}", site.origin());
    let mut h = site.bench.window();
    open(&mut h);
    click(&mut h, "Choose from my projects");
    to_collection(&mut h, &at("Sales"));
    write(&mut h, "Token", SALES);
    click(&mut h, "Connect");
    assert_eq!(rows(&h), ["Web/prices", "Web/shop"], "{}", all(&h));

    // Nothing is said, nor sent, of the token of the first to the second.
    click(&mut h, "Accounts…");
    click(&mut h, "Connect another site…");
    let before = site.asked().len();
    to_collection(&mut h, &at("Workshop"));
    assert!(!sees(&h, "VYRON already has a token"), "{}", all(&h));
    assert!(!sees(&h, "will replace"), "{}", all(&h));
    assert!(sees(&h, "Create the token"), "{}", all(&h));
    assert_eq!(site.asked().len(), before);
    write(&mut h, "Token", WORKSHOP);
    click(&mut h, "Connect");
    assert_eq!(rows(&h), ["Cut/plans", "Web/tools"], "{}", all(&h));

    // Both are kept, each with its own.
    let state = h.state().remembered();
    let keys: Vec<_> = state.git_accounts.keys().cloned().collect();
    assert_eq!(keys, [at("sales"), at("workshop")]);
    assert_eq!(state.git_tokens.keys().cloned().collect::<Vec<_>>(), keys);
    assert_eq!(site.vault.holds().len(), 2);
    drop(h);

    // Another day too: the first one opens its project with its token.
    let mut h = site.bench.window();
    open(&mut h);
    choose_account(&mut h, &format!("{}/tfs/Sales", site.server.address));
    choose(&mut h, "Web/shop");
    click(&mut h, "Open tfs/Sales/Web/shop, branch main");
    assert!(h.state().is_online(), "{}", message(&h));
    // Known again when it is typed, whatever its capitals.
    open(&mut h);
    click(&mut h, "Accounts…");
    click(&mut h, "Connect another site…");
    to_collection(&mut h, &format!("{}/_git/prices", at("SALES")));
    assert!(sees(&h, "VYRON already has a token for"), "{}", all(&h));
}

#[test]
fn the_page_of_a_project_leads_to_its_whole_collection() {
    if !can_serve() {
        return;
    }
    const TOKEN: &str = "made-up-token-of-nora";
    const COLLECTIONS: &[(&str, &str, &[Entry])] = &[(
        "/tfs/Nora",
        TOKEN,
        &[
            Entry::new("Maps/tiles"),
            Entry::new("Web/app"),
            Entry::new("Web/site"),
        ],
    )];
    let site = Site::new(Kind::Azure, "project-page");
    site.bench.host.also_at("tfs/Nora/Web/_git/app");
    site.server.accepts("git", TOKEN);
    with_collections(&site, COLLECTIONS);
    let mut h = site.bench.window();
    open(&mut h);
    click(&mut h, "Choose from my projects");
    // The home of the project, that nothing tells from a collection.
    let page = format!("{}/tfs/Nora/Web", site.origin());
    to_collection(&mut h, &page);
    write(&mut h, "Token", TOKEN);
    click(&mut h, "Connect");
    assert_eq!(
        rows(&h),
        ["Maps/tiles", "Web/app", "Web/site"],
        "{}",
        all(&h)
    );
    let state = h.state().remembered();
    let accounts: Vec<_> = state.git_accounts.values().map(|a| a.web.clone()).collect();
    assert_eq!(accounts, [format!("{}/tfs/Nora", site.origin())]);
    choose(&mut h, "Web/app");
    click(&mut h, "Open tfs/Nora/Web/app, branch main");
    assert!(h.state().is_online(), "{}", message(&h));
    // Once the collection is known, its token serves for such a page.
    open(&mut h);
    click(&mut h, "Accounts…");
    click(&mut h, "Connect another site…");
    let before = site.asked().len();
    to_collection(&mut h, &page);
    let says = format!(
        "VYRON already has a token for {}/tfs/Nora.",
        site.server.address
    );
    assert!(sees(&h, &says), "{}", all(&h));
    assert_eq!(site.asked().len(), before);
    // Forgotten, what the server is stays known by the project opened.
    click(&mut h, "Accounts…");
    click(&mut h, "Forget this account");
    click(&mut h, "Forget this account");
    assert!(h.state().remembered().git_accounts.is_empty());
    click(&mut h, "Connect another site…");
    let other = format!("{}/tfs/Other", site.origin());
    write(&mut h, "Address of the site", &other);
    click(&mut h, "Continue");
    assert_eq!(typed(&h, "Address of the collection"), Some(other));
}

#[test]
fn a_page_with_the_signs_of_a_browser_leads_to_its_collection() {
    let bench = Bench::new("azure-signs");
    let mut h = bench.window();
    let server = "https://azure.example.com/tfs/Nora";
    for page in [
        "Équipe%20(v2)/_git/app",
        "R&D/_git/app+tools",
        "L'atelier/_git/app",
    ] {
        to_token(&mut h, &format!("{server}/{page}"));
        assert!(
            !sees(&h, "not the address of a site"),
            "{page}: {}",
            all(&h)
        );
        let field = typed(&h, "Address of the collection");
        assert_eq!(field.as_deref(), Some(server), "{page}");
        key(&mut h, egui::Key::Escape);
    }
    // One typed with its space.
    to_token(&mut h, &format!("{server}/Web/_git/app"));
    write_over(
        &mut h,
        "Address of the collection",
        "https://azure.example.com/tfs/Équipe web",
    );
    click(&mut h, "Continue");
    assert!(sees(&h, "Create the token"), "{}", all(&h));
    let page = "https://azure.example.com/tfs/%C3%89quipe%20web/_usersSettings/tokens";
    assert!(sees(&h, page), "{}", all(&h));
}

#[test]
fn a_token_given_for_a_project_of_a_server_lists_its_collection() {
    if !can_serve() {
        return;
    }
    const TOKEN: &str = "made-up-token-of-a-project";
    const COLLECTIONS: &[(&str, &str, &[Entry])] = &[(
        "/tfs/nora",
        TOKEN,
        &[Entry::new("Web/app"), Entry::new("Maps/tiles")],
    )];
    let site = Site::new(Kind::Azure, "project-token");
    site.bench.host.also_at("tfs/nora/Web/_git/app");
    site.server.accepts("git", TOKEN);
    with_collections(&site, COLLECTIONS);
    let mut h = site.bench.window();
    open(&mut h);
    let project = site.server.url("tfs/nora/Web/_git/app");
    write(&mut h, "Address of the project", &project);
    h.get_by_label("An access token").click();
    h.run();
    write(&mut h, "Token", TOKEN);
    click(&mut h, "See the branches");
    click(&mut h, "Change something");
    // It is not known to another collection of the same server.
    address(&mut h, &site.server.url("tfs/other/Web/_git/app"));
    assert!(!sees(&h, "is in the keychain"), "{}", all(&h));
    click(&mut h, "Choose from my projects");
    click(&mut h, "Accounts…");
    assert!(sees(&h, "Token given for a project"), "{}", all(&h));
    // The key says what the server is: nobody is asked.
    click(&mut h, "See its projects");
    assert_eq!(rows(&h), ["Maps/tiles", "Web/app"], "{}", all(&h));
}

// Azure DevOps: all its organizations are on one site, and a token is for one.
// These addresses are only written in the window: nothing is asked of them.

/// A project of this organization of Azure DevOps.
fn of_azure(organization: &str) -> String {
    format!("https://dev.azure.com/{organization}/Web/_git/app")
}

/// A window whose keychain has a token under each of these keys.
fn with_keys(name: &str, keys: &[&str]) -> (Bench, Arc<Watched>, Window) {
    let (bench, vault) = Bench::watched(name);
    let mut state = State::default();
    for key in keys {
        let token = made_up_token();
        vyron_settings::Vault::set(&*vault, &git_id(key), Some(&token)).unwrap();
        state.git_tokens.insert((*key).to_owned(), String::new());
    }
    state.save(&bench.paths().state).unwrap();
    let mut h = bench.window();
    open(&mut h);
    (bench, vault, h)
}

/// Writes this address in place of the one there.
fn address(h: &mut Window, typed: &str) {
    write_over(h, "Address of the project", typed);
}

/// Writes this in a field, in place of what is there.
fn write_over(h: &mut Window, field: &str, typed: &str) {
    h.get(by().role(egui::Role::TextInput).label(field)).focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run();
    write(h, field, typed);
}

/// Whether the window says that the keychain has the token of this place.
fn is_kept(h: &Window, place: &str) -> bool {
    sees(h, &format!("The token of {place} is in the keychain"))
}

/// What is in the field of the token: its length, that alone is read there.
fn token_typed(h: &Window) -> usize {
    let field = h.get(by().role(egui::Role::PasswordInput));
    let value = field.accesskit_node().value().unwrap_or_default();
    value.chars().count()
}

#[test]
fn azure_is_one_click_away_and_asks_for_the_organization() {
    let bench = Bench::new("azure");
    let mut h = bench.window();
    open(&mut h);
    click(&mut h, "Choose from my projects");
    click(&mut h, "dev.azure.com");
    assert!(sees(&h, "Add the name of your organization"), "{}", all(&h));
    let field = "Address of the site";
    let site = "https://dev.azure.com/";
    assert_eq!(typed(&h, field).as_deref(), Some(site));
    // The rest is typed after it, without a click.
    h.event(egui::Event::Text("nora".to_owned()));
    h.run_steps(2);
    let whole = format!("{site}nora");
    assert_eq!(typed(&h, field).as_deref(), Some(whole.as_str()));
    assert!(!sees(&h, "Add the name of your organization"));
    key(&mut h, egui::Key::Enter);
    assert!(sees(&h, "Create the token"), "{}", all(&h));
    assert!(sees(&h, "Connect an account of dev.azure.com/nora"));
    assert!(sees(&h, &format!("{whole}/_usersSettings/tokens")));
    assert!(sees(&h, "Code: Read & write"), "{}", all(&h));
    assert!(sees(&h, "Choose this organization only"), "{}", all(&h));
    assert!(sees(&h, "Not tried"), "{}", all(&h));
}

#[test]
fn the_token_of_an_organization_is_not_known_to_another() {
    let nora = "https://dev.azure.com/nora";
    let (_bench, vault, mut h) = with_keys("azure-known", &[nora]);
    for same in [
        of_azure("nora"),
        of_azure("Nora"),
        "https://nora.visualstudio.com/Web/_git/app".to_owned(),
    ] {
        address(&mut h, &same);
        assert!(is_kept(&h, "dev.azure.com/nora"), "{same}: {}", all(&h));
    }
    for other in [
        of_azure("other"),
        "https://other.visualstudio.com/Web/_git/app".to_owned(),
        "https://dev.azure.com:8443/nora/Web/_git/app".to_owned(),
    ] {
        address(&mut h, &other);
        assert!(!sees(&h, "is in the keychain"), "{other}: {}", all(&h));
        // Asked for, as for any site VYRON has no token of.
        h.get_by_label("An access token").click();
        h.run();
        assert!(!sees(&h, "is in the keychain"), "{other}: {}", all(&h));
        assert_eq!(token_typed(&h), 0);
        assert!(is_disabled(&h, "See the branches"));
    }
    assert_eq!(vault.times("read"), 0);
}

#[test]
fn a_token_typed_for_an_organization_leaves_with_its_address() {
    let (_bench, vault, mut h) = with_keys("azure-typed", &[]);
    let token = made_up_token();
    address(&mut h, &of_azure("nora"));
    h.get_by_label("An access token").click();
    h.run();
    write(&mut h, "Token", &token);
    assert_eq!(token_typed(&h), token.chars().count());
    // The same organization, by its other address.
    address(&mut h, "https://nora.visualstudio.com/Site/_git/app");
    assert_eq!(token_typed(&h), token.chars().count());
    address(&mut h, &of_azure("other"));
    h.get_by_label("An access token").click();
    h.run();
    assert_eq!(token_typed(&h), 0);
    // Nor does it come back.
    address(&mut h, &of_azure("nora"));
    h.get_by_label("An access token").click();
    h.run();
    assert_eq!(token_typed(&h), 0);
    assert!(vault.holds().is_empty() && vault.orders().is_empty());
}

#[test]
fn forgetting_an_organization_keeps_the_other() {
    let (nora, other) = ("https://dev.azure.com/nora", "https://dev.azure.com/other");
    let (_bench, vault, mut h) = with_keys("azure-forget", &[nora, other]);
    address(&mut h, &of_azure("nora"));
    click(&mut h, "Forget it");
    assert!(!is_kept(&h, "dev.azure.com/nora"), "{}", all(&h));
    assert_eq!(vault.holds().len(), 1);
    let state = h.state().remembered();
    assert_eq!(state.git_tokens.keys().collect::<Vec<_>>(), [other]);
    address(&mut h, &of_azure("other"));
    assert!(is_kept(&h, "dev.azure.com/other"), "{}", all(&h));
}

#[test]
fn a_token_kept_for_the_whole_site_is_shown_and_never_used() {
    // As VYRON kept them before it told the organizations apart.
    let before = ["https://dev.azure.com", "https://nora.visualstudio.com"];
    let (_bench, vault, mut h) = with_keys("azure-before", &before);
    for typed in [
        of_azure("nora"),
        "https://nora.visualstudio.com/Web/_git/app".to_owned(),
    ] {
        address(&mut h, &typed);
        h.get_by_label("An access token").click();
        h.run();
        assert!(!sees(&h, "is in the keychain"), "{typed}: {}", all(&h));
        assert_eq!(token_typed(&h), 0);
    }
    assert_eq!(vault.times("read"), 0);
    // Not erased either: the person sees them, and forgets them.
    click(&mut h, "Accounts…");
    assert!(sees(&h, "dev.azure.com"), "{}", all(&h));
    assert!(sees(&h, "nora.visualstudio.com"), "{}", all(&h));
    assert!(!sees(&h, "See its projects"), "{}", all(&h));
    assert_eq!(h.query_all_by_label("Forget this account").count(), 2);
    of_account(&mut h, 0, "Forget this account");
    of_account(&mut h, 0, "Forget this account");
    let state = h.state().remembered();
    assert_eq!(state.git_tokens.keys().collect::<Vec<_>>(), [before[1]]);
    assert_eq!(vault.holds().len(), 1);
}

#[test]
fn a_token_kept_before_for_another_host_is_still_the_one_used() {
    let hosts = [
        ("https://github.com", "https://github.com/nora/app"),
        ("https://gitlab.com", "https://gitlab.com/nora/app"),
        ("https://codeberg.org", "https://codeberg.org/nora/app"),
        ("https://bitbucket.org", "https://bitbucket.org/nora/app"),
        (
            "https://git.example.com:3000",
            "https://git.example.com:3000/nora/app",
        ),
    ];
    let keys = hosts.map(|(key, _)| key);
    let (_bench, vault, mut h) = with_keys("same-keys", &keys);
    for (key, typed) in hosts {
        address(&mut h, typed);
        let place = key.trim_start_matches("https://");
        assert!(is_kept(&h, place), "{typed}: {}", all(&h));
    }
    assert_eq!(vault.holds().len(), keys.len());
    assert_eq!(h.state().remembered().git_tokens.len(), keys.len());
}

// Bitbucket Data Center: the server a company has, often in a folder.

/// The answer of the list of such a server, with these projects.
fn listed(projects: &serde_json::Value) -> Reply {
    let body = serde_json::json!({
        "values": projects, "isLastPage": true, "start": 0, "limit": 100,
    });
    Reply::new(200, body.to_string())
}

/// The choice of a software, when it is there: whether it is made.
fn is_chosen(h: &Window, software: &str) -> Option<bool> {
    let node = h.query_by_label(software)?;
    let toggled = node.accesskit_node().toggled()?;
    Some(toggled == egui::accesskit::Toggled::True)
}

#[test]
fn a_server_of_bitbucket_says_what_was_not_tried_and_where_its_tokens_are() {
    let site = Site::new(Kind::BitbucketServer, "notice");
    let mut h = site.bench.window();
    to_token(&mut h, &site.web());
    assert!(sees(&h, "Bitbucket Data Center"), "{}", all(&h));
    let untried = "real Bitbucket Data Center server";
    assert!(sees(&h, "Not tried") && sees(&h, untried), "{}", all(&h));
    assert!(sees(&h, "open “HTTP access tokens”"), "{}", all(&h));
    assert!(sees(&h, &format!("{}/account", site.web())), "{}", all(&h));
    for right in vyron_forge::boxes(Kind::BitbucketServer, vyron_forge::Purpose::Publish) {
        assert!(sees(&h, right), "{right}");
    }
}

#[test]
fn a_personal_project_of_a_server_is_opened_and_published() {
    if !can_serve() {
        return;
    }
    let site = Site::new(Kind::BitbucketServer, "personal");
    let bare = site.bench.host.also_at("bitbucket/scm/~nora/notes.git");
    site.instead(|asked| {
        (asked.path == list(Kind::BitbucketServer)).then(|| {
            listed(&serde_json::json!([{
                "slug": "notes", "name": "Notes", "state": "AVAILABLE", "public": false,
                "archived": false,
                "project": {"key": "~NORA", "name": "Nora Petit", "type": "PERSONAL",
                    "owner": {"slug": "nora", "name": "nora"}},
            }]))
        })
    });
    let mut h = site.connected_with("~nora/notes");
    choose(&mut h, "~nora/notes");
    let place = "bitbucket/~nora/notes, branch";
    click(&mut h, &format!("Open {place} main"));
    assert!(h.state().is_online(), "{}", message(&h));
    site.bench.known_to_git();
    site.bench.change(&mut h, "// Nora\n");
    settle(&mut h);
    publish(&mut h);
    write(&mut h, "What did you change?", "Say who wrote it");
    click(&mut h, "Check before publishing");
    click(&mut h, &format!("{place} say-who-wrote-it"));
    assert!(sees(&h, "Published on the branch"), "{}", all(&h));
    let home = &site.bench.host.home.0;
    let sent = told(home, &bare, &["show", "say-who-wrote-it:src/lib.rs"]);
    assert!(sent.contains("// Nora"), "{sent}");
    nowhere(&site);
}

#[test]
fn a_page_of_a_server_of_bitbucket_leads_to_its_projects() {
    // Its name, that it tells itself, or the person who chooses it: the page
    // of a project is never taken for the server.
    for page in [
        "projects/NORA/repos/app/browse?at=refs%2Fheads%2Fmain",
        "projects/NORA",
        "users/nora/repos/mes%20notes+(v2)/browse/L'été.md#12",
        "scm/~nora/app.git",
        "dashboard",
    ] {
        let site = Site::new(Kind::BitbucketServer, "page");
        let mut h = site.bench.window();
        to_token(&mut h, &format!("{}/{page}", site.web()));
        assert!(sees(&h, "Create the token"), "{page}: {}", all(&h));
        write(&mut h, "Token", &secret());
        click(&mut h, "Connect");
        assert_eq!(rows(&h).len(), 4, "{page}: {}", all(&h));
        let state = h.state().remembered();
        assert_eq!(state.git_accounts[&site.key()].web, site.web(), "{page}");
        assert_eq!(site.vault.holds(), [secret()]);
    }
}

#[test]
fn a_server_of_bitbucket_that_tells_nothing_is_chosen() {
    let site = Site::new(Kind::BitbucketServer, "silent");
    site.instead(|asked| {
        // It hides what it is from strangers.
        let hidden = asked.path.ends_with("/application-properties");
        hidden.then(|| Reply::new(404, "<html>Nothing</html>"))
    });
    let mut h = site.bench.window();
    to_token(&mut h, &format!("{}/projects/NORA/repos/app", site.web()));
    assert!(sees(&h, "VYRON does not recognise"), "{}", all(&h));
    h.get_by_label("Bitbucket Data Center").click();
    h.run();
    // What comes before the page is the server.
    let server = typed(&h, "Address of the server");
    assert_eq!(server, Some(site.web()));
    click(&mut h, "Continue");
    write(&mut h, "Token", &secret());
    click(&mut h, "Connect");
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
}

#[test]
fn a_known_server_that_tells_nothing_has_its_software_chosen() {
    if !can_serve() {
        return;
    }
    let site = Site::new(Kind::BitbucketServer, "known");
    site.instead(|asked| {
        let hidden = asked.path.ends_with("/application-properties");
        hidden.then(|| Reply::new(404, "<html>Nothing</html>"))
    });
    // A project of it was opened by its address, that says what it is.
    let mut h = site.bench.window();
    open(&mut h);
    write(&mut h, "Address of the project", &site.project());
    h.get_by_label("An access token").click();
    h.run();
    write(&mut h, "Token", &secret());
    click(&mut h, "See the branches");
    click(&mut h, &format!("Open {}, branch main", site.first()));
    assert!(h.state().is_online(), "{}", message(&h));

    // The project says its folder too, that is not in what is typed.
    to_token(&mut h, &site.origin());
    assert!(sees(&h, "VYRON does not recognise"), "{}", all(&h));
    assert_eq!(is_chosen(&h, "Bitbucket Data Center"), Some(true));
    let server = typed(&h, "Address of the server");
    assert_eq!(server, Some(site.web()));

    // Nor is it in what the token is kept under.
    open(&mut h);
    click(&mut h, "Accounts…");
    // To forget it leads to the page where the token is deleted.
    click(&mut h, "Forget this account");
    let page = follow(&mut h, "See my tokens on the site");
    assert_eq!(page, Some(format!("{}/account", site.web())));
    click(&mut h, "Cancel");
    click(&mut h, "See its projects");
    assert_eq!(is_chosen(&h, "Bitbucket Data Center"), Some(true));
    assert_eq!(typed(&h, "Address of the server"), Some(site.web()));
    click(&mut h, "Continue");
    click(&mut h, "Use this token");
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
}

#[test]
fn a_token_given_for_a_project_lists_those_of_its_server() {
    if !can_serve() {
        return;
    }
    // Its server is in a folder, and only there says what it is.
    let site = Site::new(Kind::BitbucketServer, "of-project");
    let mut h = site.bench.window();
    open(&mut h);
    write(&mut h, "Address of the project", &site.project());
    h.get_by_label("An access token").click();
    h.run();
    write(&mut h, "Token", &secret());
    click(&mut h, "See the branches");
    click(&mut h, &format!("Open {}, branch main", site.first()));
    assert!(h.state().is_online(), "{}", message(&h));
    open(&mut h);
    click(&mut h, "Accounts…");
    click(&mut h, "See its projects");
    assert_eq!(rows(&h).len(), 4, "{}", all(&h));
}

#[test]
fn a_page_written_in_place_of_a_server_leads_to_the_server() {
    // The server hides what it is, and its folder was left out: the person
    // pastes what the browser shows.
    for page in ["dashboard", "projects/NORA/repos/app", "users/nora"] {
        let site = Site::new(Kind::BitbucketServer, "pasted");
        site.instead(|asked| {
            let hidden = asked.path.ends_with("/application-properties");
            hidden.then(|| Reply::new(404, "<html>Nothing</html>"))
        });
        let mut h = site.bench.window();
        to_token(&mut h, &site.origin());
        assert!(sees(&h, "VYRON does not recognise"), "{}", all(&h));
        h.get_by_label("Bitbucket Data Center").click();
        h.run();
        let server = "Address of the server";
        assert_eq!(typed(&h, server), Some(site.origin()));
        write_over(&mut h, server, &format!("{}/{page}", site.web()));
        click(&mut h, "Continue");
        assert!(sees(&h, "Create the token"), "{page}: {}", all(&h));
        let address = follow(&mut h, "Open the page of tokens");
        assert_eq!(address, Some(format!("{}/account", site.web())), "{page}");
        write(&mut h, "Token", &secret());
        click(&mut h, "Connect");
        assert_eq!(rows(&h).len(), 4, "{page}: {}", all(&h));
    }
}

#[test]
fn a_public_project_of_a_server_is_listed_too() {
    let site = Site::new(Kind::BitbucketServer, "public");
    site.instead(|asked| {
        (asked.path == list(Kind::BitbucketServer)).then(|| {
            // Asked with a permission, the server leaves out those the
            // account can read only because they are public.
            let shown = match asked.value("permission") {
                None => serde_json::json!([{"slug": "charte", "name": "Charte", "public": true,
                    "state": "AVAILABLE", "archived": false,
                    "project": {"key": "WEB", "name": "Web", "type": "NORMAL"}}]),
                Some(_) => serde_json::json!([]),
            };
            listed(&shown)
        })
    });
    let h = site.connected_with("WEB/charte");
    assert_eq!(rows(&h), ["WEB/charte"]);
}

#[test]
fn what_a_server_of_bitbucket_closes_is_not_said_to_lack_a_right() {
    let site = Site::new(Kind::BitbucketServer, "states");
    site.instead(|asked| {
        (asked.path == list(Kind::BitbucketServer)).then(|| {
            let of = |slug: &str, state: &str, archived: bool| {
                serde_json::json!({"slug": slug, "name": slug, "state": state,
                    "archived": archived, "public": false,
                    "project": {"key": "WEB", "name": "Web", "type": "NORMAL"}})
            };
            listed(&serde_json::json!([
                of("away", "OFFLINE", false),
                of("old", "AVAILABLE", true),
            ]))
        })
    });
    let mut h = site.connected_with("WEB/away");
    assert_eq!(
        rows(&h),
        [
            "WEB/away, Private, Closed for now",
            "WEB/old, Private, Archived"
        ]
    );
    choose(&mut h, "WEB/away");
    assert!(sees(&h, "nobody can open it for now"), "{}", all(&h));
    assert!(!sees(&h, "may not read its files"), "{}", all(&h));
    assert!(!sees(&h, "Ask the person"), "{}", all(&h));
}

#[test]
fn what_a_server_of_bitbucket_refuses_is_told_for_what_it_is() {
    let site = Site::new(Kind::BitbucketServer, "refuses");
    let mut h = site.connected();
    // The person left the company: another token would change nothing.
    site.instead(|_| {
        let error = "com.atlassian.bitbucket.auth.NoAccessAuthenticationException";
        Some(fake::refused_by_server(error, "You are not permitted"))
    });
    click(&mut h, "Read the list again");
    assert!(sees(&h, "ask the person who manages it"), "{}", all(&h));
    assert!(!sees(&h, "does not accept this token"), "{}", all(&h));
    // It is only busy: what was read stays.
    site.instead(|_| Some(Reply::new(429, "").with("Retry-After", "90")));
    click(&mut h, "Read the list again");
    assert!(sees(&h, "asks you to wait"), "{}", all(&h));
    assert_eq!(rows(&h).len(), 4);
    assert_eq!(site.vault.holds(), [secret()]);
}

#[test]
fn two_servers_of_bitbucket_keep_their_tokens_apart() {
    let site = Site::new(Kind::BitbucketServer, "two");
    let mut h = site.connected();
    let (other, api) = server_of(Kind::BitbucketServer, &site.bench.host);
    let theirs = made_up_token();
    let token = theirs.clone();
    api.lock().unwrap().instead = Some(Box::new(move |asked| {
        let given = asked.header("authorization")?;
        assert_eq!(given, format!("Bearer {token}"));
        let body = fake::list_body(Kind::BitbucketServer, &[Entry::new("petit/zoo")]);
        Some(Reply::new(200, body).with("X-AUSERNAME", "petit"))
    }));
    click(&mut h, "Accounts…");
    click(&mut h, "Connect another site");
    write(&mut h, "Address of the site", &other.url("bitbucket"));
    click(&mut h, "Continue");
    // The token of the first one is not offered here.
    assert!(!sees(&h, "Use this token"), "{}", all(&h));
    write(&mut h, "Token", &theirs);
    click(&mut h, "Connect");
    assert_eq!(rows(&h), ["petit/zoo"], "{}", all(&h));
    let signed = |asked: &Asked| signed(Kind::BitbucketServer, asked);
    assert!(site.asked().iter().all(signed));
    assert_eq!(site.vault.holds().len(), 2);
}

/// A project of this computer, whose `origin` is `remote`.
fn project_at(site: &Site, remote: &str) -> std::path::PathBuf {
    // Beside VYRON's own folders: Git is not asked anything inside them.
    let state = site.bench.paths().state;
    let place = state.ancestors().nth(2).unwrap();
    let dir = place.join("shop");
    let (file, text) = match site.kind {
        Kind::GitLab => (".gitlab-ci.yml", "test:\n  script: [make]\n"),
        _ => (
            ".github/workflows/ci.yml",
            "jobs:\n  test:\n    steps: []\n",
        ),
    };
    let file = dir.join(file);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["remote", "add", "origin", remote],
    ] {
        let mut git = std::process::Command::new("git");
        vyron_core::process::no_window(&mut git);
        assert!(git.current_dir(&dir).args(args).status().unwrap().success());
    }
    dir
}

/// The account of a server follows what runs there, whatever its software,
/// and stops with it.
#[test]
fn the_account_follows_the_pipelines_of_its_server_and_no_other() {
    if !can_serve() {
        return;
    }
    for kind in [Kind::GitHub, Kind::GitLab, Kind::Gitea] {
        let site = Site::new(kind, "pipelines");
        let mut h = site.connected();
        site.instead(move |asked| {
            let runs = asked.path.ends_with("/runs") || asked.path.ends_with("/pipelines");
            if !runs && !asked.path.ends_with("/jobs") {
                return None;
            }
            if !signed(kind, asked) {
                return Some(Reply::new(404, "{}"));
            }
            assert!(asked.path.contains("nora/app") || asked.path.contains("nora%2Fapp"));
            let run = r#""id":9,"run_number":42,"iid":42,"status":"success",
                "head_branch":"main","ref":"main","path":"ci.yml@refs/heads/main""#;
            Some(Reply::new(
                200,
                match (runs, kind) {
                    (true, Kind::GitLab) => format!("[{{{run}}}]"),
                    (true, _) => format!(r#"{{"workflow_runs":[{{{run}}}]}}"#),
                    (false, Kind::GitLab) => "[]".to_owned(),
                    (false, _) => r#"{"jobs":[]}"#.to_owned(),
                },
            ))
        });
        // Git may have been given a name and a password with the address.
        let remote = site.server.url("nora/app.git");
        let dir = project_at(&site, &remote.replace("://", "://someone@"));
        close(&mut h);
        h.state_mut().open_folder(dir);
        settle(&mut h);
        // Nothing is asked for a project that is not trusted yet.
        h.state_mut().run(CommandId::ShowPipeline);
        settle(&mut h);
        assert!(h.state().understand.pipeline.follow.server.is_none());
        h.state_mut().understand.pipeline.open = false;
        h.state_mut().run(CommandId::TrustFolder);
        settle(&mut h);
        h.state_mut().run(CommandId::ShowPipeline);
        until(&mut h, "the last run", |h| {
            h.understand.pipeline.run().is_some()
        });
        assert_eq!(h.state().understand.pipeline.run().unwrap().number, 42);
        h.run_steps(3);
        assert!(sees(&h, "passed"), "{kind:?}: {}", all(&h));

        // Another server has nothing of it, on the same computer or not.
        let (other, _) = server_of(kind, &site.bench.host);
        for elsewhere in [
            other.url("nora/app.git"),
            "https://example.com/nora/app".into(),
        ] {
            let server = h.state().server_of(&elsewhere).unwrap();
            assert!(!server.is_signed(), "{elsewhere}");
            assert!((server.token)().unwrap().is_none());
        }

        // Once it is forgotten, nothing it saw stays.
        h.state_mut().understand.pipeline.open = false;
        open(&mut h);
        click(&mut h, "Accounts…");
        click(&mut h, "Forget this account");
        click(&mut h, "Forget this account");
        h.state_mut().run(CommandId::ShowPipeline);
        h.run_steps(3);
        // Only the account told which software it is.
        assert!(
            sees(&h, "VYRON does not know which software runs"),
            "{}",
            all(&h)
        );
        assert!(!sees(&h, "passed"));
        let pipeline = &h.state().understand.pipeline;
        assert!(pipeline.run().is_none() && pipeline.follow.read.is_empty());
        assert!(!pipeline.follow.server.as_ref().unwrap().is_signed());
    }
}

/// The address Git has tells the server and the project, whatever it looks
/// like.
#[test]
fn the_address_of_git_leads_to_the_server() {
    let site = Site::new(Kind::Gitea, "address");
    let h = site.bench.window();
    let at = |remote: &str| {
        let server = h.state().server_of(remote)?;
        Some((server.kind, server.address.web(), server.path))
    };
    let github = Some((
        Some(Kind::GitHub),
        "https://github.com".to_owned(),
        "nora/shop".to_owned(),
    ));
    for remote in [
        "https://github.com/nora/shop.git",
        "https://github.com/nora/shop",
        "git@github.com:nora/shop.git",
        "ssh://git@github.com/nora/shop.git",
    ] {
        assert_eq!(at(remote), github, "{remote}");
    }
    let (kind, web, path) = at("git@gitlab.com:team/web/shop.git").unwrap();
    assert_eq!((kind, &*path), (Some(Kind::GitLab), "team/web/shop"));
    assert_eq!(web, "https://gitlab.com");
    // One nobody told about.
    let (kind, _, path) = at("https://git.example.com/nora/shop.git").unwrap();
    assert_eq!((kind, &*path), (None, "nora/shop"));
    for not_online in ["/srv/git/shop.git", "../shop", "", "file:///srv/shop"] {
        assert_eq!(at(not_online), None, "{not_online}");
    }
}

/// The software can be in a folder of its host, that the path of the project
/// does not have there.
#[test]
fn a_server_in_a_folder_keeps_the_path_of_the_project() {
    let site = Site::new(Kind::Gitea, "in-folder");
    let mut state = State::default();
    let account = GitAccount {
        kind: "gitea".to_owned(),
        web: "https://example.com/git".to_owned(),
        login: "nora".to_owned(),
        ..GitAccount::default()
    };
    state
        .git_accounts
        .insert("https://example.com".to_owned(), account);
    state.save(&site.bench.paths().state).unwrap();
    let h = site.bench.window();
    for remote in [
        "https://example.com/git/nora/shop.git",
        // SSH does not go through it.
        "git@example.com:nora/shop.git",
    ] {
        let server = h.state().server_of(remote).unwrap();
        assert_eq!(server.path, "nora/shop", "{remote}");
        assert_eq!(server.address.web(), "https://example.com/git");
        assert_eq!(server.kind, Some(Kind::Gitea));
    }
}
