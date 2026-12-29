use super::*;
use crate::history::Book;
use crate::print::Print;
use crate::run::{Left, Over, Said};
use std::path::PathBuf;

/// The runs of a workflow, kept for true, in a folder of their own.
struct Runs(PathBuf, String);

impl Drop for Runs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn secs(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

fn left(how: How, took: u64) -> Left {
    Left {
        took: secs(took),
        tries: 1,
        ..Left::nothing(how)
    }
}

/// It passed, in so many seconds.
fn ok(took: u64) -> Left {
    left(How::Passed, took)
}

fn failed(took: u64) -> Left {
    left(How::Failed(Some(1)), took)
}

/// The same on these files.
fn on(files: &str, left: Left) -> Left {
    Left {
        seen: Seen::Print(Print {
            read: files.to_owned(),
            made: String::new(),
        }),
        ..left
    }
}

fn tried(tries: u32, left: Left) -> Left {
    Left { tries, ..left }
}

impl Runs {
    /// Of these steps, written as they are in the file.
    fn new(name: &str, steps: &str) -> Runs {
        let folder = format!("vyron-learnt-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let text = format!("format = 1\n[[workflow]]\nid = \"all\"\nat_once = 4\n{steps}");
        Runs(folder, text)
    }

    fn workflow(&self) -> Workflow {
        let all = crate::read(&self.1, &[]);
        all.unwrap_or_else(|faults| panic!("{faults:?}")).remove(0)
    }

    /// One more run, whose steps ended so.
    fn more(&self, ends: Vec<Left>) {
        let book = Book::new(self.0.clone());
        // Their files are named after the time.
        std::thread::sleep(Duration::from_millis(2));
        let mut pen = book.start(&self.workflow()).unwrap();
        let broken = ends
            .iter()
            .position(|left| !matches!(left.how, How::Passed | How::Unchanged(_)));
        for (at, left) in ends.iter().enumerate() {
            pen.hear(&Said::Starts(at));
            pen.hear(&Said::Ends(at, left.clone()));
        }
        let mut over = Over {
            took: ends.iter().map(|left| left.took).sum(),
            steps: ends,
            broken,
        };
        pen.over(&mut over).unwrap();
    }

    fn learnt(&self) -> Learnt {
        let runs = Book::new(self.0.clone()).all();
        Learnt::of(&runs, &self.workflow(), &self.1)
    }

    /// What they say, by the names of the steps.
    fn says(&self) -> Vec<(String, What)> {
        let workflow = self.workflow();
        let lessons = self.learnt().lessons.into_iter();
        lessons
            .map(|lesson| (workflow.steps[lesson.step].id.clone(), lesson.what))
            .collect()
    }
}

fn step(id: &str, more: &str) -> String {
    format!("[[workflow.step]]\nid = \"{id}\"\nrun = \"do {id}\"\n{more}\n")
}

#[test]
fn the_time_a_workflow_takes_is_that_of_its_steps_in_their_order() {
    let text = [
        step("a", ""),
        step("b", ""),
        step("c", "needs = [\"a\"]"),
        step("last", "needs = [\"b\", \"c\"]"),
        step("sorry", "when = \"failed\""),
    ];
    let runs = Runs::new("whole", &text.concat());
    for _ in 0..2 {
        runs.more(vec![ok(10), ok(20), ok(50), ok(5)]);
    }
    let workflow = runs.workflow();
    assert_eq!(
        runs.learnt().whole(&workflow),
        None,
        "twice says too little"
    );
    runs.more(vec![ok(10), ok(20), ok(50), ok(5)]);
    let learnt = runs.learnt();
    // `b` and `c` go together.
    assert_eq!(learnt.whole(&workflow), Some(secs(10 + 50 + 5)));
    let now = |now: [Now; 5]| learnt.left(&workflow, &now);
    let (w, o) = (Now::Waits, Now::Over);
    let r = |since| Now::Runs(secs(since));
    assert_eq!(now([r(4), w, w, w, w]), Some(secs(61)));
    assert_eq!(now([o, r(1), r(1), w, w]), Some(secs(54)));
    assert_eq!(now([o, o, r(90), w, w]), Some(secs(5)), "late already");
    assert_eq!(now([o, o, o, o, o]), Some(Duration::ZERO));
}

#[test]
fn a_step_that_never_passed_takes_its_time_too() {
    let runs = Runs::new("never", &[step("a", ""), step("b", "")].concat());
    for _ in 0..3 {
        runs.more(vec![ok(10), failed(4)]);
    }
    let learnt = runs.learnt();
    assert_eq!(
        learnt.steps[1], None,
        "how long it takes to pass, no one knows"
    );
    assert_eq!(learnt.whole(&runs.workflow()), Some(secs(14)));
}

#[test]
fn no_more_steps_go_together_than_the_file_lets() {
    let needs: [&[usize]; 3] = [&[], &[], &[]];
    let times = [Some(secs(10)); 3];
    let none = [false; 3];
    assert_eq!(lasts(&needs, &times, &none, 3), secs(10));
    assert_eq!(lasts(&needs, &times, &none, 2), secs(20));
    assert_eq!(lasts(&needs, &times, &none, 1), secs(30));
}

#[test]
fn a_step_takes_too_long_far_past_its_longest_time_only() {
    let runs = Runs::new("long", &step("a", ""));
    for took in [20, 100, 22, 21, 24, 20] {
        runs.more(vec![ok(took)]);
    }
    let usual = runs.learnt().steps[0].unwrap();
    assert_eq!((usual.most, usual.longest), (secs(22), secs(100)));
    assert!(!usual.is_passed_by(secs(150)));
    assert!(usual.is_passed_by(secs(201)));
    // Something short is not told late for a few seconds.
    let short = Usual {
        most: secs(1),
        longest: secs(2),
    };
    assert!(!short.is_passed_by(secs(11)));
}

#[test]
fn what_was_not_done_again_counts_in_the_whole_but_not_in_the_step() {
    let runs = Runs::new("unchanged", &step("a", "files = [\"src\"]"));
    for _ in 0..3 {
        runs.more(vec![ok(60)]);
    }
    for _ in 0..5 {
        runs.more(vec![left(How::Unchanged(1), 0)]);
    }
    let learnt = runs.learnt();
    assert_eq!(learnt.steps[0].unwrap().most, secs(60));
    assert_eq!(learnt.whole(&runs.workflow()), Some(Duration::ZERO));
}

#[test]
fn two_steps_in_a_line_by_chance_could_go_together() {
    let lines = |more: &str| [step("lint", ""), step("test", more)].concat();
    let runs = Runs::new("alongside", &lines(""));
    for _ in 0..3 {
        runs.more(vec![ok(60), ok(90)]);
    }
    let learnt = runs.learnt();
    let [lesson] = &learnt.lessons[..] else {
        panic!("{:?}", learnt.lessons);
    };
    assert_eq!(
        (lesson.step, &lesson.what),
        (1, &What::Alongside(0, secs(60)))
    );
    // What it proposes is what it says.
    let better = lesson.better.clone().unwrap();
    let put = crate::Change::Put("test".into(), better);
    let text = crate::change(&runs.1, "all", put, &[]).unwrap().text;
    let after = crate::read(&text, &[]).unwrap().remove(0);
    assert_eq!(learnt.whole(&after), Some(secs(90)));

    // The person said it, or something else says why.
    let first = |more: &str| [step("lint", more), step("test", "")].concat();
    for (name, text) in [
        ("said", lines("needs = [\"lint\"]")),
        ("asked", lines("ask = \"Sure?\"")),
        ("always", lines("when = \"always\"")),
        ("made", first("files = [\"src\"]\nmakes = [\"out\"]")),
        ("kept", first("keep = [\"out\"]")),
    ] {
        let runs = Runs::new(name, &text);
        for _ in 0..3 {
            runs.more(vec![ok(60), ok(90)]);
        }
        assert_eq!(runs.says(), [], "{name}");
    }
}

#[test]
fn a_few_seconds_are_not_worth_a_word() {
    let runs = Runs::new("worth", &[step("a", ""), step("b", "")].concat());
    for _ in 0..8 {
        runs.more(vec![ok(9), ok(9)]);
    }
    assert_eq!(runs.says(), []);
    let runs = Runs::new("part", &[step("a", ""), step("b", "")].concat());
    for _ in 0..4 {
        runs.more(vec![ok(12), ok(600)]);
    }
    assert_eq!(runs.says(), [], "12 seconds of ten minutes");
}

#[test]
fn a_long_step_done_each_time_does_not_say_what_it_reads() {
    for (name, more, says) in [
        ("always1", "", true),
        ("always2", "files = [\"src\"]", false),
        ("always3", "tries = 3", false),
        ("always4", "keys = [\"KEY\"]", false),
        ("always5", "writes = [\"out\"]\ninternet = true", false),
        ("always6", "writes = [\"out\"]", true),
    ] {
        let runs = Runs::new(name, &step("a", more));
        for _ in 0..4 {
            runs.more(vec![ok(60)]);
        }
        assert_eq!(runs.says(), [], "{name}: four times are few");
        runs.more(vec![ok(60)]);
        let told = [("a".to_owned(), What::Always(secs(60)))];
        assert_eq!(runs.says(), if says { &told[..] } else { &[] }, "{name}");
    }
}

#[test]
fn a_step_that_passes_and_fails_on_the_same_files_is_unsteady() {
    let runs = Runs::new("unsteady", &step("a", "files = [\"src\"]"));
    runs.more(vec![on("one", ok(1))]);
    runs.more(vec![on("two", failed(1))]);
    assert_eq!(runs.says(), [], "other files, another end");
    runs.more(vec![on("two", ok(1))]);
    assert_eq!(runs.says(), [("a".to_owned(), What::Unsteady)]);
}

#[test]
fn trying_again_helps_or_does_not() {
    let runs = Runs::new("again", &step("a", "tries = 3"));
    for _ in 0..3 {
        runs.more(vec![tried(3, failed(1))]);
    }
    let learnt = runs.learnt();
    let vain = learnt
        .lessons
        .iter()
        .find(|l| l.what == What::TriedInVain(3));
    assert_eq!(vain.unwrap().better.as_ref().unwrap().tries, 1);
    for _ in 0..2 {
        runs.more(vec![tried(2, ok(1))]);
    }
    let says: Vec<What> = runs.says().into_iter().map(|(_, what)| what).collect();
    assert_eq!(says, [What::Again(2, 5), What::Breaks(3, 5)]);
}

#[test]
fn a_limit_that_is_too_short_or_is_missing_is_told() {
    let runs = Runs::new("short", &step("a", "limit = \"2m\""));
    for left in [ok(100), ok(110), ok(105)] {
        runs.more(vec![left]);
    }
    for _ in 0..2 {
        runs.more(vec![left(How::TimedOut(secs(120)), 120)]);
    }
    let lesson = runs.learnt().lessons.remove(0);
    assert_eq!(lesson.what, What::ShortOfTime(2));
    assert_eq!(lesson.better.unwrap().limit, "4m");

    let runs = Runs::new("endless", &step("a", ""));
    for _ in 0..3 {
        runs.more(vec![ok(30)]);
    }
    runs.more(vec![left(How::Stopped, 45)]);
    assert_eq!(runs.says(), [], "the person changed their mind");
    runs.more(vec![left(How::Stopped, 3_000)]);
    let lesson = runs.learnt().lessons.remove(0);
    assert_eq!(lesson.what, What::Endless);
    assert_eq!(lesson.better.unwrap().limit, "2m");
}

#[test]
fn what_stops_the_workflow_often_is_told() {
    let runs = Runs::new("breaks", &step("a", ""));
    for _ in 0..3 {
        runs.more(vec![failed(1)]);
    }
    assert_eq!(runs.says(), [("a".to_owned(), What::Breaks(3, 3))]);
    for _ in 0..10 {
        runs.more(vec![ok(1)]);
    }
    assert_eq!(runs.says(), [], "three times out of thirteen");
}

#[test]
fn a_step_that_does_something_else_now_starts_afresh() {
    let mut runs = Runs::new("afresh", &step("a", ""));
    for _ in 0..3 {
        runs.more(vec![ok(60)]);
    }
    assert!(runs.learnt().steps[0].is_some());
    runs.1 = runs.1.replace("do a", "do more");
    assert_eq!(runs.learnt().steps[0], None);
    // Its name or its limits are not what it does.
    runs.1 = runs.1.replace("do more", "do a") + "name = \"First\"\nlimit = \"9m\"\n";
    assert!(runs.learnt().steps[0].is_some());
}

#[test]
fn a_time_is_written_as_the_file_reads_it() {
    for (time, said) in [(1, "1m"), (61, "2m"), (3_600, "1h"), (5_400, "90m")] {
        assert_eq!(written_time(secs(time)), said);
    }
}
