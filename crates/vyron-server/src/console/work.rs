//! What goes on in the windows of the person, on all their computers: agents,
//! workflows, pipelines. They answer from here what waits for them.
//!
//! Only the person sees it. The server hears it from their windows and keeps
//! it nowhere; what they answer goes to the window, that decides whether it
//! can be done from afar.

use super::{MOST_SHOWN, Reader, Sent, Words, ago, go, reader, safe, sender};
use crate::http::Server;
use crate::live::AtDesk;
use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::Response;
use std::fmt::Write;
use vyron_collaboration::wire::*;

/// How often a browser looks at this page again, in seconds. There is nothing
/// to type in it, that would be lost.
const AGAIN: &str = "15";

pub(super) fn state(state: WorkState, w: &Words) -> (&'static str, &'static str) {
    match state {
        WorkState::Asks => (w.st_asks, "bad"),
        WorkState::Runs => (w.st_runs, "good"),
        WorkState::Waits => (w.st_waits, "soft"),
        WorkState::Done => (w.st_done, "good"),
        WorkState::Failed => (w.st_failed, "bad"),
        WorkState::Stopped => (w.st_stopped, "soft"),
        WorkState::Other => ("…", "soft"),
    }
}

fn kind(kind: WorkKind, w: &Words) -> &'static str {
    match kind {
        WorkKind::Agent => w.agent,
        WorkKind::Workflow => w.workflow,
        WorkKind::Pipeline => w.pipeline,
        WorkKind::Other => "",
    }
}

fn asks_to(to: AsksTo, w: &Words) -> &'static str {
    match to {
        AsksTo::Run => w.to_run,
        AsksTo::Use => w.to_use,
        AsksTo::Change => w.to_change,
        AsksTo::Delete => w.to_delete,
        AsksTo::Read => w.to_read,
        AsksTo::Spend => w.to_spend,
        AsksTo::Step => w.to_step,
        AsksTo::Other => w.to_other,
    }
}

/// The way to this page from the first one, and how many wait.
pub(super) fn door(server: &Server, reader: &Reader) -> String {
    let w = reader.words;
    let desks = server.live.at_work(reader.who.person);
    let works = desks.iter().flat_map(|desk| &desk.works);
    let waits = works.filter(|work| work.asks.is_some()).count();
    let many: usize = desks.iter().map(|desk| desk.works.len()).sum();
    let tag = match (many, waits) {
        (0, _) => String::new(),
        (_, 0) => format!(" <span class=\"tag good\">{many}</span>"),
        _ => format!(" <span class=\"tag bad\">{} · {waits}</span>", w.st_asks),
    };
    format!(
        "<p class=\"card\"><a href=\"/console/work\">{}</a>{tag}</p>",
        w.your_work
    )
}

pub(super) async fn show(State(server): State<Server>, headers: HeaderMap) -> Response {
    let reader = match reader(&server, &headers).await {
        Ok(reader) => reader,
        Err(no) => return no,
    };
    let w = reader.words;
    let desks = server.live.at_work(reader.who.person);
    let mut body = String::new();
    if desks.is_empty() {
        let _ = write!(body, "<p class=\"soft\">{}</p>", w.no_work);
    }
    // What waits for the person comes first, then what runs.
    let mut all: Vec<(&AtDesk, &Work)> = desks
        .iter()
        .flat_map(|desk| desk.works.iter().map(move |work| (desk, work)))
        .collect();
    all.sort_by_key(|(_, work)| match (&work.asks, work.state) {
        (Some(_), _) => 0,
        (_, WorkState::Runs | WorkState::Waits) => 1,
        _ => 2,
    });
    for (desk, work) in all {
        body.push_str(&card(&reader, desk, work));
    }
    if !server.notices.is_empty() {
        let _ = write!(
            body,
            "<p><a href=\"/console/notices\">{}</a></p>",
            w.notices
        );
    }
    let mut page = reader.page(w.your_work, &body);
    let again = HeaderValue::from_static(AGAIN);
    page.headers_mut().insert(header::REFRESH, again);
    page
}

