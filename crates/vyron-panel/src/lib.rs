//! What the panels and tools of VYRON share: the colors and sizes of the
//! interface, its icons and buttons, the frame of a tool's window, a
//! question asked to the model, and what a tool asks of the window it lives
//! in ([`host::Host`]).

pub mod ai_job;
pub mod chrome;
pub mod host;
pub mod icons;
pub mod kind;
pub mod look;
pub mod modal;
pub mod spinner;

/// A time as shown: `340 ms`, `12 s`.
pub fn took(t: &vyron_core::Strings, d: std::time::Duration) -> String {
    use vyron_core::i18n::fill;
    if d < std::time::Duration::from_secs(10) {
        fill(t.cp_ms, &[&d.as_millis()])
    } else {
        fill(t.cp_secs, &[&d.as_secs()])
    }
}
