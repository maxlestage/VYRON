//! Lorem ipsum: placeholder text at the caret, always the same.

use vyron_extension::{Context, Reply};

/// The paragraphs it writes, in this order.
pub const PARAGRAPHS: [&str; 3] = [
    "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat.",
    "Duis aute irure dolor in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum.",
    "Sed ut perspiciatis unde omnis iste natus error sit voluptatem accusantium doloremque laudantium, totam rem aperiam, eaque ipsa quae ab illo inventore veritatis et quasi architecto beatae vitae dicta sunt explicabo.",
];

/// The text of a command, none for a command it does not have.
pub fn text(command: &str) -> Option<String> {
    match command {
        "sentence" => PARAGRAPHS[0]
            .split_inclusive(". ")
            .next()
            .map(|s| s.trim_end().to_owned()),
        "paragraph" => Some(PARAGRAPHS[0].to_owned()),
        "paragraphs" => Some(PARAGRAPHS.join("\n\n")),
        _ => None,
    }
}

fn run(cx: Context) -> Reply {
    text(&cx.command).map_or_else(Reply::nothing, Reply::replace)
}

vyron_extension::extension!(run);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_same_text_every_time() {
        assert_eq!(
            text("sentence").as_deref(),
            Some(
                "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua."
            )
        );
        assert_eq!(text("paragraph").as_deref(), Some(PARAGRAPHS[0]));
        let three = text("paragraphs").unwrap();
        assert_eq!(three.split("\n\n").count(), 3);
        assert!(three.ends_with("explicabo."));
        assert_eq!(text("other"), None);
    }
}
