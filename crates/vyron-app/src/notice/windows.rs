//! On Windows, a notification of the system, with the name of VYRON: it is
//! told once to the registry of the person, as a program without a package
//! has to.

use vyron_ui::Notice;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager, ToastTemplateType};
use windows::core::{HSTRING, Result};

/// The name Windows knows the program by.
const PROGRAM: &str = "io.github.maxlestage.vyron";
/// The one notification of VYRON: the next takes its place.
const TAG: &str = "work";
const GROUP: &str = "vyron";

/// Shows a notification in place of the last one, or takes that one back. It
/// waits for the system: not for the thread of the window.
pub fn tell(notice: Option<&Notice>) {
    let done = match notice {
        Some(notice) => show(notice),
        None => take_back(),
    };
    // Notifications may be off: the window says it.
    if let Err(e) = done {
        tracing::debug!("the desktop is not told: {e}");
    }
}

/// The text goes in as text: nothing of it is read as a tag.
fn content(notice: &Notice) -> Result<XmlDocument> {
    let kind = ToastTemplateType::ToastText02;
    let content = ToastNotificationManager::GetTemplateContent(kind)?;
    let places = content.GetElementsByTagName(&HSTRING::from("text"))?;
    for (at, text) in [&notice.title, &notice.text].into_iter().enumerate() {
        let text = content.CreateTextNode(&HSTRING::from(text))?;
        places.Item(at as u32)?.AppendChild(&text)?;
    }
    Ok(content)
}

fn show(notice: &Notice) -> Result<()> {
    let known = format!(r"Software\Classes\AppUserModelId\{PROGRAM}");
    let known = windows_registry::CURRENT_USER.create(known)?;
    known.set_string("DisplayName", vyron_core::NAME)?;
    let toast = ToastNotification::CreateToastNotification(&content(notice)?)?;
    toast.SetTag(&HSTRING::from(TAG))?;
    toast.SetGroup(&HSTRING::from(GROUP))?;
    let program = HSTRING::from(PROGRAM);
    ToastNotificationManager::CreateToastNotifierWithId(&program)?.Show(&toast)
}

fn take_back() -> Result<()> {
    let (tag, group) = (HSTRING::from(TAG), HSTRING::from(GROUP));
    ToastNotificationManager::History()?.RemoveGroupedTagWithId(
        &tag,
        &group,
        &HSTRING::from(PROGRAM),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_holds_no_tag() {
        let notice = Notice {
            title: "a <b>&</b>".into(),
            text: "L'agent a fini".into(),
        };
        let xml = content(&notice)
            .unwrap()
            .GetXml()
            .unwrap()
            .to_string_lossy();
        assert!(xml.contains("a &lt;b&gt;&amp;&lt;/b&gt;"), "{xml}");
        assert!(xml.contains("L'agent a fini"), "{xml}");
    }
}
