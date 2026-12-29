//! What is asked before the project goes somewhere, and what is kept of it.

use super::*;
use vyron_workflow::Ended;

/// A project with a target, and a way back: what goes there is noted in
/// `there.txt`, out of the project.
fn shop() -> String {
    let told = match cfg!(windows) {
        true => r"%VYRON_TARGET% %VYRON_VERSION% %VYRON_COMMIT%>> ..\there.txt",
        false => "$VYRON_TARGET $VYRON_VERSION $VYRON_COMMIT>> ../there.txt",
    };
    format!(
        "format = 1
[[workflow]]
id = \"online\"
name = \"Put online\"
target = \"production\"
address = \"https://shop.example.com/\"
back = \"undo\"
[[workflow.step]]
id = \"send\"
name = \"Send the pages\"
run = 'echo sent {told}'
[[workflow]]
id = \"undo\"
name = \"Go back\"
[[workflow.step]]
id = \"put-back\"
run = 'echo back {told}'
"
    )
}

struct Shop {
    all: Folder,
    kept: Folder,
}

impl Shop {
    fn new(file: &str) -> Shop {
        let all = Folder::with(&[(&format!("shop/{FILE}"), file), ("shop/index.html", "one")]);
        let shop = Shop {
            all,
            kept: Folder::with(&[]),
        };
        shop.git(&["init", "-q"]);
        shop.commit("First page");
        shop.git(&["tag", "v1.0.0"]);
        shop
    }

    fn root(&self) -> PathBuf {
        self.all.0.join("shop")
    }

    fn git(&self, args: &[&str]) -> String {
        let mut git = std::process::Command::new("git");
        vyron_core::process::no_window(&mut git);
        let done = git
            .args([
                "-c",
                "user.name=Nora Petit",
                "-c",
                "user.email=nora@example.com",
            ])
            .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
            .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"])
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(done.status.success(), "{args:?}: {done:?}");
        String::from_utf8_lossy(&done.stdout).trim().to_owned()
    }