/// Where the forms of a work go. Its name is one the window made: letters
/// that an address takes, or it has no form.
fn place(desk: &AtDesk, work: &Work) -> Option<String> {
    let good = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    let id = &work.id;
    let good = (1..=60).contains(&id.len()) && id.bytes().all(good);
    good.then(|| format!("/console/work/{}/{id}", desk.window))
}

fn button(
    reader: &Reader,
    place: &str,
    (what, word, class): (&str, &str, &str),
    more: &str,
) -> String {
    format!(
        "<form method=\"post\" action=\"{place}\">{}<input type=\"hidden\" name=\"do\" value=\"{what}\">\
         {more}<button{class}>{word}</button></form>",
        reader.hidden()
    )
}

fn card(reader: &Reader, desk: &AtDesk, work: &Work) -> String {
    let w = reader.words;
    let (is, class) = state(work.state, w);
    let mut card = format!(
        "<article class=\"card\"><h2><span class=\"tag {class}\">{is}</span> {}</h2>\
         <p class=\"soft\">{} · {} · {} · {}</p>",
        safe(&work.title),
        kind(work.kind, w),
        safe(&work.project),
        safe(&desk.device),
        ago(work.since, w)
    );
    if !work.said.is_empty() {
        let _ = write!(card, "<p class=\"said\">{}</p>", safe(&work.said));
    }
    let place = place(desk, work);
    if let Some(asks) = &work.asks {
        let _ = write!(
            card,
            "<div class=\"asks\"><p>{}</p><pre class=\"code\">{}</pre>",
            asks_to(asks.to, w),
            safe(&asks.what)
        );
        if let Some(place) = &place {
            let number = format!(
                "<input type=\"hidden\" name=\"number\" value=\"{}\">",
                asks.number
            );
            card.push_str("<div class=\"row\">");
            if asks.yes {
                let yes = ("yes", w.allow, " class=\"main\"");
                card.push_str(&button(reader, place, yes, &number));
            }
            card.push_str(&button(reader, place, ("no", w.refuse, ""), &number));
            card.push_str("</div>");
        }
        if !asks.yes {
            let _ = write!(card, "<p class=\"soft\">{}</p>", w.only_there);
        }
        card.push_str("</div>");
    }
    if !work.steps.is_empty() {
        card.push_str("<ul>");
        for step in work.steps.iter().take(MOST_SHOWN) {
            let (is, class) = state(step.state, w);
            let _ = write!(
                card,
                "<li>{} <span class=\"tag {class}\">{is}</span></li>",
                safe(&step.name)
            );
        }
        card.push_str("</ul>");
    }
    if !work.changes.is_empty() {
        let _ = write!(card, "<p class=\"soft\">{}</p><ul>", w.changes);
        for (number, change) in work.changes.iter().enumerate().take(MOST_SHOWN) {
            let path = safe(&change.path);
            let path = match &place {
                Some(place) if !change.lines.is_empty() => {
                    format!("<a class=\"code\" href=\"{place}/{number}\">{path}</a>")
                }
                _ => format!("<span class=\"code\">{path}</span>"),
            };
            let _ = write!(
                card,
                "<li>{path} <span class=\"good\">+{}</span> <span class=\"bad\">−{}</span></li>",
                change.added, change.removed
            );
        }
        card.push_str("</ul>");
    }
    if let (true, Some(place)) = (work.stops, &place) {
        card.push_str(&button(reader, place, ("stop", w.stop, ""), ""));
    }
    card.push_str("</article>");
    card
}

