use super::*;
use crate::edit::Work;
use crate::file::Wrong;

const SHOP: &str = "\
# The shop of Nora.
format = 1

# Every day.
[[workflow]]
id = \"shop\" # its name in a command
name = 'Shop'

# First of all.
[[workflow.step]]
id = \"build\"
run = \"make\"
# To be done: tell Nora.

# On Sundays.
[[workflow]]
id = \"night\"
start = [\"commit\"] # not on a save
[[workflow.step]]
id = \"only\"
run = \"true\"
";

fn done(text: &str, what: &Whole) -> String {
    change_whole(text, what, &[]).unwrap().0
}

fn put(text: &str, id: &str, change: impl FnOnce(&mut Cover)) -> String {
    let mut new = cover(text, id).unwrap();
    change(&mut new);
    done(text, &Whole::Put(id.into(), new))
}

#[test]
fn only_the_words_that_change_are_written() {
    let shop = cover(SHOP, "shop").unwrap();
    assert_eq!(
        (&*shop.name, &*shop.start, shop.at_once),
        ("Shop", &[][..], None)
    );
    let same = done(SHOP, &Whole::Put("shop".into(), shop));
    assert_eq!(same, SHOP);

    let named = put(SHOP, "shop", |c| c.name = "The shop".into());
    assert_eq!(named, SHOP.replace("'Shop'", "\"The shop\""));
    let starts = put(SHOP, "shop", |c| c.start = vec![Start::Save]);
    let wanted = SHOP.replace("name = 'Shop'\n", "name = 'Shop'\nstart = [\"save\"]\n");
    assert_eq!(starts, wanted);
    // One more start, and the comment of the other stays.
    let both = put(SHOP, "night", |c| c.start = Start::ALL.to_vec());
    assert!(
        both.contains("\"save\"") && both.contains("# not on a save"),
        "{both}"
    );
    assert_eq!(cover(&both, "night").unwrap().start, Start::ALL);
    let none = put(SHOP, "night", |c| c.start.clear());
    assert_eq!(none, SHOP.replace("start = [\"commit\"] # not", "# not"));
    let at_once = put(SHOP, "night", |c| c.at_once = Some(2));
    let wanted = SHOP.replace("id = \"night\"\n", "id = \"night\"\nat_once = 2\n");
    assert_eq!(at_once, wanted);
    assert_eq!(put(&at_once, "night", |c| c.at_once = None), SHOP);
    // With no name, it has that of its id.
    let bare = put(SHOP, "shop", |c| c.name.clear());
    assert_eq!(bare, SHOP.replace("name = 'Shop'\n", ""));
}

#[test]
fn one_more_comes_after_the_others() {
    let what = Whole::New(
        Cover {
            name: "Envoyer à Zoé".into(),
            start: vec![Start::Commit],
            at_once: None,
        },
        Box::new(Sheet {
            name: "Peser".into(),
            work: Work::Run("wc -c shop".into()),
            ..Sheet::default()
        }),
    );
    let (text, id) = change_whole(SHOP, &what, &[]).unwrap();
    assert_eq!(id.as_deref(), Some("envoyer-a-zoe"));
    let added = "\n[[workflow]]\nid = \"envoyer-a-zoe\"\nname = \"Envoyer à Zoé\"\n\
                 start = [\"commit\"]\n\n[[workflow.step]]\nid = \"peser\"\n\
                 name = \"Peser\"\nrun = \"wc -c shop\"\n";
    assert_eq!(text, format!("{SHOP}{added}"));
    // Twice: another id. And after a file that does not end its last line.
    let (text, id) = change_whole(text.trim_end(), &what, &[]).unwrap();
    assert_eq!(id.as_deref(), Some("envoyer-a-zoe-2"));
    assert_eq!(read(&text, &[]).unwrap().len(), 4);
    // The ends of the lines are those of the file.
    let windows = SHOP.replace('\n', "\r\n");
    let (text, _) = change_whole(&windows, &what, &[]).unwrap();
    assert_eq!(text, format!("{SHOP}{added}").replace('\n', "\r\n"));
    // Without a command, nothing.
    let empty = Whole::New(Cover::default(), Box::default());
    assert!(matches!(
        change_whole(SHOP, &empty, &[]),
        Err(Refused::Wrong(_))
    ));
}

#[test]
fn one_goes_away_with_its_comment_and_no_other() {
    let gone = done(SHOP, &Whole::Remove("shop".into()));
    let night = SHOP.split_once("# On Sundays.").unwrap().1;
    assert_eq!(
        gone,
        format!("# The shop of Nora.\nformat = 1\n\n# On Sundays.{night}")
    );
    let gone = done(SHOP, &Whole::Remove("night".into()));
    assert_eq!(gone, SHOP.split_once("\n# On Sundays.").unwrap().0);
    // The last one stays: a file without any says nothing.
    let last = change_whole(&gone, &Whole::Remove("shop".into()), &[]);
    assert!(matches!(last, Err(Refused::Wrong(_))), "{last:?}");
    let none = change_whole(SHOP, &Whole::Remove("other".into()), &[]);
    assert_eq!(none, Err(Refused::Gone));
}

#[test]
fn a_delivery_keeps_what_it_needs() {
    let text = format!(
        "{SHOP}\n[[workflow]]\nid = \"send\"\ntarget = \"production\"\nback = \"undo\"\n\
         [[workflow.step]]\nid = \"go\"\nrun = \"true\"\n\n[[workflow]]\nid = \"undo\"\n\
         [[workflow.step]]\nid = \"back\"\nrun = \"true\"\n"
    );
    let named = put(&text, "send", |c| c.name = "Send".into());
    assert!(
        named.contains("id = \"send\"\nname = \"Send\"\ntarget"),
        "{named}"
    );
    // It never starts by itself, nor what goes back.
    for id in ["send", "undo"] {
        let what = Whole::Put(
            id.into(),
            Cover {
                start: vec![Start::Save],
                ..Cover::default()
            },
        );
        let refused = change_whole(&text, &what, &[]);
        assert!(
            matches!(refused, Err(Refused::Wrong(_))),
            "{id}: {refused:?}"
        );
    }
    let why = change_whole(&text, &Whole::Remove("undo".into()), &[]);
    assert_eq!(
        why,
        Err(Refused::Wrong(vec![Wrong::BadBack("undo".into())]))
    );
    // Without the delivery, what went back is one like the others.
    let gone = done(&text, &Whole::Remove("send".into()));
    assert!(!read(&gone, &[]).unwrap().iter().any(|w| w.goes_back));
}

#[test]
fn a_file_written_in_another_way_is_left() {
    let inline =
        "format = 1\nworkflow = [{ id = \"shop\", step = [{ id = \"a\", run = \"b\" }] }]\n";
    let what = Whole::Put(
        "shop".into(),
        Cover {
            name: "Shop".into(),
            ..Cover::default()
        },
    );
    assert_eq!(change_whole(inline, &what, &[]), Err(Refused::ByHand));
}
