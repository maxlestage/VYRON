use super::*;

const SHOP: &str = "\
# How the shop is built.

format = 1 # the only one

[[workflow]]
id = \"shop\"
name = 'Shop' # as in the street

# First of all.
[[workflow.step]]
id = \"build\"
run = \"make shop\" # long
limit = \"30m\"

[[workflow.step]]
  id = \"unit\"
  name = \"Small tests\"
  run = \"make test\"
  # limit = \"1m\"

# Nobody knows why.
# It has to be slow.
[[workflow.step]]
id = \"look\"
needs = [
    # what is sold
    \"build\", # not its tests
]
check = \"secrets\"

[[workflow.step]]
id = \"ship\"
needs = [\"unit\", \"look\"]
ask = \"Send it?\"
run = \"make ship\"
# To be done: tell Nora.

# Another day.
[[workflow]]
id = \"night\"
[[workflow.step]]
id = \"only\"
run = \"true\"
";

fn of(step: &str) -> Sheet {
    sheet(SHOP, "shop", step).unwrap()
}

fn changed(text: &str, what: Change) -> String {
    change(text, "shop", what, &[]).unwrap().text
}

/// The lines that are only in the first, and those only in the second.
fn differs<'a>(a: &'a str, b: &'a str) -> (Vec<&'a str>, Vec<&'a str>) {
    let mut gone: Vec<&str> = a.lines().collect();
    let mut new = Vec::new();
    for line in b.lines() {
        match gone.iter().position(|its| *its == line) {
            Some(at) => drop(gone.remove(at)),
            None => new.push(line),
        }
    }
    gone.retain(|line| !line.is_empty());
    new.retain(|line| !line.is_empty());
    (gone, new)
}

#[test]
fn a_step_is_shown_as_its_file_says_it() {
    let unit = of("unit");
    assert_eq!(unit.name, "Small tests");
    assert_eq!(unit.work, Work::Run("make test".to_owned()));
    assert_eq!(unit.needs, ["build"], "the one above, that it does not say");
    let look = of("look");
    assert_eq!(look.work, Work::Check(Check::Secrets));
    assert_eq!((look.name.as_str(), look.tries), ("", 1));
    assert_eq!(of("ship").ask, "Send it?");
    assert_eq!(of("build").limit, "30m");
    assert_eq!(sheet(SHOP, "shop", "only"), None);
    assert_eq!(sheet(SHOP, "none", "build"), None);
}

#[test]
fn nothing_changed_changes_nothing() {
    for step in ["build", "unit", "look", "ship"] {
        let put = Change::Put(step.to_owned(), of(step));
        assert_eq!(changed(SHOP, put), SHOP, "{step}");
    }
}

#[test]
fn only_the_words_that_change_are_touched() {
    let build = Sheet {
        name: "Build it".to_owned(),
        limit: "1h".to_owned(),
        tries: 3,
        ..of("build")
    };
    let new = changed(SHOP, Change::Put("build".to_owned(), build));
    let (gone, new) = differs(SHOP, &new);
    assert_eq!(gone, ["limit = \"30m\""]);
    assert_eq!(new, ["name = \"Build it\"", "limit = \"1h\"", "tries = 3"]);
}

#[test]
fn the_comment_of_a_word_that_goes_away_stays() {
    let build = Sheet {
        work: Work::Check(Check::Security),
        limit: String::new(),
        ..of("build")
    };
    let new = changed(SHOP, Change::Put("build".to_owned(), build));
    let (gone, new) = differs(SHOP, &new);
    assert_eq!(gone, ["run = \"make shop\" # long", "limit = \"30m\""]);
    assert_eq!(new, ["check = \"security\" # long"]);
    let look = Sheet {
        needs: vec!["unit".to_owned()],
        ..of("look")
    };
    let new = changed(SHOP, Change::Put("look".to_owned(), look));
    let (_, new) = differs(SHOP, &new);
    assert_eq!(
        new,
        ["# what is sold", "# not its tests", "needs = [\"unit\"]"]
    );
}

#[test]
fn a_link_more_or_less_leaves_the_others_as_they_are_written() {
    let look = Sheet {
        needs: vec!["build".to_owned(), "unit".to_owned()],
        ..of("look")
    };
    let new = changed(SHOP, Change::Put("look".to_owned(), look));
    let (_, lines) = differs(SHOP, &new);
    assert_eq!(lines, ["    \"build\", \"unit\", # not its tests"]);
    let look = Sheet {
        needs: vec!["unit".to_owned()],
        ..sheet(&new, "shop", "look").unwrap()
    };
    let new = changed(&new, Change::Put("look".to_owned(), look));
    let (_, lines) = differs(SHOP, &new);
    assert_eq!(lines, ["    \"unit\", # not its tests"]);
}

