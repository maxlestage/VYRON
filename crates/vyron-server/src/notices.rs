//! A word to the person when something waits for them, sent to an address of
//! theirs: a service of notices that has an app on their phone (one that takes
//! a text by `POST`, as those people run themselves do).
//!
//! The owner of the server names the servers it may write to: without them,
//! nobody's address is taken, and nothing goes anywhere. What is sent says the
//! name of the project and that something waits; never a command, a file, nor
//! what an agent wrote.

use crate::http::Server;
use crate::store::Notice;
use vyron_collaboration::wire::{Work, WorkState};
use vyron_net::{Client, Wait};
use vyron_platform_core::PersonId;

/// The longest address.
pub(crate) const MOST_ADDRESS: usize = 300;
/// How many go at the same time.
pub(crate) const AT_ONCE: usize = 8;

/// What a person is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Word {
    /// Something waits for them.
    Waits,
    /// It ended well.
    Done,
    /// It failed.
    Failed,
}

/// What came in a window since the last time: each project, and what of it.
pub(crate) fn news(before: &[Work], now: &[Work]) -> Vec<(String, Word)> {
    let came = |work: &Work| {
        let was = before.iter().find(|one| one.id == work.id);
        let number = |work: &Work| work.asks.as_ref().map(|asks| asks.number);
        if work.asks.is_some() && was.and_then(number) != number(work) {
            return Some(Word::Waits);
        }
        // One that is over when the window begins to tell is no news.
        let ran = |state| matches!(state, WorkState::Runs | WorkState::Asks | WorkState::Waits);
        let ended = was.is_some_and(|was| ran(was.state));
        match work.state {
            WorkState::Done if ended => Some(Word::Done),
            WorkState::Failed if ended => Some(Word::Failed),
            _ => None,
        }
    };
    let news = now
        .iter()
        .filter_map(|work| Some((work.project.clone(), came(work)?)));
    let mut news: Vec<_> = news.collect();
    news.dedup();
    news
}

/// The server an address leads to, when it is one a notice may go to: in
/// HTTPS, without a name nor a password, on one of `hosts`.
pub(crate) fn is_taken(address: &str, hosts: &[String]) -> bool {
    let Some(rest) = address.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let plain = address.bytes().all(|b| b.is_ascii_graphic()) && !address.contains('\\');
    address.len() <= MOST_ADDRESS && plain && hosts.iter().any(|one| one.eq_ignore_ascii_case(host))
}

/// Tells the person, on a thread: what does not go is not tried again.
pub(crate) fn tell(server: &Server, person: PersonId, news: Vec<(String, Word)>) {
    if news.is_empty() || server.notices.is_empty() {
        return;
    }
    let server = server.clone();
    tokio::spawn(async move {
        let Ok(Some(notice)) = server.ask(move |store| store.notice(person)).await else {
            return;
        };
        // An owner may have taken its server out since.
        if !is_taken(&notice.address, &server.notices) {
            return;
        }
        for (project, word) in news {
            let Ok(_one) = server.telling.try_acquire() else {
                return;
            };
            let (address, text) = (notice.address.clone(), text(&notice, &project, word));
            let _ = tokio::task::spawn_blocking(move || send(&address, &text)).await;
        }
    });
}

fn text(notice: &Notice, project: &str, word: Word) -> String {
    let w = crate::console::words(&notice.language);
    let word = match word {
        Word::Waits => w.nt_waits,
        Word::Done => w.nt_done,
        Word::Failed => w.nt_failed,
    };
    let project: String = project
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    format!("VYRON · {project} : {word}")
}

fn send(address: &str, text: &str) {
    let agent = Client::new(Wait::Within(std::time::Duration::from_secs(20)))
        .no_redirects()
        .agent();
    let request = ureq::http::Request::post(address)
        .header("Content-Type", "text/plain; charset=utf-8")
        .body(text.to_owned());
    let Ok(request) = request else { return };
    // The address is a secret of the person: it is in no log.
    match agent.run(request).map(|answer| answer.status().as_u16()) {
        Ok(200..=299) => {}
        Ok(status) => tracing::warn!("a notice was not taken: {status}"),
        Err(_) => tracing::warn!("a notice could not be sent"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_collaboration::wire::{Asked, AsksTo, WorkKind};

    fn work(id: &str, state: WorkState, asks: Option<u64>) -> Work {
        Work {
            id: id.into(),
            kind: WorkKind::Agent,
            title: "Secret plans".into(),
            project: "shop".into(),
            state,
            said: String::new(),
            since: 1,
            stops: false,
            steps: Vec::new(),
            changes: Vec::new(),
            asks: asks.map(|number| Asked {
                number,
                to: AsksTo::Run,
                what: "make secret".into(),
                yes: true,
            }),
        }
    }

    #[test]
    fn a_word_goes_when_something_comes_and_not_twice() {
        use WorkState::*;
        let of = |before: Work, now: Work| {
            let news = news(&[before], &[now]);
            news.into_iter().map(|(_, word)| word).collect::<Vec<_>>()
        };
        let runs = || work("a", Runs, None);
        assert_eq!(of(runs(), work("a", Asks, Some(1))), [Word::Waits]);
        assert_eq!(of(work("a", Asks, Some(1)), work("a", Asks, Some(1))), []);
        assert_eq!(
            of(work("a", Asks, Some(1)), work("a", Asks, Some(2))),
            [Word::Waits]
        );
        assert_eq!(of(runs(), work("a", Done, None)), [Word::Done]);
        assert_eq!(of(runs(), work("a", Failed, None)), [Word::Failed]);
        assert_eq!(of(runs(), work("a", Stopped, None)), []);
        // It was over before the window told anything.
        assert_eq!(news(&[], &[work("a", Done, None)]), []);
        assert_eq!(news(&[], &[work("a", Asks, Some(1))]).len(), 1);
    }

    #[test]
    fn a_notice_goes_only_where_the_owner_lets_it() {
        let hosts = ["notices.example.com".to_owned()];
        let good = "https://notices.example.com/nora-7fK2";
        assert!(is_taken(good, &hosts));
        assert!(!is_taken(good, &[]));
        for bad in [
            "http://notices.example.com/a",
            "https://notices.example.com.evil.example/a",
            "https://evil.example/notices.example.com",
            "https://notices.example.com@evil.example/a",
            "https://nora:x@notices.example.com/a",
            "https://notices.example.com:22/a",
            "https://127.0.0.1/a",
            "https://notices.example.com\\@evil.example/a",
            "https://notices.example.com/a b",
            "file:///etc/passwd",
            "",
        ] {
            assert!(!is_taken(bad, &hosts), "{bad}");
        }
    }

    #[test]
    fn nothing_of_the_work_is_in_a_notice() {
        let notice = Notice {
            address: String::new(),
            language: "fr".into(),
        };
        let news = news(&[], &[work("a", WorkState::Asks, Some(1))]);
        let text = text(&notice, &news[0].0, news[0].1);
        assert_eq!(text, "VYRON · shop : quelque chose vous attend.");
    }
}
