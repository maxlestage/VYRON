use super::super::GraphState;
use super::*;
use crate::stage::{Folder, Stage};
use std::process::Command;
use vyron_panel::fake::Fake;

fn git(folder: &Folder, args: &[&str]) {
    let mut command = Command::new("git");
    vyron_core::process::no_window(&mut command);
    let command = command.current_dir(&folder.0);
    let command = command.args(["-c", "user.name=Nora Petit"]);
    let command = command.args(["-c", "user.email=nora@example.com"]);
    let command = command.args(["-c", "commit.gpgsign=false"]);
    let out = command.args(args).output().expect("git runs");
    assert!(out.status.success(), "{out:?}");
}

/// The cart and the clients use each other in a circle.
const SHOP: [(&str, &str); 4] = [
    (
        "cart/total.py",
        "import clients.discount\nimport clients.address\n",
    ),
    ("cart/lines.py", "import clients.discount\n"),
    ("clients/discount.py", ""),
    ("clients/address.py", "import cart.lines\n"),
];

fn open(host: Fake) -> Stage<GraphState> {
    let mut stage = Stage::<GraphState>::open(host);
    stage.wait(|p| p.view.layout.is_some() && !p.view.is_busy());
    stage.click("Architecture");
    calms(&mut stage);
    stage
}

fn calms(stage: &mut Stage<GraphState>) {
    stage.draw();
    stage.wait(|p| p.view.parts.now.is_some() && !p.view.is_busy());
}

/// The numbers of a row, from left to right.
fn row(stage: &Stage<GraphState>, name: &str) -> Vec<String> {
    let placed = stage.placed();
    let line = placed.iter().find(|(text, _)| text == name).unwrap().1;
    let beside = placed.iter().filter(|(_, place)| {
        place.left() > line.right() && (place.center().y - line.center().y).abs() < 4.0
    });
    let mut all: Vec<_> = beside.collect();
    all.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    all.into_iter().map(|(text, _)| text.clone()).collect()
}

#[test]
fn a_change_says_what_it_would_give_before_it_is_made() {
    let folder = Folder::with(&SHOP);
    let mut stage = open(Fake::on(&folder.0));
    let native = |path: &str| path.replace('/', std::path::MAIN_SEPARATOR_STR);
    let link = format!(
        "{} needs {}",
        native("clients/address.py"),
        native("cart/lines.py")
    );
    stage.assert_shows(&[
        "What would make this project simpler (1)",
        "clients no longer needs cart",
        "circle: cart, clients.",
        &link,
    ]);
    assert_eq!(row(&stage, "Parts"), ["2", "–"]);
    assert_eq!(row(&stage, "Circles between parts"), ["1", "–"]);
    stage.click("clients no longer needs cart");
    calms(&mut stage);
    assert_eq!(row(&stage, "Links between parts"), ["2", "1"]);
    assert_eq!(row(&stage, "Circles between parts"), ["1", "0"]);
    let reach = "Files a change may touch, on average";
    assert_eq!(row(&stage, reach), ["50.0%", "25.0%"]);
    // Not ticked any more: nothing is told of it.
    stage.click("clients no longer needs cart");
    calms(&mut stage);
    assert_eq!(row(&stage, "Circles between parts"), ["1", "–"]);
    // The link leads to the file to change, and nothing was changed.
    stage.click(&link);
    let address = folder.0.join("clients").join("address.py");
    assert_eq!(stage.host().opened, std::slice::from_ref(&address));
    assert_eq!(std::fs::read_to_string(address).unwrap(), SHOP[3].1);
}

#[test]
fn a_project_without_circles_has_nothing_suggested() {
    let folder = Folder::with(&[SHOP[1], SHOP[2]]);
    let mut stage = open(Fake::on(&folder.0));
    stage.assert_shows(&["simpler (0)", "VYRON has nothing to suggest"]);
    // Without Git, there is no other version.
    stage.assert_hides(&["Compare with…"]);
    // The drawing is one click away.
    stage.click("Files");
    stage.assert_hides(&["VYRON has nothing to suggest"]);
    stage.assert_shows(&["Cycles (0)"]);
}

