//! What the panels and tools of VYRON share: the colors and sizes of the
//! interface, its icons and buttons, the frame of a tool's window, a
//! question asked to the model, and what a tool asks of the window it lives
//! in ([`host::Host`]).

pub mod ai_job;
pub mod chrome;
pub mod code_job;
pub mod diff_view;
pub mod fake;
pub mod host;
pub mod icons;
pub mod image;
pub mod kept;
pub mod kind;
pub mod look;
pub mod modal;
pub mod spinner;
pub mod task;
pub mod tool;
pub mod unread;

/// A time as shown: `340 ms`, `12 s`.
pub fn took(t: &vyron_core::Strings, d: std::time::Duration) -> String {
    use vyron_core::i18n::fill;
    if d < std::time::Duration::from_secs(10) {
        fill(t.cp_ms, &[&d.as_millis()])
    } else {
        fill(t.cp_secs, &[&d.as_secs()])
    }
}

/// How long ago, in words.
pub fn ago(t: &vyron_core::Strings, secs: i64) -> String {
    use vyron_core::i18n::fill;
    let [now, min, hours, yesterday, days, month, months, year, years] = t.ago;
    let minutes = secs / 60;
    let d = secs / 86_400;
    match () {
        _ if secs < 60 => now.to_owned(),
        _ if minutes < 60 => fill(min, &[&minutes]),
        _ if minutes < 24 * 60 => fill(hours, &[&(minutes / 60)]),
        _ if d < 2 => yesterday.to_owned(),
        _ if d < 30 => fill(days, &[&d]),
        _ if d < 60 => month.to_owned(),
        _ if d < 365 => fill(months, &[&(d / 30)]),
        _ if d < 730 => year.to_owned(),
        _ => fill(years, &[&(d / 365)]),
    }
}

/// A size in bytes, for people.
pub fn size(bytes: u64) -> String {
    match bytes {
        b if b < 1024 => format!("{b} B"),
        b if b < 1_048_576 => format!("{:.1} KB", b as f64 / 1024.0),
        b => format!("{:.1} MB", b as f64 / 1_048_576.0),
    }
}