/// Where the person wants to be told: on a page of its own, that does not
/// come again while they type.
pub(super) async fn notices(State(server): State<Server>, headers: HeaderMap) -> Response {
    let reader = match reader(&server, &headers).await {
        Ok(reader) => reader,
        Err(no) => return no,
    };
    if server.notices.is_empty() {
        return reader.refuses(Refusal::Missing);
    }
    let (person, w) = (reader.who.person, reader.words);
    let now = match server.ask(move |store| store.notice(person)).await {
        Ok(now) => now,
        Err(crate::http::No(why)) => return reader.refuses(why),
    };
    let hosts: Vec<String> = server.notices.iter().map(|one| safe(one)).collect();
    let body = format!(
        "<form method=\"post\" class=\"card\">{}<p>{}</p><p class=\"code\">{}</p>\
         <label for=\"address\">{}</label>\
         <input id=\"address\" name=\"address\" type=\"url\" maxlength=\"{}\" autocomplete=\"off\" value=\"{}\">\
         <button class=\"main\">{}</button></form><p><a href=\"/console/work\">{}</a></p>",
        reader.hidden(),
        w.notices_how,
        hosts.join(", "),
        w.notices_at,
        crate::notices::MOST_ADDRESS,
        safe(now.as_ref().map_or("", |now| &now.address)),
        w.keep,
        w.back
    );
    reader.page(w.notices, &body)
}

pub(super) async fn set_notice(
    State(server): State<Server>,
    headers: HeaderMap,
    Form(sent): Form<Sent>,
) -> Response {
    let reader = match sender(&server, &headers, &sent).await {
        Ok(reader) => reader,
        Err(no) => return no,
    };
    let address = sent.get("address").map_or("", |address| address.trim());
    if !address.is_empty() && !crate::notices::is_taken(address, &server.notices) {
        return reader.refuses(Refusal::Unreadable);
    }
    let notice = (!address.is_empty()).then(|| crate::store::Notice {
        address: address.to_owned(),
        language: reader.words.tag.to_owned(),
    });
    let person = reader.who.person;
    let work = move |store: &crate::store::Store| store.set_notice(person, notice.as_ref());
    match server.ask(work).await {
        Ok(()) => go("/console/work"),
        Err(crate::http::No(why)) => reader.refuses(why),
    }
}

/// The lines that a work changes in a file.
pub(super) async fn change(
    State(server): State<Server>,
    Path((window, work, number)): Path<(u64, String, usize)>,
    headers: HeaderMap,
) -> Response {
    let reader = match reader(&server, &headers).await {
        Ok(reader) => reader,
        Err(no) => return no,
    };
    let desks = server.live.at_work(reader.who.person);
    let desk = desks.iter().find(|desk| desk.window == window);
    let work = desk.and_then(|desk| desk.works.iter().find(|one| one.id == work));
    let Some(change) = work.and_then(|work| work.changes.get(number)) else {
        return reader.refuses(Refusal::Missing);
    };
    let mut lines = String::new();
    for line in change.lines.lines() {
        let class = match line.as_bytes().first() {
            Some(b'+') => "come",
            Some(b'-') => "gone",
            Some(b'@') => "soft",
            _ => "",
        };
        let _ = write!(lines, "<span class=\"line {class}\">{}</span>", safe(line));
    }
    let body = format!(
        "<p><a href=\"/console/work\">{}</a></p><pre class=\"code lines\">{lines}</pre>",
        reader.words.back
    );
    reader.page(&change.path, &body)
}

pub(super) async fn answer(
    State(server): State<Server>,
    Path((window, work)): Path<(u64, String)>,
    headers: HeaderMap,
    Form(sent): Form<Sent>,
) -> Response {
    let reader = match sender(&server, &headers, &sent).await {
        Ok(reader) => reader,
        Err(no) => return no,
    };
    let number = sent.get("number").and_then(|number| number.parse().ok());
    let tell = match (sent.get("do").map(String::as_str), number) {
        (Some("stop"), _) => Tell::Stop { work },
        (Some(said @ ("yes" | "no")), Some(number)) => Tell::Answer {
            work,
            number,
            yes: said == "yes",
        },
        _ => return reader.refuses(Refusal::Missing),
    };
    match server.live.answer(reader.who.person, window, tell) {
        true => go("/console/work"),
        // It was answered on the computer, or it asks something else by now.
        false => reader.refuses(Refusal::Missing),
    }
}