#[test]
fn the_project_is_compared_with_what_git_keeps() {
    let folder = Folder::with(&SHOP);
    git(&folder, &["init", "-q"]);
    git(&folder, &["add", "-A"]);
    git(&folder, &["commit", "-qm", "Open the shop"]);
    git(&folder, &["tag", "v1.0"]);
    // Since then: the circle is open, and mails came.
    std::fs::write(folder.0.join("clients").join("address.py"), "").unwrap();
    std::fs::create_dir(folder.0.join("mails")).unwrap();
    let send = "import clients.address\n";
    std::fs::write(folder.0.join("mails").join("send.py"), send).unwrap();
    let mut host = Fake::on(&folder.0);
    host.git = true;
    let mut stage = open(host);
    let versions = |stage: &mut Stage<GraphState>| {
        let now = stage.view().parts.now.as_ref().unwrap();
        now.versions.clone()
    };
    let tag = Version::Tag("v1.0".to_owned());
    assert_eq!(versions(&mut stage), [Version::LastCommit, tag.clone()]);
    stage.click("Compare with…");
    stage.click("v1.0");
    stage.draw();
    calms(&mut stage);
    stage.assert_shows(&[
        "Today, compared with: v1.0",
        "New links (1)",
        "mails needs clients",
        "Links gone (1)",
        "clients needs cart",
        "New parts (1)",
    ]);
    stage.assert_hides(&["Parts gone"]);
    assert_eq!(row(&stage, "Parts"), ["3", "–", "2"]);
    assert_eq!(row(&stage, "Circles between parts"), ["0", "–", "1"]);
    // Everything is in a commit: the last one says the same.
    git(&folder, &["add", "-A"]);
    git(&folder, &["commit", "-qm", "Open the circle"]);
    stage.click("v1.0");
    stage.click("Last commit");
    stage.draw();
    calms(&mut stage);
    stage.assert_shows(&["The same parts and the same links."]);
    // A tag that went since: Git says it, and the page goes on.
    git(&folder, &["tag", "-d", "v1.0"]);
    stage.click("Last commit");
    stage.click("v1.0");
    stage.draw();
    calms(&mut stage);
    stage.assert_shows(&["Git could not give v1.0"]);
}

#[test]
fn a_folder_trusted_later_may_then_be_compared() {
    let folder = Folder::with(&SHOP);
    git(&folder, &["init", "-q"]);
    git(&folder, &["add", "-A"]);
    git(&folder, &["commit", "-qm", "Open the shop"]);
    let mut host = Fake::on(&folder.0);
    host.held.push(folder.0.clone());
    let mut stage = open(host);
    let why = vyron_core::i18n::Locale::En.strings().git_waits_help;
    stage.assert_shows(&[why]);
    stage.assert_hides(&["Compare with…"]);
    stage.host().held.clear();
    stage.host().git = true;
    stage.draw();
    calms(&mut stage);
    stage.assert_hides(&[why]);
    stage.assert_shows(&["Compare with…"]);
}

#[test]
fn a_file_that_does_several_things_leads_to_each_of_them() {
    let long = |name: &str| format!("def {name}(x):\n{}\n\n", "    x += 1\n".repeat(120));
    let shop = long("total") + &long("greeting");
    let folder = Folder::with(&[
        ("shop.py", &shop),
        ("till.py", "from shop import total\n\ntotal(2)\n"),
    ]);
    let mut stage = open(Fake::on(&folder.0));
    let greeting = "greeting (121 lines; used by 0 other files)";
    stage.assert_shows(&[
        "Files that do several things at once (1)",
        "shop.py",
        "total (121 lines; used by 1 other file)",
        greeting,
    ]);
    stage.click(greeting);
    assert_eq!(stage.host().places, [(folder.0.join("shop.py"), 123, 0)]);
}

#[test]
fn a_type_that_goes_to_another_part_says_who_gives_it_and_who_uses_it() {
    let folder = Folder::with(&[
        (
            "cart/cart.ts",
            "export interface Cart {\n  total: number;\n}\nexport function opened(): Cart {\n  return { total: 0 };\n}\n",
        ),
        (
            "till/pay.ts",
            "import { Cart } from \"../cart/cart\";\n\nexport function pay(cart: Cart): number {\n  return cart.total;\n}\n",
        ),
    ]);
    let mut stage = open(Fake::on(&folder.0));
    stage.assert_shows(&[
        "Data that go from one part to another (1)",
        "Cart",
        "defined in cart",
        "Given by",
        "cart (1)",
        "Used by",
        "till (1)",
    ]);
    // A field to find one is of use only among many.
    stage.assert_hides(&["Find a type or a part…"]);
    stage.scroll("Today", 400.0);
    // A text that follows others on a line is placed from its start: it is
    // clicked near its end.
    let mut placed = stage.placed().into_iter();
    let (_, place) = placed.rfind(|(text, _)| text == "till (1)").unwrap();
    stage.click_at(place.right_center() - vec2(6.0, 0.0));
    let native = |path: &str| path.replace('/', std::path::MAIN_SEPARATOR_STR);
    let pay = folder.0.join(native("till/pay.ts"));
    assert_eq!(stage.host().places, [(pay, 2, 0)]);
}

