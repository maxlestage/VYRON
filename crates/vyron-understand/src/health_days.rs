//! The health of the project day after day: the score of each day the
//! project was open, what it was made of, and the files that change most.
//! From them, the curve of the last [`SHOWN_DAYS`] days, and the hot spots
//! that get worse. All of it stays on this computer.

use crate::health::{Health, Kind};
use crate::lines::{self, Line};
use jiff::ToSpan;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use vyron_filesystem::projects::Project;

/// The days the curve shows.
pub const SHOWN_DAYS: i32 = 90;
/// The most days kept: more than are shown, so that a clock set wrong for
/// a while forgets nothing.
const MOST_DAYS: usize = 120;
/// How long ago the day compared with today is…
const COMPARED_WITH: i32 = 30;
/// … or, when the project was not known yet, at least this long ago.
const AT_LEAST: i32 = 7;
/// The hot spots kept for a day.
pub const MOST_SPOTS: usize = 50;
/// A file changed less often than that in 90 days is not a hot spot.
const HOT_COMMITS: usize = 5;
/// Nor one with fewer lines.
const HOT_LINES: usize = 100;

/// A file that changes, one day.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Spot {
    /// The file, relative to the project, with `/`.
    pub file: String,
    /// The commits that changed it in the 90 days before.
    pub commits: usize,
    /// Its lines.
    pub lines: usize,
    /// The people still around who wrote in it.
    pub authors: usize,
}

/// The health of a project, one day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Day {
    /// The day, where the project was open.
    #[serde(with = "iso")]
    pub day: Date,
    /// Its score, from 0 to 100.
    pub score: u8,
    /// What took points, and how many things it was about.
    pub steps: Vec<(Kind, usize)>,
    /// The files that change most.
    pub spots: Vec<Spot>,
    /// Those that were getting worse.
    #[serde(default)]
    pub worse: Vec<String>,
}

mod iso {
    use jiff::civil::Date;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(day: &Date, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(day)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Date, D::Error> {
        String::deserialize(d)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

/// Today, where this computer is.
pub fn today() -> Date {
    crate::journal::date_of(
        jiff::Timestamp::now().as_second(),
        &jiff::tz::TimeZone::system(),
    )
}

/// How many days `from` is before `to`.
pub fn days_between(from: Date, to: Date) -> i32 {
    from.until(to).map_or(0, |s| s.get_days())
}

impl Day {
    /// The day of a health just read.
    pub fn of(day: Date, health: &Health) -> Day {
        Day {
            day,
            score: health.score,
            steps: health.steps.iter().map(|s| (s.kind, s.count)).collect(),
            spots: health.spots.clone(),
            worse: Vec::new(),
        }
    }
}

/// A hot spot that gets worse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worse {
    /// As it was.
    pub before: Spot,
    /// As it is.
    pub now: Spot,
}

impl Worse {
    /// Whether it changes clearly more often: a quarter more commits, and
    /// three at least.
    pub fn busier(&self) -> bool {
        let (before, now) = (self.before.commits, self.now.commits);
        now >= before + 3 && now * 4 >= before * 5
    }

    /// Whether it is clearly bigger: a tenth more lines, and thirty at least.
    pub fn bigger(&self) -> bool {
        let (before, now) = (self.before.lines, self.now.lines);
        now >= before + 30 && now * 10 >= before * 11
    }

    /// Whether fewer people who wrote in it are still around.
    pub fn lonelier(&self) -> bool {
        self.now.authors < self.before.authors
    }

    /// Whether it gets worse: two of the three signs. One alone is the
    /// life of any file.
    fn real(&self) -> bool {
        let signs = [self.busier(), self.bigger(), self.lonelier()];
        self.now.commits >= HOT_COMMITS
            && self.now.lines >= HOT_LINES
            && signs.iter().filter(|s| **s).count() >= 2
    }
}

/// The day to compare `today` with, among days in order: the last one at
/// least a month ago; for a project known for less, its first day, when it
/// is a week ago.
fn compared<'a>(days: impl DoubleEndedIterator<Item = &'a Day>, today: Date) -> Option<&'a Day> {
    let mut first = None;
    for d in days.rev() {
        let ago = days_between(d.day, today);
        if ago > SHOWN_DAYS {
            break;
        }
        if ago >= AT_LEAST {
            first = Some(d);
        }
        if ago >= COMPARED_WITH {
            break;
        }
    }
    first
}