    /// Commits all there is; the commit.
    fn commit(&self, message: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn page(&self, text: &str) {
        std::fs::write(self.root().join("index.html"), text).unwrap();
    }

    fn there(&self) -> Vec<String> {
        let there = std::fs::read_to_string(self.all.0.join("there.txt")).unwrap_or_default();
        let words = |line: &str| line.split_whitespace().collect::<Vec<_>>().join(" ");
        there.lines().map(words).collect()
    }

    fn open(&self) -> Stage<WorkflowsState> {
        let mut host = Fake::on(&self.root());
        host.kept = Some(self.kept.0.clone());
        let mut stage = Stage::<WorkflowsState>::open(host);
        calms(&mut stage);
        stage
    }
}

/// Where this exact text is.
fn place(stage: &Stage<WorkflowsState>, text: &str) -> egui::Pos2 {
    let placed = stage.placed();
    let (_, at) = placed.iter().find(|(said, _)| said == text).unwrap();
    at.center()
}

/// Opens the question.
fn asks(stage: &mut Stage<WorkflowsState>) {
    stage.click("Deploy…");
    stage.wait(|p| p.view.deliver.as_ref().is_some_and(|page| !page.is_busy()));
    stage.draw();
}

/// Agrees, and waits for the end.
fn sends(stage: &mut Stage<WorkflowsState>) {
    stage.click("Deploy now");
    over(stage);
}

fn over(stage: &mut Stage<WorkflowsState>) {
    stage.wait(|p| !p.view.running() && p.view.kept.is_calm());
    stage.draw();
}

fn states(stage: &mut Stage<WorkflowsState>) -> Vec<Ended> {
    let all = &stage.view().kept.delivered;
    all.iter().map(|one| one.ended).collect()
}

#[test]
fn it_goes_once_agreed_and_what_is_in_place_is_known_after() {
    let shop = Shop::new(&shop());
    let head = shop.git(&["rev-parse", "HEAD"]);
    let mut stage = shop.open();
    stage.assert_shows(&[
        "Target: production",
        "Nothing was deployed there from this computer.",
    ]);
    // No other way to start it.
    stage.assert_hides(&["Run"]);
    asks(&mut stage);
    let short = &head[..8];
    stage.assert_shows(&[
        &format!("Deploy v1.0.0 ({short}) to \u{201c}production\u{201d}?"),
        "First page",
        "What will run: Send the pages",
    ]);
    assert!(shop.there().is_empty(), "nothing before the answer");
    sends(&mut stage);
    assert_eq!(shop.there(), [format!("sent production v1.0.0 {head}")]);
    stage.assert_shows(&[&format!("In place: v1.0.0 ({short}) · ")]);
    // Found again by another window; it is what is there already.
    let mut stage = shop.open();
    stage.assert_shows(&[&format!("In place: v1.0.0 ({short}) · ")]);
    asks(&mut stage);
    stage.assert_shows(&["It is already the version in place."]);
    // What would go is told against what is there.
    stage.click(vyron_panel::icons::CHEVRON_LEFT);
    shop.page("two");
    shop.commit("Second page");
    shop.page("three");
    asks(&mut stage);
    stage.assert_shows(&["1 commit more than what is in place:", "Second page"]);
    stage.assert_shows(&["1 file goes with changes that are in no commit"]);
    assert_eq!(shop.there().len(), 1);
}

#[test]
fn what_changed_since_the_question_does_not_go() {
    let shop = Shop::new(&shop());
    let mut stage = shop.open();
    asks(&mut stage);
    shop.page("two");
    shop.commit("Second page");
    sends(&mut stage);
    stage.wait(|p| p.view.deliver.as_ref().is_some_and(|page| !page.is_busy()));
    stage.draw();
    stage.assert_shows(&[
        "The project changed since the question: nothing went.",
        "Second page",
    ]);
    assert!(shop.there().is_empty() && states(&mut stage).is_empty());
    // Agreed to as it is now, it goes.
    sends(&mut stage);
    assert_eq!(
        (shop.there().len(), states(&mut stage)),
        (1, vec![Ended::Done])
    );
}

#[test]
fn a_file_of_workflows_that_changed_keeps_the_answer_for_nothing() {
    let shop = Shop::new(&shop());
    let mut stage = shop.open();
    asks(&mut stage);
    let other = shop_file_with(&shop, "echo sent", "echo other");
    std::fs::write(shop.root().join(FILE), other).unwrap();
    sends(&mut stage);
    stage.assert_shows(&["Deploy…"]);
    assert!(stage.view().sending.is_none() && shop.there().is_empty());
}

fn shop_file_with(shop: &Shop, old: &str, new: &str) -> String {
    let text = std::fs::read_to_string(shop.root().join(FILE)).unwrap();
    text.replace(old, new)
}

#[test]
fn the_person_goes_back_to_what_was_there() {
    let shop = Shop::new(&shop());
    let first = shop.git(&["rev-parse", "HEAD"]);
    let mut stage = shop.open();
    asks(&mut stage);
    sends(&mut stage);
    shop.page("two");
    let second = shop.commit("Second page");
    asks(&mut stage);
    sends(&mut stage);
    // The one that goes back does not start by itself: back to what?
    stage.click("Go back");
    stage.assert_shows(&["This workflow goes back: it starts from \u{201c}Deployments\u{201d}"]);
    stage.assert_hides(&["Run", "Deploy…"]);
    stage.assert_shows(&["Target: production", &format!("In place: {}", &second[..8])]);
    stage.click_at(place(&stage, "Deployments"));
    stage.draw();
    stage.assert_shows(&[&second[..8], "in place", &first[..8], "Go back to it…"]);
    let back = stage.texts();
    let back = back.iter().filter(|text| text.contains("Go back to it"));
    assert_eq!(back.count(), 1, "not to what is there already");
    stage.click("Go back to it…");
    stage.wait(|p| p.view.deliver.as_ref().is_some_and(|page| !page.is_busy()));
    stage.draw();
    stage.assert_shows(&[
        &format!(
            "Put v1.0.0 ({}) back on \u{201c}production\u{201d}?",
            &first[..8]
        ),
        "1 commit in place is not in what goes: it will be gone.",
    ]);
    // What is in the folder does not matter: it is not what goes.
    shop.page("not finished");
    stage.click("Go back to it now");
    over(&mut stage);
    let there = shop.there();
    assert_eq!(there[2], format!("back production v1.0.0 {first}"));
    let last = &stage.view().kept.delivered[0];
    assert!(last.back && last.ended == Ended::Done);
    assert_eq!(last.source.commit.as_ref(), Some(&first));
    // The older one is the same version: there is nothing to go back to.
    stage.click_at(place(&stage, "Deployments"));
    stage.draw();
    let back = stage.texts();
    let back = back.iter().filter(|text| text.contains("Go back to it"));
    assert_eq!(back.count(), 1);
}

#[test]
fn one_that_fails_leaves_a_doubt_and_is_not_gone_on_with() {
    let file = shop().replacen("run = 'echo sent", "run = 'exit 3 && echo sent", 1);
    let shop = Shop::new(&file);
    let mut stage = shop.open();
    asks(&mut stage);
    sends(&mut stage);
    assert_eq!(states(&mut stage), [Ended::Failed]);
    stage.assert_shows(&[
        "Since then, v1.0.0 (",
        "did not go to its end (failed after ",
    ]);
    // Nothing starts it but its question, whatever asks for it.
    for part in [Part::Changed, Part::All, Part::Left] {
        stage.wait(|p| {
            p.view.start(&mut p.host, part, None);
            true
        });
        assert!(!stage.view().running(), "{part:?}");
    }
    assert_eq!(states(&mut stage).len(), 1);
}

#[test]
fn what_went_is_forgotten_once_agreed() {
    let shop = Shop::new(&shop());
    let mut stage = shop.open();
    asks(&mut stage);
    sends(&mut stage);
    stage.click("Deployments");
    stage.draw();
    stage.click("Erase the history");
    stage.draw();
    stage.assert_shows(&["VYRON will not know any more what is in place."]);
    assert_eq!(states(&mut stage).len(), 1);
    let yes = stage.host().strings().aj_erase;
    stage.click(yes);
    over(&mut stage);
    assert!(states(&mut stage).is_empty());
    assert_eq!(shop.open().view().kept.delivered, []);
}

#[test]
fn a_folder_not_trusted_puts_nothing_anywhere() {
    let shop = Shop::new(&shop());
    let mut stage = shop.open();
    stage.host().held = vec![shop.root()];
    asks(&mut stage);
    stage.click("Deploy now");
    stage.draw();
    assert!(!stage.view().running() && stage.view().sending.is_none());
    assert!(shop.there().is_empty() && states(&mut stage).is_empty());
}

const PLAIN: &str = "format = 1\n\n[[workflow]]\nid = \"verify\"\nname = \"Check\"\n\n\
                     [[workflow.step]]\nid = \"a\"\nrun = \"echo a\"\n";

#[test]
fn a_delivery_ready_is_read_then_added_and_starts_nothing() {
    let (folder, mut stage) = open(&[(FILE, PLAIN), ("fly.toml", "app = \"shop\"\n")]);
    let file = folder.0.join(FILE);
    stage.click("Add a deployment…");
    // The one that the project shows first.
    stage.assert_shows(&["fly.toml is in this project", "run = \"fly deploy --yes\""]);
    stage.click("Netlify");
    stage.assert_shows(&["run = \"netlify deploy --prod\""]);
    stage.assert_hides(&["fly.toml is in this project"]);
    stage.click("Fly.io");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), PLAIN);
    stage.click(&format!("{}  Add to {FILE}", vyron_panel::icons::ADD));
    stage.draw();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.starts_with(PLAIN), "{text}");
    stage.assert_shows(&[
        "“Deploy with Fly.io” is in",
        "Target: production",
        "Deploy…",
    ]);
    assert!(!stage.view().running() && stage.view().over().is_none());
    // It can be taken back at once.
    stage.click("Undo");
    stage.draw();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), PLAIN);
}

