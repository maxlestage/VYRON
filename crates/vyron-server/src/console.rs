//! The console: what a team shares, in a browser, a phone's included. The
//! server makes whole pages; nothing runs in them, so that nothing of someone
//! else can run in them either.
//!
//! A person comes in with a code that VYRON gives them on one of their
//! computers: the page lives with that computer, and ends when it is taken
//! out. The rights are those of [`Store`](crate::store::Store), and no others.

mod jobs;
mod notes;
mod words;
mod work;

use crate::http::{No, Server, id, knocks};
use crate::store::{Caller, Store};
use axum::Router;
use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use notes::Doing;
use std::collections::HashMap;
use std::fmt::Write;
use vyron_collaboration::proof::print;
use vyron_collaboration::wire::*;
use vyron_platform_core::{ArtifactId, PersonId, TeamId, WorkspaceId};
use words::Words;
pub(crate) use words::of as words;

/// The name of the cookie that holds the session.
const COOKIE: &str = "vyron_console";
const STYLE: &str = include_str!("console/style.css");
/// The pictures of the console on the first screen of a phone, by their name.
const PICTURES: [(&str, &[u8]); 3] = [
    (
        "180.png",
        include_bytes!("../../../site/public/img/apple-touch-icon.png"),
    ),
    (
        "192.png",
        include_bytes!("../../../site/public/img/icon-192.png"),
    ),
    (
        "512.png",
        include_bytes!("../../../site/public/img/icon-maskable-512.png"),
    ),
];
/// Nothing runs, nothing is loaded from elsewhere, and no other page holds
/// this one.
const POLICY: &str = "default-src 'none'; style-src 'self'; img-src 'self'; manifest-src 'self'; \
                      form-action 'self'; \
                      base-uri 'none'; frame-ancestors 'none'";

/// Its paths.
pub(crate) fn router(server: &Server) -> Router<Server> {
    let door = Router::new()
        .route("/console/enter", post(enter))
        .layer(middleware::from_fn_with_state(server.clone(), knocks));
    Router::new()
        .route("/console", get(home))
        .route("/console/style.css", get(style))
        .route("/console/app.webmanifest", get(application))
        .route("/console/pictures/{name}", get(picture))
        .route("/console/leave", post(leave))
        .route("/console/work", get(work::show))
        .route(
            "/console/notices",
            get(work::notices).post(work::set_notice),
        )
        .route("/console/work/{window}/{work}", post(work::answer))
        .route("/console/work/{window}/{work}/{number}", get(work::change))
        .route("/console/teams/{team}", get(team).post(invite))
        .route(
            "/console/teams/{team}/people/{person}",
            get(ask_out).post(change),
        )
        .route("/console/projects/{workspace}", get(project).post(write))
        .route(
            "/console/projects/{workspace}/jobs/{job}",
            get(jobs::show).post(jobs::change),
        )
        .route(
            "/console/projects/{workspace}/files/{artifact}/{number}",
            get(file),
        )
        .merge(door)
        .layer(middleware::map_response(closed))
}

/// What keeps a page to itself.
async fn closed(mut response: Response) -> Response {
    let headers = response.headers_mut();
    let policy = HeaderValue::from_static(POLICY);
    headers.insert(header::CONTENT_SECURITY_POLICY, policy);
    let nowhere = HeaderValue::from_static("no-referrer");
    headers.insert(header::REFERRER_POLICY, nowhere);
    response
}

async fn style() -> Response {
    let css = HeaderValue::from_static("text/css; charset=utf-8");
    ([(header::CONTENT_TYPE, css)], STYLE).into_response()
}

/// What a phone reads to put the console on its first screen, as an
/// application: with the name of the server, in a window of its own.
async fn application(State(server): State<Server>) -> Response {
    let picture = |name: &str, size: &str, purpose: &str| {
        serde_json::json!({
            "src": format!("/console/pictures/{name}"),
            "sizes": size,
            "type": "image/png",
            "purpose": purpose,
        })
    };
    let said = serde_json::json!({
        "name": format!("VYRON · {}", server.store.hello().name),
        "short_name": "VYRON",
        "start_url": "/console",
        "scope": "/console",
        "display": "standalone",
        "background_color": "#0f1117",
        "theme_color": "#0f1117",
        "icons": [
            picture("192.png", "192x192", "any"),
            picture("512.png", "512x512", "maskable"),
        ],
    });
    let kind = HeaderValue::from_static("application/manifest+json");
    ([(header::CONTENT_TYPE, kind)], said.to_string()).into_response()
}