#[test]
fn a_step_is_added_after_all_the_others() {
    let new = Sheet {
        name: "Écrire à l'équipe !".to_owned(),
        work: Work::Run("echo \"it's done\"".to_owned()),
        needs: vec!["unit".to_owned()],
        ..Sheet::default()
    };
    let done = change(SHOP, "shop", Change::Add(new.clone()), &[]).unwrap();
    assert_eq!(done.step.as_deref(), Some("ecrire-a-l-equipe"));
    let (gone, _) = differs(SHOP, &done.text);
    assert!(gone.is_empty(), "{gone:?}");
    let ship = done.text.find("# To be done").unwrap();
    let its = done.text.find("ecrire-a-l-equipe").unwrap();
    let night = done.text.find("# Another day.").unwrap();
    assert!(ship < its && its < night, "{}", done.text);
    let written = sheet(&done.text, "shop", "ecrire-a-l-equipe").unwrap();
    assert_eq!(written, new);
    // Twice the same name: another id.
    let done = change(&done.text, "shop", Change::Add(new), &[]).unwrap();
    assert_eq!(done.step.as_deref(), Some("ecrire-a-l-equipe-2"));
}

#[test]
fn a_step_goes_away_with_its_comment_only() {
    let new = changed(SHOP, Change::Remove("look".to_owned()));
    let (gone, more) = differs(SHOP, &new);
    assert_eq!(more, ["needs = [\"unit\", \"build\"]"]);
    assert!(gone.contains(&"# It has to be slow."), "{gone:?}");
    assert!(new.contains("  # limit = \"1m\"\n\n[[workflow.step]]\nid = \"ship\""));
    // The one below does not wait for another than before.
    let new = changed(SHOP, Change::Remove("build".to_owned()));
    let unit = sheet(&new, "shop", "unit").unwrap();
    assert_eq!(unit.needs, Vec::<String>::new());
    assert_eq!(sheet(&new, "shop", "look").unwrap().needs, unit.needs);
    assert!(new.contains("# what is sold") && new.contains("# not its tests"));
    // The very last of the file.
    let all = format!("{SHOP}[[workflow.step]]\nid = \"end\"\nrun = \"true\"");
    let new = change(&all, "night", Change::Remove("end".to_owned()), &[]);
    assert_eq!(new.unwrap().text, SHOP);
}

#[test]
fn what_would_be_wrong_is_refused_in_words() {
    let refused = |what| match change(SHOP, "shop", what, &[]) {
        Err(Refused::Wrong(all)) => all,
        other => panic!("{other:?}"),
    };
    let circle = Sheet {
        needs: vec!["ship".to_owned()],
        ..of("build")
    };
    let all = refused(Change::Put("build".to_owned(), circle));
    assert!(matches!(&all[..], [Wrong::Circle(_)]), "{all:?}");
    let empty = Sheet {
        name: "A".to_owned(),
        ..Sheet::default()
    };
    assert_eq!(
        refused(Change::Add(empty)),
        [Wrong::NotOneAct("a".to_owned())]
    );
    let slow = Sheet {
        limit: "soon".to_owned(),
        ..of("unit")
    };
    let all = refused(Change::Put("unit".to_owned(), slow));
    assert!(matches!(&all[..], [Wrong::BadValue("limit", _, _)]));
    let only = change(SHOP, "night", Change::Remove("only".to_owned()), &[]);
    assert_eq!(
        only,
        Err(Refused::Wrong(vec![Wrong::NoStep("night".to_owned())]))
    );
    let gone = Change::Remove("nobody".to_owned());
    assert_eq!(change(SHOP, "shop", gone, &[]), Err(Refused::Gone));
    let tight =
        "format = 1\nworkflow = [{ id = \"w\", step = [{ id = \"a\", run = \"true\" }] }]\n";
    let more = Change::Remove("a".to_owned());
    assert_eq!(change(tight, "w", more, &[]), Err(Refused::ByHand));
}

#[test]
fn the_lines_end_as_those_of_the_file() {
    let text = SHOP.replace('\n', "\r\n");
    let new = Sheet {
        name: "More".to_owned(),
        work: Work::Run("echo more".to_owned()),
        ..Sheet::default()
    };
    let text = changed(&text, Change::Add(new));
    let slow = Sheet {
        tries: 4,
        ..of("unit")
    };
    let text = changed(&text, Change::Put("unit".to_owned(), slow));
    let text = changed(&text, Change::Remove("build".to_owned()));
    assert_eq!(text.matches('\n').count(), text.matches("\r\n").count());
    assert!(!text.contains("\r\r"));
}

#[test]
fn comments_are_told_from_texts() {
    let piece = "\"# no\" # one\n'\\' # two\n\"\"\"a \" # no\n\"\"\"\" # three\n\"\\\"#\" #four";
    assert_eq!(comments(piece), ["# one", "# two", "# three", "#four"]);
    assert!(comments("\"never closed #").is_empty());
}

/// Numbers as they come, the same each time.
struct Chance(u64);