/// What the days say.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Trend {
    /// The days shown, oldest first; the last may be today.
    pub days: Vec<Day>,
    /// The change of the score since a day about a month ago.
    pub since: Option<(Date, i32)>,
    /// The hot spots that get worse, those changed most first, and the day
    /// they are compared with.
    pub worse: Vec<Worse>,
    /// That day.
    pub worse_since: Option<Date>,
    /// The files that were not getting worse the days before.
    pub news: Vec<String>,
}

impl Trend {
    /// The day to keep before its news is told: closed or left meanwhile,
    /// the project still has it to tell.
    pub fn untold(&self) -> Option<Day> {
        let mut day = self.days.last()?.clone();
        day.worse.retain(|f| !self.news.contains(f));
        Some(day)
    }
}

/// Reads the days before `today`, in order, and `now`, the health of
/// today; none when it was read in part only.
pub fn trend(before: &[Day], today: Date, now: Option<&Health>) -> Trend {
    let past = || {
        before
            .iter()
            .filter(|d| (1..=SHOWN_DAYS).contains(&days_between(d.day, today)))
    };
    let mut out = Trend::default();
    if let Some(h) = now {
        out.since =
            compared(past(), today).map(|d| (d.day, i32::from(h.score) - i32::from(d.score)));
        // A day without Git knew no hot spot.
        if let Some(d) = compared(past().filter(|d| !d.spots.is_empty()), today) {
            out.worse = h
                .spots
                .iter()
                .filter_map(|now| {
                    let before = d.spots.iter().find(|s| s.file == now.file)?;
                    Some(Worse {
                        before: before.clone(),
                        now: now.clone(),
                    })
                })
                .filter(Worse::real)
                .collect();
            out.worse
                .sort_by_key(|w| std::cmp::Reverse((w.now.commits, w.now.lines)));
            out.worse_since = Some(d.day);
        }
        // Today counts too: said this morning, not said again tonight.
        let told = |file: &String| {
            before
                .iter()
                .filter(|d| (0..=COMPARED_WITH).contains(&days_between(d.day, today)))
                .any(|d| d.worse.contains(file))
        };
        out.news = out
            .worse
            .iter()
            .map(|w| w.now.file.clone())
            .filter(|f| !told(f))
            .collect();
    }
    out.days = past().cloned().collect();
    match now {
        Some(h) => out.days.push(Day {
            worse: out.worse.iter().map(|w| w.now.file.clone()).collect(),
            ..Day::of(today, h)
        }),
        None => out
            .days
            .extend(before.iter().filter(|d| d.day == today).cloned()),
    }
    out
}

/// The days of a project, kept in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Days {
    /// The file, a day in each line.
    pub file: PathBuf,
}

impl Days {
    /// Those of a project, in a folder of VYRON.
    pub fn of_project(dir: &Path, project: &Project) -> Days {
        Days {
            file: project.file(dir, ".jsonl"),
        }
    }

    /// Those an older VYRON kept of the folder `root`.
    pub fn of(dir: &Path, root: &Path) -> Days {
        Days {
            file: dir.join(crate::kept_name(root, "jsonl")),
        }
    }

    /// The days kept, oldest first.
    pub fn read(&self) -> std::io::Result<Vec<Day>> {
        let lines = lines::read(&self.file)?;
        let mut days: Vec<Day> = lines.into_iter().filter_map(|line| line.says).collect();
        days.sort_by_key(|d| d.day);
        Ok(days)
    }