async fn picture(Path(name): Path<String>) -> Response {
    let mut all = PICTURES.iter();
    let Some((_, bytes)) = all.find(|(there, _)| *there == name) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let kind = HeaderValue::from_static("image/png");
    ([(header::CONTENT_TYPE, kind)], *bytes).into_response()
}

/// A text of someone, in a page.
fn safe(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            // Those that change the order of the letters around them.
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {}
            c => out.push(c),
        }
    }
    out
}

/// How long ago, short.
fn ago(time: i64, words: &Words) -> String {
    let day = if words.tag == "fr" { "j" } else { "d" };
    match (now() / 1000) as i64 - time {
        _ if time <= 0 => String::new(),
        s if s < 60 => "0 min".into(),
        s if s < 3600 => format!("{} min", s / 60),
        s if s < 86400 => format!("{} h", s / 3600),
        s => format!("{} {day}", s / 86400),
    }
}

/// Now, in milliseconds since 1970.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn role(role: Role, w: &Words) -> &'static str {
    match role {
        Role::Owner => w.owner,
        Role::Member => w.member,
        Role::Guest => w.guest,
        Role::Worker => w.worker,
    }
}

/// Who looks, in which language, and the mark that a form of theirs has.
struct Reader {
    who: Caller,
    words: &'static Words,
    mark: String,
}

fn language(headers: &HeaderMap) -> &'static Words {
    let accepts = headers.get(header::ACCEPT_LANGUAGE);
    words::of(accepts.and_then(|a| a.to_str().ok()).unwrap_or(""))
}

/// The session of the cookie.
fn session(headers: &HeaderMap) -> Option<String> {
    let all = headers.get_all(header::COOKIE);
    let mut pairs = all.iter().filter_map(|one| one.to_str().ok());
    pairs.find_map(|one| {
        one.split(';').find_map(|pair| {
            let (name, value) = pair.trim().split_once('=')?;
            (name == COOKIE && value.len() <= 200).then(|| value.to_owned())
        })
    })
}

/// The mark of the forms made for a session: another site cannot know it.
fn mark(token: &str) -> String {
    print(&format!("form\n{token}"))
}

async fn reader(server: &Server, headers: &HeaderMap) -> Result<Reader, Response> {
    let words = language(headers);
    let outside = |status| page(status, words, None, words.enter, &door(words, None));
    let Some(token) = session(headers) else {
        return Err(outside(StatusCode::UNAUTHORIZED));
    };
    let mark = mark(&token);
    match server.ask(move |store| store.caller(&token)).await {
        Ok(who) => Ok(Reader { who, words, mark }),
        Err(_) => Err(outside(StatusCode::UNAUTHORIZED)),
    }
}

/// What a form sent.
type Sent = HashMap<String, String>;

/// Who sent a form, when it is one of ours.
async fn sender(server: &Server, headers: &HeaderMap, sent: &Sent) -> Result<Reader, Response> {
    let reader = reader(server, headers).await?;
    match sent.get("mark") == Some(&reader.mark) {
        true => Ok(reader),
        false => Err(reader.refuses(Refusal::Forbidden)),
    }
}

/// A whole page.
fn page(
    status: StatusCode,
    w: &Words,
    reader: Option<&Reader>,
    title: &str,
    body: &str,
) -> Response {
    let mut top = String::from("<a href=\"/console\">VYRON</a>");
    if let Some(reader) = reader {
        let _ = write!(
            top,
            "<form method=\"post\" action=\"/console/leave\" class=\"row\">{}\
             <span class=\"soft\">{}</span><button>{}</button></form>",
            reader.hidden(),
            safe(&reader.who.name),
            w.leave
        );
    }
    let title = safe(title);
    let html = format!(
        "<!doctype html>\n<html lang=\"{}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{title} · VYRON</title><link rel=\"stylesheet\" href=\"/console/style.css\">\
         <link rel=\"manifest\" href=\"/console/app.webmanifest\">\
         <link rel=\"icon\" href=\"/console/pictures/192.png\">\
         <link rel=\"apple-touch-icon\" href=\"/console/pictures/180.png\"></head>\
         <body><a class=\"skip\" href=\"#main\">{title}</a><header>{top}</header>\
         <main id=\"main\"><h1>{title}</h1>{body}</main></body></html>\n",
        w.tag
    );
    let kind = HeaderValue::from_static("text/html; charset=utf-8");
    (status, [(header::CONTENT_TYPE, kind)], html).into_response()
}

