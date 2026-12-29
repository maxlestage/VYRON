use super::*;
use crate::graph::Node;

/// A graph of files, each `user > used, used`.
fn graph(lines: &[&str]) -> Graph {
    let read = |line: &str| {
        let (user, used) = line.split_once(" > ").unwrap_or((line, ""));
        let used = used.split(", ").filter(|name| !name.is_empty());
        (user.to_owned(), used.map(str::to_owned).collect::<Vec<_>>())
    };
    let all: Vec<_> = lines.iter().map(|line| read(line)).collect();
    let mut names: BTreeSet<String> = BTreeSet::new();
    for (user, used) in &all {
        names.insert(user.clone());
        names.extend(used.iter().cloned());
    }
    let names: Vec<String> = names.into_iter().collect();
    let at = |name: &String| names.iter().position(|one| one == name).unwrap();
    let mut edges = Vec::new();
    for (user, used) in &all {
        edges.extend(used.iter().map(|one| (at(user), at(one))));
    }
    edges.sort_unstable();
    let node = |name: &String| Node {
        file: name.into(),
        lines: 10,
    };
    Graph {
        left_out: 0,
        nodes: names.iter().map(node).collect(),
        edges,
    }
}

fn of(lines: &[&str]) -> Architecture {
    Architecture::of(&graph(lines))
}

/// The changes, in words.
fn said(one: &Architecture) -> Vec<String> {
    let part = |n: &usize| one.parts[*n].display().to_string().replace('\\', "/");
    let file = |n: &usize| one.files[*n].path.display().to_string();
    let say = |change: &Change| match change {
        Change::Cut {
            from,
            to,
            circle,
            links,
        } => {
            let circle: Vec<String> = circle.iter().map(part).collect();
            let circle = circle.join("+");
            format!(
                "{circle}: cut {} -> {} ({})",
                part(from),
                part(to),
                links.len()
            )
        }
        Change::Move {
            files, to, links, ..
        } => {
            let files: Vec<String> = files.iter().map(file).collect();
            format!("move {} to {} ({})", files.join("+"), part(to), links.len())
        }
    };
    one.changes().iter().map(say).collect()
}

#[test]
fn the_thinnest_link_opens_a_circle() {
    let shop = of(&[
        "cart/a.py > clients/a.py, clients/b.py",
        "cart/b.py > clients/a.py",
        "clients/b.py > cart/b.py",
    ]);
    assert_eq!(said(&shop), ["cart+clients: cut clients -> cart (1)"]);
    let before = shop.measures();
    assert_eq!((before.circles, before.links), (1, 2));
    let after = shop.with(&shop.changes()).measures();
    assert_eq!((after.circles, after.links), (0, 1));
    assert!(after.reach < before.reach, "{before:?} {after:?}");
}

#[test]
fn a_circle_of_circles_is_opened_with_no_cut_too_many() {
    let all = of(&[
        "a/x.ts > b/x.ts, b/y.ts",
        "b/x.ts > c/x.ts, c/y.ts",
        "c/x.ts > a/x.ts",
        "c/y.ts > b/x.ts",
        "d/x.ts > a/x.ts",
    ]);
    let changes = all.changes();
    assert!(all.with(&changes).circles().is_empty());
    for left_out in 0..changes.len() {
        let others = changes.iter().enumerate();
        let others = others.filter(|(n, _)| *n != left_out).map(|(_, one)| one);
        assert!(!all.with(others).circles().is_empty(), "{left_out}");
    }
}

#[test]
fn files_only_another_part_uses_would_be_better_there() {
    let shop = [
        "cart/total.py > tools/tax.py",
        "cart/print.py > tools/tax.py, tools/rate.py",
        "mail/send.py > tools/text.py, tools/date.py",
        "tools/text.py > tools/date.py",
        "tools/colour.py > tools/date.py",
        "tools/size.py > tools/date.py",
    ];
    let now = of(&shop);
    assert_eq!(said(&now), ["move tools/rate.py+tools/tax.py to cart (3)"]);
    assert_eq!(now.measures().links, 2);
    assert_eq!(now.with(&now.changes()).measures().links, 1);
    // Each time, cart would go on using tools: nothing would be simpler.
    for more in [
        // It uses a file of its own folder: it is at home.
        "tools/tax.py > tools/date.py",
        // Another part uses it too.
        "mail/more.py > tools/tax.py",
        // Something else of this folder is used.
        "cart/more.py > tools/date.py",
    ] {
        let mut lines = shop.to_vec();
        lines.push(more);
        assert_eq!(said(&of(&lines)), [""; 0], "{more}");
    }
}

#[test]
fn a_folder_inside_another_is_a_detail_of_it() {
    let shop = of(&["cart/all.ts > cart/in/a.ts", "cart/in/a.ts > cart/b.ts"]);
    assert_eq!(shop.measures().circles, 0);
    // The root holds everything: a part that uses it back is a circle.
    let root = of(&["main.py > cart/a.py", "cart/a.py > main.py"]);
    assert_eq!(root.measures().circles, 1);
}

#[test]
fn a_folder_made_for_another_one_is_left_as_it_is() {
    let site = of(&[
        "pages/home.tsx > parts/button.tsx, parts/menu.tsx",
        "pages/shop.tsx > parts/button.tsx, parts/menu.tsx",
    ]);
    assert_eq!(said(&site), [""; 0]);
}