impl Chance {
    fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most as u64) as usize
    }

    fn some(&mut self, of: &[&str]) -> Vec<String> {
        let some = of.iter().filter(|_| self.below(3) == 0);
        some.map(|one| (*one).to_owned()).collect()
    }

    /// Changes a sheet as a person would.
    fn changes(&mut self, sheet: &mut Sheet, others: &[String]) {
        for _ in 0..=self.below(3) {
            match self.below(11) {
                0 => sheet.name = ["", "A # name", "L'été", "\"so\""][self.below(4)].to_owned(),
                1 => sheet.limit = ["", "2m", "1h"][self.below(3)].to_owned(),
                2 => sheet.tries = self.below(10) as u32 + 1,
                3 => sheet.keep = self.some(&["dist", "out", "a b"]),
                4 => sheet.when = When::ALL[self.below(3)],
                5 => sheet.on = System::ALL[..self.below(3)].to_vec(),
                6 => sheet.keys = self.some(&["TOKEN", "KEY", "SHOP"]),
                7 => sheet.ask = ["", "Go?", "It's \"yes\" # or no"][self.below(3)].to_owned(),
                8 => {
                    let run = ["make", "echo '#'", "a\nb # c"][self.below(3)];
                    sheet.work = Work::Run(run.to_owned());
                }
                9 => {
                    let writes = self.some(&["target", "dist"]);
                    sheet.writes = (self.below(2) == 0).then_some(writes);
                    sheet.internet = sheet.writes.is_some() && self.below(2) == 0;
                }
                _ => {
                    let others: Vec<&str> = others.iter().map(String::as_str).collect();
                    sheet.needs = self.some(&others);
                }
            }
        }
    }
}

/// Whatever is changed, one thing after the other: each comment stays, each
/// step says what it was told, and those nobody touched wait for the same.
#[test]
fn a_thousand_changes_lose_no_comment_and_no_step() {
    let mut chance = Chance(0x5EED);
    let (mut done, mut refused) = (0, 0);
    for round in 0..120 {
        let mut text = SHOP.to_owned();
        for _ in 0..12 {
            let ids: Vec<String> = {
                let all = read(&text, &[]).unwrap();
                all[0].steps.iter().map(|step| step.id.clone()).collect()
            };
            let mut all = HashMap::new();
            for id in &ids {
                all.insert(id.clone(), sheet(&text, "shop", id).unwrap());
            }
            let (what, id) = if chance.below(4) == 0 {
                let mut new = Sheet {
                    work: Work::Run("echo new".to_owned()),
                    ..Sheet::default()
                };
                chance.changes(&mut new, &ids);
                (Change::Add(new), None)
            } else {
                let id = ids[chance.below(ids.len())].clone();
                let others: Vec<String> = ids.iter().filter(|its| **its != id).cloned().collect();
                let mut new = all[&id].clone();
                chance.changes(&mut new, &others);
                (Change::Put(id.clone(), new), Some(id))
            };
            let new = match change(&text, "shop", what.clone(), &[]) {
                Ok(new) => new,
                Err(Refused::Wrong(_)) => {
                    refused += 1;
                    continue;
                }
                Err(why) => panic!("round {round}: {why:?}\n{what:?}\n{text}"),
            };
            done += 1;
            let (Change::Add(wants) | Change::Put(_, wants)) = &what else {
                continue;
            };
            let step = new.step.clone().unwrap();
            let mut got = sheet(&new.text, "shop", &step).unwrap();
            let mut wants = wants.clone();
            got.needs.sort();
            wants.needs.sort();
            assert_eq!(got, wants, "round {round}\n{text}\n---\n{}", new.text);
            for (its, sheet) in all.iter().filter(|(its, _)| Some(*its) != id.as_ref()) {
                let now = super::sheet(&new.text, "shop", its).unwrap();
                assert_eq!(now.needs, sheet.needs, "round {round}: {its}");
            }
            let mut before = comments(&text);
            let mut after = comments(&new.text);
            before.sort_unstable();
            after.sort_unstable();
            assert_eq!(before, after, "round {round}\n{text}\n---\n{}", new.text);
            text = new.text;
        }
    }
    assert!(
        done > 700 && refused > 100,
        "{done} done, {refused} refused"
    );
}

#[test]
fn a_command_of_an_extension_is_written_with_its_files() {
    let step = Sheet {
        work: Work::Extension("nora.names/check".to_owned()),
        files: vec!["src/*.py".to_owned()],
        needs: vec!["build".to_owned()],
        ..Sheet::default()
    };
    let text = changed(SHOP, Change::Put("look".to_owned(), step.clone()));
    let (_, new) = differs(SHOP, &text);
    assert!(new.contains(&"extension = \"nora.names/check\""), "{new:?}");
    let read = sheet(&text, "shop", "look").unwrap();
    assert_eq!((read.work, read.files), (step.work, step.files));
}