/// The page one comes in by.
fn door(w: &Words, said: Option<&str>) -> String {
    let said = said.map_or_else(String::new, |said| {
        format!("<p class=\"bad\" role=\"alert\">{said}</p>")
    });
    format!(
        "<div class=\"card\"><p>{}</p>{said}<form method=\"post\" action=\"/console/enter\">\
         <label for=\"code\">{}</label><input id=\"code\" name=\"code\" autocomplete=\"one-time-code\" \
         autocapitalize=\"characters\" spellcheck=\"false\" maxlength=\"20\" required>\
         <button class=\"main\">{}</button></form></div>",
        w.enter_how, w.code, w.come_in
    )
}

/// Goes to a page once a form was done: reading it again does not do it twice.
fn go(to: &str) -> Response {
    let to = HeaderValue::from_str(to).unwrap_or(HeaderValue::from_static("/console"));
    (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response()
}

impl Reader {
    fn hidden(&self) -> String {
        format!(
            "<input type=\"hidden\" name=\"mark\" value=\"{}\">",
            self.mark
        )
    }

    fn page(&self, title: &str, body: &str) -> Response {
        page(StatusCode::OK, self.words, Some(self), title, body)
    }

    /// Says why something is not done.
    fn refuses(&self, why: Refusal) -> Response {
        let w = self.words;
        let said = match why {
            Refusal::Missing => w.missing,
            Refusal::Forbidden => w.forbidden,
            Refusal::Last => w.last,
            Refusal::Changed { .. } => w.again,
            Refusal::Busy => w.wait,
            Refusal::Unreadable => w.too_long,
            Refusal::Session
            | Refusal::Invitation
            | Refusal::Full
            | Refusal::Broken
            | Refusal::Other => w.broken,
        };
        let status = StatusCode::from_u16(why.status());
        let status = status.unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let body = format!(
            "<p class=\"bad\" role=\"alert\">{said}</p><p><a href=\"/console\">{}</a></p>",
            w.back
        );
        page(status, w, Some(self), "VYRON", &body)
    }
}

async fn enter(
    State(server): State<Server>,
    headers: HeaderMap,
    Form(sent): Form<Sent>,
) -> Response {
    let w = language(&headers);
    let code = sent.get("code").cloned().unwrap_or_default();
    match server.ask(move |store| store.enter(&code)).await {
        Ok(session) => {
            let secure = if server.secure() { "; Secure" } else { "" };
            let cookie = format!(
                "{COOKIE}={}; Path=/console; HttpOnly; SameSite=Strict; Max-Age=43200{secure}",
                session.token
            );
            let mut response = go("/console");
            if let Ok(cookie) = HeaderValue::from_str(&cookie) {
                response.headers_mut().insert(header::SET_COOKIE, cookie);
            }
            response
        }
        Err(No(why)) => {
            let status = StatusCode::from_u16(why.status()).unwrap_or(StatusCode::GONE);
            page(status, w, None, w.enter, &door(w, Some(w.bad_code)))
        }
    }
}

async fn leave(
    State(server): State<Server>,
    headers: HeaderMap,
    Form(sent): Form<Sent>,
) -> Response {
    if let Err(no) = sender(&server, &headers, &sent).await {
        return no;
    }
    if let Some(token) = session(&headers) {
        let _ = server.ask(move |store| store.close_session(&token)).await;
        server.live.changed();
    }
    let mut response = go("/console");
    let gone = "vyron_console=; Path=/console; HttpOnly; SameSite=Strict; Max-Age=0";
    let gone = HeaderValue::from_static(gone);
    response.headers_mut().insert(header::SET_COOKIE, gone);
    response
}

async fn home(State(server): State<Server>, headers: HeaderMap) -> Response {
    let reader = match reader(&server, &headers).await {
        Ok(reader) => reader,
        Err(no) => return no,
    };
    let w = reader.words;
    let who = reader.who.clone();
    let work = move |store: &Store| {
        let me = store.me(&who)?;
        let mut tasks = Vec::new();
        let all = me.teams.iter().flat_map(|team| &team.workspaces);
        for one in all.take(MOST_LOOKED) {
            let there = store.document(&who, one.workspace, "notes")?;
            let notes = notes::read(&there.text).unwrap_or_default();
            let mine = notes
                .into_iter()
                .filter(|note| !note.settled && note.task.as_deref() == Some(who.name.as_str()));
            tasks.extend(mine.map(|note| (one.workspace, one.name.clone(), note)));
        }
        Ok((me, tasks))
    };
    let (me, tasks) = match server.ask(work).await {
        Ok(both) => both,
        Err(No(why)) => return reader.refuses(why),
    };
    let mut body = work::door(&server, &reader);
    if !tasks.is_empty() {
        let _ = write!(body, "<h2>{}</h2><ul class=\"card\">", w.for_you);
        for (workspace, name, note) in tasks.iter().take(MOST_SHOWN) {
            let _ = write!(
                body,
                "<li><a href=\"/console/projects/{workspace}#n{}\">{}</a> <span class=\"soft\">{}</span></li>",
                note.id,
                safe(&note.title),
                safe(name)
            );
        }
        body.push_str("</ul>");
    }
    if me.teams.is_empty() {
        let _ = write!(body, "<p class=\"soft\">{}</p>", w.no_team);
    }
    for team in &me.teams {
        let _ = write!(
            body,
            "<h2><a href=\"/console/teams/{}\">{}</a> <span class=\"tag soft\">{}</span></h2>",
            team.team,
            safe(&team.name),
            role(team.role, w)
        );
        if team.workspaces.is_empty() {
            let _ = write!(body, "<p class=\"soft\">{}</p>", w.no_project);
        }
        body.push_str("<ul>");
        for one in &team.workspaces {
            let there = server.live.present(one.workspace).len();
            let there = match there {
                0 => String::new(),
                n => format!(" <span class=\"tag good\">{} · {n}</span>", w.here_now),
            };
            let _ = write!(
                body,
                "<li class=\"card\"><a href=\"/console/projects/{}\">{}</a>{there}</li>",
                one.workspace,
                safe(&one.name)
            );
        }
        body.push_str("</ul>");
    }
    let _ = write!(body, "<h2>{}</h2><ul class=\"card\">", w.computers);
    for device in &me.devices {
        let seen = ago(device.seen, w);
        let name = safe(&device.name);
        let _ = write!(body, "<li>{name} <span class=\"soft\">{seen}</span></li>");
    }
    body.push_str("</ul>");
    let title = server.store.hello().name;
    reader.page(&title, &body)
}

async fn team(
    State(server): State<Server>,
    Path(team): Path<String>,
    headers: HeaderMap,
) -> Response {
    let reader = match reader(&server, &headers).await {
        Ok(reader) => reader,
        Err(no) => return no,
    };
    let Ok(team) = id::<TeamId>(&team) else {
        return reader.refuses(Refusal::Missing);
    };
    show_team(&server, &reader, team, None).await
}

async fn show_team(
    server: &Server,
    reader: &Reader,
    team: TeamId,
    given: Option<Invitation>,
) -> Response {
    let w = reader.words;
    let who = reader.who.clone();
    let there = match server.ask(move |store| store.team(&who, team)).await {
        Ok(there) => there,
        Err(No(why)) => return reader.refuses(why),
    };
    let me = there.people.iter().find(|p| p.person == reader.who.person);
    let owner = me.is_some_and(|me| me.role == Role::Owner);
    let mut body = String::new();
    if let Some(given) = given {
        let _ = write!(
            body,
            "<div class=\"card\" role=\"status\"><p>{}</p><p class=\"code\">{}</p></div>",
            w.given,
            safe(&given.invitation)
        );
    }
    let _ = write!(body, "<h2>{}</h2><ul>", w.people);
    let options = |now: Role| -> String {
        let one = |(value, each): (&str, Role)| {
            let chosen = if each == now { " selected" } else { "" };
            format!(
                "<option value=\"{value}\"{chosen}>{}</option>",
                role(each, w)
            )
        };
        ROLES.into_iter().map(one).collect()
    };
    for one in &there.people {
        let name = safe(&one.name);
        let place = format!("/console/teams/{team}/people/{}", one.person);
        let _ = write!(body, "<li class=\"card row\"><strong>{name}</strong>");
        if owner && one.person != reader.who.person {
            let _ = write!(
                body,
                "<form method=\"post\" action=\"{place}\" class=\"row\">{}\
                 <select name=\"role\" aria-label=\"{name}\">{}</select>\
                 <button>{}</button></form><a href=\"{place}\">{}</a>",
                reader.hidden(),
                options(one.role),
                w.change,
                w.take_out
            );
        } else {
            let _ = write!(body, "<span class=\"soft\">{}</span>", role(one.role, w));
        }
        body.push_str("</li>");
    }
    body.push_str("</ul>");
    if owner {
        let _ = write!(
            body,
            "<h2>{}</h2><form method=\"post\" action=\"/console/teams/{team}\" class=\"card row\">{}\
             <label for=\"role\">{}</label><select id=\"role\" name=\"role\">{}</select>\
             <button class=\"main\">{}</button></form>",
            w.invite,
            reader.hidden(),
            w.invite_as,
            options(Role::Member),
            w.invite
        );
    }
    reader.page(&there.name, &body)
}

/// The roles, as a form has them.
const ROLES: [(&str, Role); 3] = [
    ("guest", Role::Guest),
    ("member", Role::Member),
    ("owner", Role::Owner),
];

fn asked_role(sent: &Sent) -> Option<Role> {
    let asked = sent.get("role")?;
    let found = ROLES.into_iter().find(|(value, _)| value == asked)?;
    Some(found.1)
}

async fn invite(
    State(server): State<Server>,
    Path(team): Path<String>,
    headers: HeaderMap,
    Form(sent): Form<Sent>,
) -> Response {
    let reader = match sender(&server, &headers, &sent).await {
        Ok(reader) => reader,
        Err(no) => return no,
    };
    let (Ok(team), Some(role)) = (id::<TeamId>(&team), asked_role(&sent)) else {
        return reader.refuses(Refusal::Missing);
    };
    let who = reader.who.clone();
    let work = move |store: &Store| store.invite(&who, team, Invite { role });
    match server.ask(work).await {
        // It is shown once, on this answer: nothing of it is in an address.
        Ok(given) => show_team(&server, &reader, team, Some(given)).await,
        Err(No(why)) => reader.refuses(why),
    }
}

/// Asks once more before someone is taken out.
async fn ask_out(
    State(server): State<Server>,
    Path((team, person)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let reader = match reader(&server, &headers).await {
        Ok(reader) => reader,
        Err(no) => return no,
    };
    let (Ok(team), Ok(person)) = (id::<TeamId>(&team), id::<PersonId>(&person)) else {
        return reader.refuses(Refusal::Missing);
    };
    let (who, w) = (reader.who.clone(), reader.words);
    let there = match server.ask(move |store| store.team(&who, team)).await {
        Ok(there) => there,
        Err(No(why)) => return reader.refuses(why),
    };
    let Some(one) = there.people.iter().find(|one| one.person == person) else {
        return reader.refuses(Refusal::Missing);
    };
    let body = format!(
        "<div class=\"card\"><p>{}</p><div class=\"row\"><form method=\"post\">{}\
         <input type=\"hidden\" name=\"out\" value=\"yes\"><button class=\"main\">{}</button></form>\
         <a href=\"/console/teams/{team}\">{}</a></div></div>",
        w.sure,
        reader.hidden(),
        w.yes,
        w.no
    );
    reader.page(&one.name, &body)
}

async fn change(
    State(server): State<Server>,
    Path((team, person)): Path<(String, String)>,
    headers: HeaderMap,
    Form(sent): Form<Sent>,
) -> Response {
    let reader = match sender(&server, &headers, &sent).await {
        Ok(reader) => reader,
        Err(no) => return no,
    };
    let (Ok(team), Ok(person)) = (id::<TeamId>(&team), id::<PersonId>(&person)) else {
        return reader.refuses(Refusal::Missing);
    };
    let who = reader.who.clone();
    let out = sent.get("out").is_some_and(|out| out == "yes");
    let role = asked_role(&sent);
    let work = move |store: &Store| match (out, role) {
        (true, _) => store.take_out(&who, team, person),
        (false, Some(role)) => store.set_role(&who, team, person, role),
        (false, None) => Err(Refusal::Missing),
    };
    match server.ask(work).await {
        Ok(()) => {
            server.live.changed();
            go(&format!("/console/teams/{team}"))
        }
        Err(No(why)) => reader.refuses(why),
    }
}

async fn project(
    State(server): State<Server>,
    Path(workspace): Path<String>,
    headers: HeaderMap,
) -> Response {
    let reader = match reader(&server, &headers).await {
        Ok(reader) => reader,
        Err(no) => return no,
    };
    let Ok(workspace) = id::<WorkspaceId>(&workspace) else {
        return reader.refuses(Refusal::Missing);
    };
    let who = reader.who.clone();
    let work = move |store: &Store| {
        let me = store.me(&who)?;
        let teams = me.teams.into_iter();
        let mut all = teams.flat_map(|t| t.workspaces.into_iter().map(move |one| (t.team, one)));
        let there = all.find(|(_, one)| one.workspace == workspace);
        let (team, there) = there.ok_or(Refusal::Missing)?;
        let people = store.team(&who, team)?.people;
        let notes = store.document(&who, workspace, "notes")?;
        let last = store.last_number(who.person, workspace)?;
        let events = store.events(who.person, workspace, last.saturating_sub(40))?;
        let files = store.artifacts(&who, workspace)?.artifacts;
        let jobs = store.jobs(&who, workspace)?.jobs;
        Ok((there, people, notes, events, (files, jobs)))
    };
    match server.ask(work).await {
        Ok((there, people, notes, events, (files, jobs))) => {
            let present = server.live.present(workspace);
            let mut body = project_page(&reader, &there, (&people, &present), &notes.text);
            body.push_str(&jobs::card(&reader, &there, &jobs));
            body.push_str(&files_card(&reader, &there, &files));
            body.push_str(&lately(&reader, &events));
            reader.page(&there.name, &body)
        }
        Err(No(why)) => reader.refuses(why),
    }
}

/// What a project shows: who is there, and its notes.
fn project_page(
    reader: &Reader,
    there: &Workspace,
    (people, present): (&[Person], &[Present]),
    document: &str,
) -> String {
    let w = reader.words;
    let place = format!("/console/projects/{}", there.workspace);
    let writes = there.access == Access::Write;
    let mut body = format!("<h2>{}</h2>", w.here_now);
    if present.is_empty() {
        let _ = write!(body, "<p class=\"soft\">{}</p>", w.nobody);
    } else {
        body.push_str("<ul class=\"card\">");
        for one in present {
            let file = one.file.as_deref().map(safe).unwrap_or_default();
            let name = safe(&one.name);
            let _ = write!(
                body,
                "<li><span class=\"good\" aria-hidden=\"true\">●</span> {name} \
                 <span class=\"soft code\">{file}</span></li>"
            );
        }
        body.push_str("</ul>");
    }
    let _ = write!(body, "<h2>{}</h2>", w.notes);
    let Some(all) = notes::read(document) else {
        let _ = write!(body, "<p class=\"bad\">{}</p>", w.unreadable);
        return body;
    };
    if writes {
        let people = people.iter().filter(|one| one.role != Role::Worker);
        let names = people.map(|one| safe(&one.name));
        let names: String = names
            .map(|name| format!("<option>{name}</option>"))
            .collect();
        let _ = write!(
            body,
            "<details class=\"card\"><summary>{}</summary><form method=\"post\" action=\"{place}\">{}\
             <input type=\"hidden\" name=\"do\" value=\"add\">\
             <label for=\"title\">{}</label><input id=\"title\" name=\"title\" maxlength=\"200\" required>\
             <label for=\"body\">{}</label><textarea id=\"body\" name=\"body\"></textarea>\
             <div class=\"row\"><label class=\"check\"><input type=\"checkbox\" name=\"todo\" value=\"yes\"> {}</label>\
             <select name=\"who\" aria-label=\"{}\"><option value=\"\">{}</option>{names}</select></div>\
             <button class=\"main\">{}</button></form></details>",
            w.new_note,
            reader.hidden(),
            w.in_a_line,
            w.why,
            w.to_do,
            w.by_whom,
            w.by_whom,
            w.add
        );
    }
    let (settled, open): (Vec<_>, Vec<_>) = all.iter().partition(|note| note.settled);
    if open.is_empty() {
        let _ = write!(body, "<p class=\"soft\">{}</p>", w.no_note);
    }
    for note in open {
        body.push_str(&note_card(reader, note, writes.then_some(&place)));
    }
    if !settled.is_empty() {
        let _ = write!(
            body,
            "<details><summary>{} · {}</summary>",
            w.settled,
            settled.len()
        );
        for note in settled {
            body.push_str(&note_card(reader, note, writes.then_some(&place)));
        }
        body.push_str("</details>");
    }
    body
}

/// The files the team keeps of a project, each to be taken with its name.
fn files_card(reader: &Reader, there: &Workspace, files: &[Artifact]) -> String {
    let w = reader.words;
    if files.is_empty() {
        return String::new();
    }
    let mut body = format!("<h2>{}</h2>", w.files);
    for one in files {
        let made: Option<serde_json::Value> = serde_json::from_str(&one.made).ok();
        let step = made.as_ref().and_then(|made| made["step"].as_str());
        let _ = write!(
            body,
            "<article class=\"card\"><h3>{}</h3><p class=\"soft\">{} · {}</p><ul>",
            safe(step.unwrap_or(&one.id.short())),
            safe(&one.by),
            ago(one.at, w)
        );
        for (number, file) in one.files.iter().enumerate().take(MOST_SHOWN) {
            let _ = write!(
                body,
                "<li><a class=\"code\" href=\"/console/projects/{}/files/{}/{number}\">{}</a> \
                 <span class=\"soft\">{}</span></li>",
                there.workspace,
                one.id,
                safe(&file.path),
                size(file.size, w)
            );
        }
        if one.files.len() > MOST_SHOWN {
            body.push_str("<li>…</li>");
        }
        body.push_str("</ul></article>");
    }
    body
}

/// The most projects whose tasks are looked for, for the first page.
const MOST_LOOKED: usize = 50;

/// The most files of one group that a page names.
const MOST_SHOWN: usize = 50;

/// A size, as a person reads it.
fn size(bytes: u64, w: &Words) -> String {
    let unit = if w.tag == "fr" { "o" } else { "B" };
    let point = if w.tag == "en" { "." } else { "," };
    let tenth = |of: u64| format!("{}{point}{}", bytes / of, bytes % of * 10 / of);
    match bytes {
        0..1_000 => format!("{bytes} {unit}"),
        1_000..1_000_000 => format!("{} k{unit}", bytes / 1000),
        1_000_000..1_000_000_000 => format!("{} M{unit}", tenth(1_000_000)),
        _ => format!("{} G{unit}", tenth(1_000_000_000)),
    }
}

/// A file, saved by the browser and never opened in the page: it may hold
/// anything.
async fn file(
    State(server): State<Server>,
    Path((workspace, artifact, number)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let reader = match reader(&server, &headers).await {
        Ok(reader) => reader,
        Err(no) => return no,
    };
    let (Ok(workspace), Ok(artifact), Ok(number)) = (
        id::<WorkspaceId>(&workspace),
        id::<ArtifactId>(&artifact),
        number.parse::<usize>(),
    ) else {
        return reader.refuses(Refusal::Missing);
    };
    let who = reader.who.clone();
    let work = move |store: &Store| {
        let all = store.artifacts(&who, workspace)?.artifacts;
        let one = all.into_iter().find(|one| one.id == artifact);
        let file = one.and_then(|one| one.files.into_iter().nth(number));
        file.ok_or(Refusal::Missing)
    };
    let file = match server.ask(work).await {
        Ok(file) => file,
        Err(No(why)) => return reader.refuses(why),
    };
    let who = reader.who.clone();
    let mut answer = match crate::files::stream(&server, who, workspace, file.print).await {
        Ok(answer) => answer,
        Err(No(why)) => return reader.refuses(why),
    };
    let name = file.path.rsplit('/').next().unwrap_or_default();
    let mut saved = String::from("attachment; filename*=UTF-8''");
    for byte in name.bytes() {
        match byte {
            b if b.is_ascii_alphanumeric() || b"-_.".contains(&b) => saved.push(char::from(b)),
            b => {
                let _ = write!(saved, "%{b:02X}");
            }
        }
    }
    let saved = HeaderValue::from_str(&saved).unwrap_or(HeaderValue::from_static("attachment"));
    let headers = answer.headers_mut();
    headers.insert(header::CONTENT_DISPOSITION, saved);
    answer
}

/// What happened there lately.
fn lately(reader: &Reader, events: &Events) -> String {
    let w = reader.words;
    let lines: Vec<String> = events
        .events
        .iter()
        .rev()
        .filter_map(|event| {
            let when = ago(event.at, w);
            let (who, what) = match &event.what {
                Happened::Wrote { document, .. } if document == "notes" => (&event.by, w.wrote),
                Happened::Came => (&event.by, w.came),
                Happened::Left { who } => (who, w.left),
                Happened::Kept { .. } => (&event.by, w.sent_files),
                Happened::Dropped { .. } => (&event.by, w.dropped_files),
                Happened::Wrote { .. }
                | Happened::Job { .. }
                | Happened::Moved
                | Happened::Other => return None,
            };
            let who = safe(who);
            Some(format!(
                "<li>{who} {what} <span class=\"soft\">{when}</span></li>"
            ))
        })
        .take(10)
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    let lines = lines.concat();
    format!("<h2>{}</h2><ul class=\"card\">{lines}</ul>", w.lately)
}

/// A note, its answers, and what can be done with it at `place`.
fn note_card(reader: &Reader, note: &notes::Note, place: Option<&String>) -> String {
    let w = reader.words;
    let kind = match note.kind.as_str() {
        "decision" => format!("<span class=\"tag good\">{}</span> ", w.decision),
        "warning" => format!("<span class=\"tag bad\">{}</span> ", w.warning),
        _ => String::new(),
    };
    let task = match note.task.as_deref() {
        None => String::new(),
        Some("") => format!("<span class=\"tag\">{}</span> ", w.to_do),
        Some(who) => format!("<span class=\"tag\">{} · {}</span> ", w.to_do, safe(who)),
    };
    let mut card = format!(
        "<article class=\"card\" id=\"n{}\"><h3>{kind}{task}{}</h3>",
        note.id,
        safe(&note.title)
    );
    if !note.body.is_empty() {
        let _ = write!(card, "<p class=\"said\">{}</p>", safe(&note.body));
    }
    let at = note.place.as_deref().map(safe).unwrap_or_default();
    let who = safe(&note.author);
    let when = ago(note.time, w);
    let _ = write!(
        card,
        "<p class=\"soft\">{who} · {when} <span class=\"code\">{at}</span></p>"
    );
    for reply in &note.replies {
        let who = match reply.author.is_empty() {
            true => w.other_branch.to_owned(),
            false => safe(&reply.author),
        };
        let _ = write!(
            card,
            "<div class=\"reply\"><p class=\"soft\">{who} · {}</p><p class=\"said\">{}</p></div>",
            ago(reply.time, w),
            safe(&reply.text)
        );
    }
    if let Some(place) = place {
        let (doing, word) = match note.settled {
            true => ("reopen", w.reopen),
            false if note.task.is_some() => ("settle", w.done),
            false => ("settle", w.settle),
        };
        let _ = write!(
            card,
            "<details><summary>{}</summary><form method=\"post\" action=\"{place}\">{}\
             <input type=\"hidden\" name=\"do\" value=\"reply\">\
             <input type=\"hidden\" name=\"note\" value=\"{}\">\
             <label for=\"r{}\">{}</label><textarea id=\"r{}\" name=\"text\" required></textarea>\
             <button class=\"main\">{}</button></form></details>\
             <form method=\"post\" action=\"{place}\">{}\
             <input type=\"hidden\" name=\"do\" value=\"{doing}\">\
             <input type=\"hidden\" name=\"note\" value=\"{}\"><button>{word}</button></form>",
            w.reply,
            reader.hidden(),
            note.id,
            note.id,
            w.your_reply,
            note.id,
            w.add,
            reader.hidden(),
            note.id
        );
    }
    card.push_str("</article>");
    card
}

async fn write(
    State(server): State<Server>,
    Path(workspace): Path<String>,
    headers: HeaderMap,
    Form(sent): Form<Sent>,
) -> Response {
    let reader = match sender(&server, &headers, &sent).await {
        Ok(reader) => reader,
        Err(no) => return no,
    };
    let Ok(workspace) = id::<WorkspaceId>(&workspace) else {
        return reader.refuses(Refusal::Missing);
    };
    let text = |name: &str| {
        // A browser ends its lines in two letters.
        let text = sent.get(name).cloned().unwrap_or_default();
        text.replace("\r\n", "\n")
    };
    let note = text("note").parse::<u64>().ok();
    let doing = match (text("do").as_str(), note) {
        ("add", _) => Doing::Add {
            title: text("title"),
            body: text("body"),
            task: (text("todo") == "yes").then(|| text("who")),
        },
        ("reply", Some(to)) => Doing::Reply {
            to,
            text: text("text"),
        },
        ("settle", Some(note)) => Doing::Settle(note),
        ("reopen", Some(note)) => Doing::Reopen(note),
        _ => return reader.refuses(Refusal::Missing),
    };
    if !doing.is_said() {
        return reader.refuses(Refusal::Unreadable);
    }
    let who = reader.who.clone();
    let work = move |store: &Store| {
        // Someone may write between the reading and the writing.
        for _ in 0..10 {
            let there = store.document(&who, workspace, "notes")?;
            let done = doing.done(&there.text, &who.name, now());
            let write = vyron_collaboration::wire::Write {
                over: there.written,
                text: done.ok_or(Refusal::Missing)?,
            };
            match store.write(&who, workspace, "notes", &write) {
                Err(Refusal::Changed { .. }) => {}
                done => return done.map(|_| ()),
            }
        }
        Err(Refusal::Busy)
    };
    match server.ask(work).await {
        Ok(()) => {
            server.live.changed();
            let at = note.map_or_else(String::new, |note| format!("#n{note}"));
            go(&format!("/console/projects/{workspace}{at}"))
        }
        Err(No(why)) => reader.refuses(why),
    }
}