/// Numbers that look drawn by lot, always the same.
fn drawn(seed: &mut u64) -> usize {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed as usize
}

#[test]
fn whatever_the_project_the_changes_open_its_circles_and_make_none() {
    let mut seed = 7;
    let (mut cuts, mut moves) = (0, 0);
    for _ in 0..400 {
        let files = 12 + drawn(&mut seed) % 12;
        let node = |n: usize| Node {
            file: format!("{}/{n}.py", n % 4).into(),
            lines: 1,
        };
        let mut edges: Vec<(usize, usize)> = (0..files + 6)
            .map(|_| (drawn(&mut seed) % files, drawn(&mut seed) % files))
            .filter(|(a, b)| a != b)
            .collect();
        edges.sort_unstable();
        edges.dedup();
        let one = Architecture::of(&Graph {
            left_out: 0,
            nodes: (0..files).map(node).collect(),
            edges,
        });
        let changes = one.changes();
        assert!(one.with(&changes).circles().is_empty());
        let mut last = one.measures();
        for n in 1..=changes.len() {
            let now = one.with(&changes[..n]).measures();
            assert!(now.links < last.links, "{last:?} {now:?}");
            last = now;
        }
        let is_cut = |c: &&Change| matches!(c, Change::Cut { .. });
        cuts += changes.iter().filter(is_cut).count();
        moves += changes.len() - changes.iter().filter(is_cut).count();
    }
    assert!(cuts > 100 && moves > 20, "{cuts} {moves}");
}

#[test]
fn what_is_not_seen_inside_a_folder_is_not_moved() {
    // A package of Go is one: its files say nothing of each other.
    let go = of(&[
        "cart/a.go > tax/a.go",
        "cart/b.go > tax/a.go",
        "tax/b.go > cart/c.go",
        "tax/c.go > other/a.go",
        "tax/d.go",
    ]);
    let moves = go.changes().into_iter();
    assert_eq!(
        moves.filter(|c| matches!(c, Change::Move { .. })).count(),
        0
    );
}

#[test]
fn the_parts_are_the_crates_or_the_modules_of_the_only_one() {
    let folders = |lines: &[&str]| {
        let one = of(lines);
        let said = one.parts.iter().map(|part| part.display().to_string());
        said.map(|part| part.replace('\\', "/")).collect::<Vec<_>>()
    };
    let many = [
        "crates/core/src/deep/a.rs > crates/core/src/lib.rs",
        "crates/ui/src/lib.rs > crates/core/src/lib.rs",
        "crates/ui/tests/all.rs > crates/ui/src/lib.rs",
        "crates/ui/examples/one.rs > crates/ui/src/lib.rs",
        "crates/ui/build.rs",
    ];
    assert_eq!(folders(&many), ["crates/core", "crates/ui"]);
    let one = [
        "src/main.rs > src/cart.rs, src/cart/total.rs, src/mail/mod.rs",
        "tests/all.rs > src/cart.rs",
    ];
    assert_eq!(folders(&one), ["src/cart", "src/mail", "src"]);
}

#[test]
fn two_architectures_are_compared_by_their_folders() {
    let before = of(&["cart/a.py > mail/a.py", "old/a.py > mail/a.py"]);
    let after = of(&["cart/a.py > mail/a.py", "mail/a.py > cart/b.py", "new/a.py"]);
    let said = after.since(&before);
    assert_eq!(said.parts_new, [PathBuf::from("new")]);
    assert_eq!(said.parts_gone, [PathBuf::from("old")]);
    assert_eq!(said.links_new, [("mail".into(), "cart".into())]);
    assert_eq!(said.links_gone, [("old".into(), "mail".into())]);
    assert!(after.since(&after).is_empty());
}

#[test]
fn how_far_a_change_goes() {
    // All three use the last one, from near or far: 3 + 2 + 1 of 4 × 3.
    let line = of(&["a/1.py > a/2.py", "a/2.py > a/3.py", "a/3.py > a/4.py"]);
    assert_eq!(line.measures().reach, 500);
    assert_eq!(of(&["a/1.py"]).measures().reach, 0);
    assert_eq!(of(&[]).measures(), Measures::default());
}

#[test]
fn a_file_to_move_may_be_all_that_a_circle_needs() {
    let shop = of(&[
        "cart/total.ts > clients/sale.ts, clients/town.ts",
        "clients/sheet.ts > cart/line.ts",
        "mail/send.ts > clients/sheet.ts",
    ]);
    assert_eq!(shop.measures().circles, 1);
    assert_eq!(said(&shop), ["move clients/sheet.ts to mail (1)"]);
    assert_eq!(shop.with(&shop.changes()).measures().circles, 0);
}

/// Each link taken away used to read the whole project again: twenty
/// seconds for the 1,800 parts of an editor.
#[test]
fn a_circle_of_a_thousand_parts_is_opened() {
    let count = 1_000;
    let part = |n: usize| format!("part{:04}/a.go", n % count);
    let round = (0..count).map(|n| format!("{} > {}, {}", part(n), part(n + 1), part(n + 2)));
    let round: Vec<String> = round.collect();
    let round: Vec<&str> = round.iter().map(String::as_str).collect();
    let project = of(&round);
    assert_eq!(project.measures().circles, 1);
    let changes = project.changes();
    assert_eq!(project.with(&changes).measures().circles, 0);
    // The one who jumps over the cut, and the two that cross it.
    assert!((3..=count).contains(&changes.len()), "{}", changes.len());
}