#[test]
fn a_file_changed_meanwhile_is_shown_again_rather_than_completed() {
    let (folder, mut stage) = open(&[(FILE, PLAIN)]);
    let file = folder.0.join(FILE);
    stage.click("Add a deployment…");
    let other = PLAIN.replace("echo a", "echo b");
    std::fs::write(&file, &other).unwrap();
    stage.click(&format!("{}  Add to {FILE}", vyron_panel::icons::ADD));
    stage.draw();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), other);
    stage.assert_shows(&["echo b"]);
}

#[test]
fn a_file_written_another_way_says_that_a_person_completes_it() {
    let text = "format = 1\nworkflow = [{ id = \"verify\", name = \"Check\", \
                step = [{ id = \"a\", run = \"echo a\" }] }]\n";
    let (folder, mut stage) = open(&[(FILE, text)]);
    stage.click("Add a deployment…");
    stage.click(&format!("{}  Add to {FILE}", vyron_panel::icons::ADD));
    stage.draw();
    stage.assert_shows(&["only a person can complete"]);
    assert_eq!(std::fs::read_to_string(folder.0.join(FILE)).unwrap(), text);
}

#[test]
fn a_second_delivery_is_added_from_their_list() {
    let shop = Shop::new(&shop());
    let mut stage = shop.open();
    stage.assert_hides(&["Add a deployment…"]);
    stage.click("Deployments");
    stage.click("Add a deployment…");
    stage.click("Netlify");
    stage.assert_shows(&["target = \"production-2\""]);
}

#[test]
fn only_the_steps_of_this_system_are_announced() {
    let other = match cfg!(windows) {
        true => "linux",
        false => "windows",
    };
    let more = format!(
        "[[workflow.step]]\nid = \"else\"\nname = \"Elsewhere\"\non = [\"{other}\"]\nrun = \"echo\"\n[[workflow]]\nid = \"undo\""
    );
    let shop = Shop::new(&shop().replacen("[[workflow]]\nid = \"undo\"", &more, 1));
    let mut stage = shop.open();
    asks(&mut stage);
    stage.assert_shows(&["What will run: Send the pages"]);
    stage.assert_hides(&["Elsewhere"]);
}

#[test]
fn many_workflows_never_go_under_the_buttons() {
    let mut text = String::from("format = 1\n");
    for n in 1..9 {
        text.push_str(&format!(
            "[[workflow]]\nid = \"w{n}\"\nname = \"A long name of workflow {n}\"\n\
             [[workflow.step]]\nid = \"a\"\nrun = \"echo a\"\n"
        ));
    }
    let (_folder, mut stage) = open(&[(FILE, &text)]);
    let placed = stage.placed();
    let find = |name: &str| placed.iter().find(|(text, _)| text == name).unwrap().1;
    let button = find("Open the file");
    for n in 1..9 {
        let name = find(&format!("A long name of workflow {n}"));
        assert!(
            !name.intersects(button) && name.right() < 1120.0,
            "{n}: {name:?}"
        );
    }
    stage.click("A long name of workflow 8");
    stage.draw();
    assert_eq!(stage.view().chosen.as_deref(), Some("w8"));
}