#[test]
fn a_type_is_found_among_many() {
    let (mut cart, mut till) = (String::new(), String::new());
    for n in 0..12 {
        cart += &format!("export interface Line{n} {{\n  total: number;\n}}\n");
        till += &format!("import {{ Line{n} }} from \"../cart/cart\";\n");
    }
    for n in 0..12 {
        till += &format!("export function pay{n}(line: Line{n}): number {{\n  return 1;\n}}\n");
    }
    let folder = Folder::with(&[("cart/cart.ts", &cart), ("till/pay.ts", &till)]);
    let mut stage = open(Fake::on(&folder.0));
    stage.assert_shows(&["Data that go from one part to another (12)"]);
    stage.scroll("Today", 400.0);
    stage.assert_shows(&["Line7", "… and 4 more"]);
    stage.assert_hides(&["Line11"]);
    stage.write("Find a type or a part…", "line11");
    stage.draw();
    stage.assert_shows(&["Line11"]);
    stage.assert_hides(&["Line7", "… and 4 more"]);
}

const RULES: &str = "format = 1\n\n[[rule]]\nfrom = [\"cart\"]\nnever = [\"clients\"]\n\
                     why = \"The cart knows nobody.\"\n\n[[rule]]\nfrom = [\"gone\"]\nonly = [\"cart\"]\n";

fn writes(folder: &Folder, text: &str) {
    std::fs::create_dir_all(folder.0.join(".vyron")).unwrap();
    std::fs::write(folder.0.join(rules::FILE), text).unwrap();
}

/// The rules of the project are its own: what breaks them is told with why,
/// and leads to the line.
#[test]
fn the_rules_of_the_project_say_what_breaks_them() {
    let folder = Folder::with(&SHOP);
    writes(&folder, RULES);
    let mut stage = open(Fake::on(&folder.0));
    let native = |path: &str| path.replace('/', std::path::MAIN_SEPARATOR_STR);
    let link = format!(
        "{} needs {}",
        native("cart/total.py"),
        native("clients/address.py")
    );
    stage.assert_shows(&[
        "The rules of the project (2)",
        "cart never uses clients",
        "The cart knows nobody.",
        "Broken 3 times",
        &link,
        "No file is in gone: a folder that was renamed",
    ]);
    stage.assert_hides(&["Each of them is kept."]);
    stage.click(&link);
    let place = stage.host().places.last().unwrap().clone();
    assert_eq!(place, (folder.0.join("cart/total.py"), 1, 0));
}

/// A slip of the pen in the file is said where it is.
#[test]
fn a_fault_in_the_rules_is_told_with_its_line() {
    let folder = Folder::with(&SHOP);
    writes(&folder, "format = 1\n[[rule]]\nfrom = [\"cart\"]\n");
    let stage = open(Fake::on(&folder.0));
    stage.assert_shows(&[".vyron/architecture.toml cannot be read, line 2"]);
}

/// The first rules only explain: they are written on a click, and read.
#[test]
fn the_first_rules_are_written_on_a_click() {
    let folder = Folder::with(&SHOP);
    let mut stage = open(Fake::on(&folder.0));
    stage.assert_shows(&["This project has no rules of architecture"]);
    stage.click("Write rules");
    stage.draw();
    let text = std::fs::read_to_string(folder.0.join(rules::FILE)).unwrap();
    assert_eq!(Rules::read(&text), Ok(Rules::default()));
    // What it shows is a rule, once its marks are taken away.
    let shown: String = text
        .lines()
        .map(|line| line.strip_prefix("# ").unwrap_or(line))
        .filter(|line| line.contains(" = ") && !line.contains("check") || *line == "[[rule]]")
        .map(|line| format!("{line}\n"))
        .collect();
    let (rules, format) = shown.rsplit_once("format").unwrap();
    let rules = Rules::read(&format!("format{format}{rules}")).unwrap();
    assert_eq!(rules.all.len(), 2);
}