    /// Keeps a day, in the place of what was read before in the same day.
    pub fn keep(&self, day: &Day) -> std::io::Result<()> {
        // A file that cannot be read is left alone, not started again.
        let mut days = lines::read::<Day>(&self.file)?;
        days.retain(|line| line.says.as_ref().is_none_or(|d| d.day != day.day));
        // They are in order; a line that is not understood stays in its place.
        let later = |line: &Line<Day>| line.says.as_ref().is_some_and(|d| d.day > day.day);
        let at = days.iter().position(later).unwrap_or(days.len());
        days.insert(at, Line::new(day.clone())?);
        lines::write(&self.file, &days, MOST_DAYS)
    }
}

/// The day `ago` days before `day`.
pub fn before(day: Date, ago: i32) -> Date {
    day.checked_sub(ago.days()).unwrap_or(day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::health::Step;

    const TODAY: Date = jiff::civil::date(2026, 12, 23);

    fn spot(file: &str, commits: usize, lines: usize, authors: usize) -> Spot {
        Spot {
            file: file.into(),
            commits,
            lines,
            authors,
        }
    }

    fn day(ago: i32, score: u8, spots: Vec<Spot>) -> Day {
        Day {
            day: before(TODAY, ago),
            score,
            steps: Vec::new(),
            spots,
            worse: Vec::new(),
        }
    }

    fn health(score: u8, spots: Vec<Spot>) -> Health {
        Health {
            score,
            spots,
            in_git: true,
            ..Health::default()
        }
    }

    #[test]
    fn a_hot_spot_gets_worse_with_two_signs_of_three() {
        let before = spot("src/cart.rs", 12, 400, 3);
        let is = |commits, lines, authors| {
            let h = health(80, vec![spot("src/cart.rs", commits, lines, authors)]);
            let t = trend(&[day(30, 90, vec![before.clone()])], TODAY, Some(&h));
            t.worse.len() == 1
        };
        assert!(is(15, 440, 3), "busier and bigger");
        assert!(is(15, 400, 2), "busier, and someone left");
        assert!(is(12, 440, 2), "bigger, and someone left");
        assert!(is(20, 800, 1));
        // One sign is not enough, nor a change too small to matter.
        assert!(!is(30, 400, 3));
        assert!(!is(12, 900, 3));
        assert!(!is(12, 400, 1));
        assert!(!is(14, 440, 3), "two more commits");
        assert!(!is(15, 439, 3), "less than a tenth more");
        // A file that hardly changes, or a small one, is not a hot spot.
        let quiet = |a: Spot, b: Spot| {
            let t = trend(&[day(30, 90, vec![a])], TODAY, Some(&health(80, vec![b])));
            assert!(t.worse.is_empty(), "{:?}", t.worse);
        };
        quiet(spot("a.rs", 1, 400, 3), spot("a.rs", 4, 900, 1));
        quiet(spot("a.rs", 5, 40, 3), spot("a.rs", 12, 90, 1));
        // Nor one nobody knew before.
        quiet(spot("b.rs", 5, 400, 3), spot("a.rs", 12, 900, 1));
    }

    #[test]
    fn today_is_compared_with_a_month_ago_or_the_first_day() {
        let since = |agos: &[i32]| {
            let days: Vec<Day> = agos.iter().map(|&a| day(a, 50, Vec::new())).collect();
            trend(&days, TODAY, Some(&health(62, Vec::new())))
                .since
                .map(|(d, change)| {
                    assert_eq!(change, 12);
                    days_between(d, TODAY)
                })
        };
        assert_eq!(since(&[80, 45, 31, 12, 1]), Some(31));
        assert_eq!(since(&[80, 30, 12]), Some(30));
        assert_eq!(since(&[20, 12, 1]), Some(20));
        assert_eq!(since(&[7]), Some(7));
        // Too soon to say, or too long ago.
        assert_eq!(since(&[6, 1]), None);
        assert_eq!(since(&[91]), None);
        assert_eq!(since(&[]), None);
        // With nothing in between, the last day known.
        assert_eq!(since(&[85, 3]), Some(85));
    }

    #[test]
    fn a_file_is_said_once_not_every_day() {
        let old = day(40, 90, vec![spot("src/cart.rs", 12, 400, 3)]);
        let h = health(80, vec![spot("src/cart.rs", 20, 800, 1)]);
        let first = trend(std::slice::from_ref(&old), TODAY, Some(&h));
        assert_eq!(first.news, ["src/cart.rs"]);
        assert_eq!(first.worse_since, Some(before(TODAY, 40)));
        let kept = first.days.last().unwrap().clone();
        assert_eq!(kept.worse, ["src/cart.rs"]);

        // Later the same day, then the next day: still worse, no news.
        let days = [old, kept];
        for d in [TODAY, before(TODAY, -1)] {
            let again = trend(&days, d, Some(&h));
            assert_eq!(again.worse.len(), 1);
            assert!(again.news.is_empty(), "{:?}", again.news);
        }
    }

    #[test]
    fn a_reading_in_part_compares_nothing_and_a_day_without_git_neither() {
        let days = [
            day(60, 90, vec![spot("src/cart.rs", 12, 400, 3)]),
            day(35, 97, Vec::new()),
            day(0, 70, Vec::new()),
        ];
        let part = trend(&days, TODAY, None);
        assert_eq!((part.since, part.worse.len()), (None, 0));
        assert_eq!(part.days.len(), 3, "what was kept is shown");
        // The hot spots are compared with the last day that knew them.
        let h = health(80, vec![spot("src/cart.rs", 20, 800, 1)]);
        let t = trend(&days, TODAY, Some(&h));
        assert_eq!(t.worse_since, Some(before(TODAY, 60)));
        assert_eq!(t.since, Some((before(TODAY, 35), -17)));
        assert_eq!(t.days.len(), 3, "today once");
        assert_eq!(t.days[2].score, 80);
    }

    #[test]
    fn the_days_are_kept_one_a_day_and_nothing_is_lost() {
        let dir = std::env::temp_dir().join(format!("vyron-health-days-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let days = Days::of(&dir, Path::new("/work/shop"));
        assert_eq!(days.read().unwrap(), []);
        let mut h = health(75, vec![spot("src/cart.rs", 12, 400, 3)]);
        h.steps = vec![Step {
            kind: Kind::Secrets,
            count: 2,
            items: Vec::new(),
        }];
        let one = Day::of(TODAY, &h);
        assert_eq!(one.steps, [(Kind::Secrets, 2)]);
        days.keep(&day(3, 60, Vec::new())).unwrap();
        days.keep(&day(0, 50, Vec::new())).unwrap();
        days.keep(&one).unwrap();
        assert_eq!(days.read().unwrap(), [day(3, 60, Vec::new()), one.clone()]);

        // A line cut short does not hide the others.
        let text = std::fs::read_to_string(&days.file).unwrap();
        assert!(text.contains("\"2026-12-23\""), "{text}");
        std::fs::write(&days.file, format!("{{\"day\":\"20\n{text}")).unwrap();
        assert_eq!(days.read().unwrap().len(), 2);

        // The clock set in 2099 for a day: the past stays, and is shown.
        days.keep(&day(-26_000, 10, Vec::new())).unwrap();
        let all = days.read().unwrap();
        assert_eq!(all.len(), 3);
        let t = trend(&all, TODAY, Some(&h));
        assert_eq!(t.days.len(), 2, "tomorrow is not shown");

        // The oldest go beyond what is kept.
        for ago in 0..200 {
            days.keep(&day(ago, 10, Vec::new())).unwrap();
        }
        assert_eq!(days.read().unwrap().len(), MOST_DAYS);
        let text = std::fs::read_to_string(&days.file).unwrap();
        assert!(text.starts_with("{\"day\":\"20\n"), "the cut line stays");

        // A file that cannot be read is not written over.
        std::fs::write(&days.file, [0xff, 0xfe, 0x00]).unwrap();
        assert!(days.keep(&one).is_err());
        assert_eq!(std::fs::read(&days.file).unwrap(), [0xff, 0xfe, 0x00]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
