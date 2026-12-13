//! Insert a Value: a UUID, the date, the time, a Unix timestamp, a colour
//! or some placeholder text, written at each caret (a new one for each).

use crate::workbench::Workbench;
use vyron_core::Strings;

/// What can be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Uuid,
    Date,
    DateTime,
    Time,
    UnixSeconds,
    UnixMillis,
    Color,
    Lorem,
    /// 1, 2, 3…: one number for each caret, in the order of the text.
    Numbers,
    /// a, b, c… z, aa, ab…: one letter for each caret.
    Letters,
}

/// Placeholder text, the classic one.
const LOREM: &str = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod \
tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud \
exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat.";

impl Value {
    /// Every value, in the order of the list.
    pub const ALL: [Value; 10] = [
        Value::Uuid,
        Value::Date,
        Value::DateTime,
        Value::Time,
        Value::UnixSeconds,
        Value::UnixMillis,
        Value::Color,
        Value::Lorem,
        Value::Numbers,
        Value::Letters,
    ];

    /// Its name in the list.
    pub fn name(self, t: &Strings) -> &'static str {
        match self {
            Value::Uuid => "UUID",
            Value::Date => t.iv_date,
            Value::DateTime => t.iv_datetime,
            Value::Time => t.iv_time,
            Value::UnixSeconds => t.iv_unix,
            Value::UnixMillis => t.iv_unix_ms,
            Value::Color => t.iv_color,
            Value::Lorem => t.iv_lorem,
            Value::Numbers => t.iv_numbers,
            Value::Letters => t.iv_letters,
        }
    }

    /// A new one, at a time of the system's zone.
    pub fn make(self, now: &jiff::ZonedDateTime) -> String {
        match self {
            Value::Uuid => crate::snippets::uuid(),
            Value::Date => now.strftime("%Y-%m-%d").to_string(),
            Value::DateTime => now.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string(),
            Value::Time => now.strftime("%H:%M:%S").to_string(),
            Value::UnixSeconds => now.timestamp().as_second().to_string(),
            Value::UnixMillis => now.timestamp().as_millisecond().to_string(),
            Value::Color => format!("#{:06x}", crate::snippets::random() & 0xff_ffff),
            Value::Lorem => LOREM.to_owned(),
            Value::Numbers => "1".to_owned(),
            Value::Letters => "a".to_owned(),
        }
    }

    /// How it looks in the list.
    pub fn shown(self, now: &jiff::ZonedDateTime) -> String {
        match self {
            Value::Numbers => "1, 2, 3…".to_owned(),
            Value::Letters => "a, b, c…".to_owned(),
            _ => self.make(now),
        }
    }
}

/// The `n`-th name in the order of the columns of a spreadsheet, from 1:
/// a, b… z, aa, ab… zz, aaa.
pub fn letters(n: u64) -> String {
    let mut n = n;
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(char::from(b'a' + (n % 26) as u8));
        n /= 26;
    }
    out.iter().rev().collect()
}

/// The time now, in the zone of the system.
pub fn now() -> jiff::ZonedDateTime {
    jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system())
}

impl Workbench {
    /// Opens the list of the values to insert.
    pub(crate) fn insert_value_pick(&mut self) {
        if self.active_document().is_some() {
            self.open_palette(crate::palette::Mode::InsertValue);
        }
    }

    /// Writes a value at each caret, a new one for each.
    pub(crate) fn insert_value(&mut self, value: Value) {
        let now = now();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        let mut n = 0u64;
        let mut next = || match value {
            Value::Numbers => {
                n += 1;
                n.to_string()
            }
            Value::Letters => {
                n += 1;
                letters(n)
            }
            _ => value.make(&now),
        };
        if d.buffer.put_each(&mut next) > 0 {
            d.view.scroll_to_caret = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_go_on_like_spreadsheet_columns() {
        let got: Vec<String> = [1, 2, 26, 27, 28, 52, 53, 702, 703].map(letters).to_vec();
        assert_eq!(got, ["a", "b", "z", "aa", "ab", "az", "ba", "zz", "aaa"]);
    }

    #[test]
    fn values_have_their_shapes() {
        let now: jiff::ZonedDateTime = "2026-12-08T14:05:09+01:00[Europe/Paris]".parse().unwrap();
        assert_eq!(Value::Date.make(&now), "2026-12-08");
        assert_eq!(Value::DateTime.make(&now), "2026-12-08T14:05:09+01:00");
        assert_eq!(Value::Time.make(&now), "14:05:09");
        assert_eq!(Value::UnixSeconds.make(&now), "1796735109");
        assert_eq!(Value::UnixMillis.make(&now), "1796735109000");
        let color = Value::Color.make(&now);
        assert!(color.starts_with('#') && color.len() == 7, "{color}");
        assert!(Value::Lorem.make(&now).starts_with("Lorem ipsum"));
        let a = Value::Uuid.make(&now);
        let b = Value::Uuid.make(&now);
        assert_ne!(a, b);
        let parts: Vec<&str> = a.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            [8, 4, 4, 4, 12]
        );
        assert!(parts[2].starts_with('4'), "version 4: {a}");
        assert!(
            matches!(&parts[3][..1], "8" | "9" | "a" | "b"),
            "variant: {a}"
        );
    }
}
