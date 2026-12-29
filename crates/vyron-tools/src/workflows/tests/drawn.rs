//! The steps of a workflow drawn: where each is, and what its card says.

use super::*;
use vyron_workflow::{Aside, Found, Lack, Unkept};

const SHOP: &str = "\
format = 1

[[workflow]]
id = \"shop\"
name = \"Shop\"

[[workflow.step]]
id = \"build\"
name = \"Build\"
run = \"echo built\"

[[workflow.step]]
id = \"unit\"
name = \"Small tests\"
needs = [\"build\"]
limit = \"2m\"
run = \"echo tested\"

[[workflow.step]]
id = \"look\"
name = \"Look for keys\"
needs = [\"build\"]
check = \"secrets\"

[[workflow.step]]
id = \"ship\"
name = \"Ship\"
needs = [\"unit\", \"look\"]
ask = \"Send it to everyone?\"
run = \"echo sent\"

[[workflow.step]]
id = \"warn\"
name = \"Say it broke\"
needs = [\"ship\"]
when = \"failed\"
run = \"echo broken\"
";

/// Where the name of a step is; the highest, for the one shown under the
/// drawing too.
fn at(stage: &Stage<WorkflowsState>, name: &str) -> egui::Rect {
    let placed = stage.placed().into_iter();
    let its = placed.filter(|(said, _)| said == name).map(|(_, at)| at);
    its.min_by(|a, b| a.top().total_cmp(&b.top())).unwrap()
}

#[test]
fn the_steps_are_drawn_in_the_order_they_wait_for_each_other() {
    let (_folder, mut stage) = open(&[(FILE, SHOP)]);
    let build = at(&stage, "Build");
    let [unit, look] = ["Small tests", "Look for keys"].map(|name| at(&stage, name));
    let ship = at(&stage, "Ship");
    assert!(build.right() < unit.left() && unit.right() < ship.left());
    assert_eq!(unit.left(), look.left(), "both at the same time");
    assert!(unit.bottom() < look.top());
    stage.assert_shows(&["asks for your agreement"]);
    // What a card has no room for is under the drawing.
    stage.click("Small tests");
    stage.draw();
    stage.assert_shows(&["at most 2 min"]);
    // In a list, one under the other; and back.
    stage.click("See as a list");
    stage.draw();
    let [unit, look] = ["Small tests", "Look for keys"].map(|name| at(&stage, name));
    assert_eq!(at(&stage, "Build").left(), look.left());
    assert!(unit.bottom() < look.top());
    stage.click("See the drawing");
    stage.draw();
    assert!(at(&stage, "Build").right() < at(&stage, "Ship").left());
}

#[test]
fn it_goes_forward_and_asks_in_its_drawing() {
    let (_folder, mut stage) = open(&[(FILE, SHOP)]);
    run(&mut stage);
    stage.wait(|p| p.view.going.as_ref().unwrap().steps[3].asks);
    stage.draw();
    stage.assert_shows(&["waits for your agreement", "Send it to everyone?"]);
    stage.click(&format!("{}  Agree", vyron_panel::icons::CHECK));
    stage.wait(|p| p.view.over().is_some());
    stage.draw();
    stage.assert_shows(&["left aside: nothing failed before it"]);
    stage.assert_hides(&["Send it to everyone?"]);
}

/// Each way to be, to run and to end is in words, whole under the drawing
/// and on its card: a colour alone says nothing to everyone.
#[test]
fn every_state_is_readable() {
    let (_folder, mut stage) = open(&[(FILE, &one("echo a"))]);
    let left = |how: How| Shown {
        left: Some(Left {
            id: None,
            how,
            took: Duration::from_secs(3),
            tries: 1,
            seen: vyron_workflow::Seen::Nothing,
            kept: None,
        }),
        ..Shown::default()
    };
    let long = PathBuf::from("dist/a very long name of a file that nobody would ever read.zip");
    let mut all: Vec<Shown> = [
        How::Passed,
        How::Unchanged(1_798_000_000),
        How::Failed(Some(4)),
        How::Failed(None),
        How::Found(Vec::<Found>::new(), 3),
        How::NotAll,
        How::Unkept(Unkept::Unread(long)),
        How::NoWall(Lack::System),
        How::NoWall(Lack::Kernel),
        How::NoWallThere,
        How::NotStarted("no such program".to_owned()),
        How::Lost,
        How::TimedOut(Duration::from_secs(120)),
        How::Stopped,
        How::Refused,
        How::NoKey("SHOP_KEY".to_owned()),
        How::Skipped(0),
        How::Aside(Aside::Elsewhere),
        How::Aside(Aside::NoFailure),
    ]
    .into_iter()
    .map(left)
    .collect();
    all.push(Shown {
        interrupted: true,
        ..Shown::default()
    });
    all.push(Shown {
        asks: true,
        ..Shown::default()
    });
    all.push(Shown {
        started: Some(Instant::now()),
        ..Shown::default()
    });
    let mut words = std::collections::BTreeSet::new();
    for shown in all {
        let workflow = stage.view().workflow().unwrap().clone();
        let colors = Palette::of(&vyron_settings::ThemeSet::built_in().all()[0]);
        let (_, state) = view::stands(Some(&shown), None, stage.host().strings(), &colors);
        let (state, _) = state.expect("it is said");
        assert!(words.insert(state.clone()), "{state} is said twice");
        stage.view().going = Some(Going {
            workflow,
            steps: vec![shown],
            started: Instant::now(),
            task: None,
            over: None,
            left: None,
            answers: Answers::default(),
            not: None,
        });
        stage.draw();
        let start: String = state.chars().take(9).collect();
        let said = stage.texts();
        let said = said.iter().filter(|text| text.starts_with(&start));
        assert_eq!(said.count(), 2, "{state}: on its card, and under");
    }
}
