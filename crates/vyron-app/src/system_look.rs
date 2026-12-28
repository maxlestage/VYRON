//! Whether the desktop is dark or light, on Linux: it tells it on the bus of
//! the session, where every desktop answers the same question. Windows and
//! macOS tell it to the window itself.

use std::time::Duration;
use vyron_settings::ThemeKind;
use zbus::Variant;
use zbus::connection::Builder;

/// How long the desktop has to answer: the first question can start the
/// program that does.
const WITHIN: Duration = Duration::from_secs(10);

/// What the desktop says; `None` when it does not, or prefers neither. It
/// waits for the answer: not for the thread of the window.
pub fn of_desktop() -> Option<ThemeKind> {
    match zruntime::block_on(asked()) {
        Ok(said) => said,
        Err(e) => {
            tracing::debug!("the desktop does not say whether it is dark: {e}");
            None
        }
    }
}

async fn asked() -> zbus::Result<Option<ThemeKind>> {
    let bus = Builder::session().method_timeout(WITHIN).build().await?;
    let what = ("org.freedesktop.appearance", "color-scheme");
    let ask = |method: &'static str| {
        bus.call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Settings"),
            method,
            &what,
        )
    };
    // The older name, for the desktops that do not have the newer.
    let answer = match ask("ReadOne").await {
        Err(zbus::Error::MethodError(..)) => ask("Read").await?,
        said => said?,
    };
    let body = answer.body();
    Ok(kind(&body.deserialize::<Variant>()?))
}

/// 1 is dark, 2 is light, 0 is no preference. The older method puts the
/// answer in one more envelope.
fn kind(value: &Variant) -> Option<ThemeKind> {
    match value {
        Variant::Variant(inside) => kind(inside),
        Variant::U32(1) => Some(ThemeKind::Dark),
        Variant::U32(2) => Some(ThemeKind::Light),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_of_the_desktop_is_read_in_its_two_forms() {
        assert_eq!(kind(&Variant::U32(1)), Some(ThemeKind::Dark));
        assert_eq!(kind(&Variant::U32(2)), Some(ThemeKind::Light));
        let older = Variant::Variant(Box::new(Variant::U32(2)));
        assert_eq!(kind(&older), Some(ThemeKind::Light));
        // No preference, a number of later, something else.
        for other in [Variant::U32(0), Variant::U32(9), Variant::from("dark")] {
            assert_eq!(kind(&other), None);
        }
    }
}
