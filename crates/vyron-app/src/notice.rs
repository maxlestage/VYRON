//! What VYRON tells the desktop, on Linux: a notification, by the bus of the
//! session, which every desktop shows its own way. One at a time: the next
//! one takes its place, and it is taken back once the person is there.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use vyron_ui::Notice;
use zbus::Variant;
use zbus::connection::Builder;

/// How long the desktop has to answer: the first question can start the
/// program that does.
const WITHIN: Duration = Duration::from_secs(10);

/// The one the desktop shows; 0 is none.
static SHOWN: Mutex<u32> = Mutex::new(0);

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// Shows a notification in place of the last one, or takes that one back. It
/// waits for the desktop: not for the thread of the window.
pub fn tell(notice: Option<&Notice>) {
    let mut shown = SHOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let done = match notice {
        Some(notice) => zruntime::block_on(show(notice, *shown)),
        None if *shown == 0 => return,
        None => zruntime::block_on(take_back(*shown)).map(|()| 0),
    };
    match done {
        Ok(id) => *shown = id,
        // A computer without a desktop, or one without notifications: the
        // window says it.
        Err(e) => {
            *shown = 0;
            tracing::debug!("the desktop is not told: {e}");
        }
    }
}

/// The text of a notification may hold tags: ours has none.
fn plain(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    text.replace('>', "&gt;")
}

async fn show(notice: &Notice, instead_of: u32) -> zbus::Result<u32> {
    let bus = Builder::session().method_timeout(WITHIN).build().await?;
    let hints = HashMap::from([("desktop-entry", Variant::from("vyron"))]);
    let what = (
        vyron_core::NAME,
        instead_of,
        "vyron",
        notice.title.as_str(),
        plain(&notice.text),
        // Nothing to press.
        Vec::<&str>::new(),
        hints,
        // As long as the desktop shows the others.
        -1i32,
    );
    let answer = bus
        .call_method(Some(NAME), PATH, Some(NAME), "Notify", &what)
        .await?;
    answer.body().deserialize()
}

async fn take_back(id: u32) -> zbus::Result<()> {
    let bus = Builder::session().method_timeout(WITHIN).build().await?;
    bus.call_method(Some(NAME), PATH, Some(NAME), "CloseNotification", &id)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_holds_no_tag() {
        assert_eq!(plain("a <b>&</b>"), "a &lt;b&gt;&amp;&lt;/b&gt;");
        assert_eq!(plain("L'agent a fini"), "L'agent a fini");
    }
}
