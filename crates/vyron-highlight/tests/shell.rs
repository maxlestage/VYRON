//! The colours of the shell: where a comment, a string and a heredoc start
//! and end, line after line.

use vyron_core::Language;
use vyron_highlight::{Kind, State, spans};

/// Under each character of a script: `#` in a comment, `"` in a string or a
/// heredoc, `$` for a value (in a string or not), `.` elsewhere.
fn painted(script: &str) -> (Vec<String>, State) {
    let mut state = State::NORMAL;
    let mut out = Vec::new();
    for line in script.lines() {
        let (found, next) = spans(line, Language::Shell, state);
        let mut row = vec!['.'; line.chars().count()];
        for s in found {
            row[s.start..s.end].fill(match s.kind {
                Kind::Comment | Kind::DocComment | Kind::Todo | Kind::Url => '#',
                Kind::String | Kind::Escape => '"',
                Kind::Interpolation | Kind::Variable => '$',
                _ => '.',
            });
        }
        out.push(row.into_iter().collect());
        state = next;
    }
    (out, state)
}

/// Checks a script written with what is expected under each of its lines.
#[track_caller]
fn check(both: &[(&str, &str)]) {
    let script: Vec<&str> = both.iter().map(|(line, _)| *line).collect();
    let (rows, state) = painted(&script.join("\n"));
    for ((line, wanted), row) in both.iter().zip(&rows) {
        assert_eq!(row, wanted, "\n{line}\n{row}");
    }
    assert_eq!(state, State::NORMAL, "nothing is left open");
}

#[test]
fn a_comment_starts_a_word() {
    check(&[
        ("[ $# = 1 ] || exit", "..$$.............."),
        ("echo a#b \"x\"", ".........\"\"\""),
        ("a=${#x} # n", "..$$$$$.###"),
        ("a=${x#y} # n", "..$$$$$$.###"),
        ("echo $((16#ff)) # n", "................###"),
        ("(( 16#ff > n )) # n", "................###"),
        ("true;# n", ".....###"),
        ("a \\# b", "..\"\".."),
        ("# n", "###"),
    ]);
}

#[test]
fn a_string_goes_on_to_the_next_lines() {
    check(&[
        ("awk '", "....\""),
        ("  # \"b\"", "\"\"\"\"\"\"\""),
        ("' \"$f\" # n", "\".\"$$\".###"),
        ("echo \"a \\\"", ".....\"\"\"\"\""),
        ("it's $x", "\"\"\"\"\"$$"),
        ("\" # n", "\".###"),
        ("echo 'it'\\''s' # n", ".....\"\"\"\"\"\"\"\"\".###"),
        ("tr '\\' / # n", "...\"\"\"...###"),
        ("a=$'it\\'s' # n", "...\"\"\"\"\"\"\".###"),
        ("echo \\\" # n", ".....\"\".###"),
    ]);
}

#[test]
fn a_command_in_a_string_has_strings_of_its_own() {
    check(&[
        ("a=\"$(b \"c\")\" # n", "..\"....\"\"\".\".###"),
        ("a=\"$(b '\"')\" # n", "..\"....\"\"\".\".###"),
        ("a=\"$(", "..\".."),
        ("  b \"c\" # it's", "....\"\"\".######"),
        (")\"", ".\""),
        ("a=\"$((1 + 2))\" # n", "..\"..........\".###"),
        (
            "a=\"$(case $b in c) d;; esac)\" # n",
            "..\".......$$................\".###",
        ),
        ("a=${b#\"${b%%[! ]*}\"} # n", "..$$$$$$$$$$$$$$$$$$.###"),
        (
            "a=\"${b#\"${b%%[! ]*}\"}\" # n",
            "..\"$$$$$$$$$$$$$$$$$$\".###",
        ),
        ("a=\"${b//'\"'/}\" # n", "..\"$$$$$$$$$$\".###"),
        ("a=\"${b:-it's}\" # n", "..\"$$$$$$$$$$\".###"),
    ]);
}

#[test]
fn a_heredoc_ends_at_its_word() {
    check(&[
        ("cat <<EOF >\"$f\" # n", "...........\"$$\".###"),
        ("it's $x # no", "\"\"\"\"\"$$\"\"\"\"\""),
        (" EOF", "\"\"\"\""),
        ("EOF", "..."),
        ("cat <<'EOF'", "..........."),
        ("it's $x", "\"\"\"\"\"\"\""),
        ("EOF", "..."),
        ("cat <<-\"E F\" | b", "................"),
        ("\t\"", "\"\""),
        ("\tE F", "...."),
        ("cat << \\EOF", "..........."),
        ("$x", "\"\""),
        ("EOF", "..."),
        // Without quotes, `let` gives its shift to nobody.
        ("let a=1<<n # n", "...........###"),
        ("it's", "\"\"\"\""),
        ("n", "."),
        ("a=\"$(cat <<EOF", "..\"..........."),
        ("\" ) '", "\"\"\"\"\""),
        ("EOF", "..."),
        (")\" # n", ".\".###"),
    ]);
}

#[test]
fn not_every_double_sign_is_a_heredoc() {
    check(&[
        ("read a <<< \"$b\" # n", "...........\"$$\".###"),
        ("echo $((1 << n)) # n", ".................###"),
        ("(( a = b << c )) # n", ".................###"),
        ("echo done # n", "..........###"),
    ]);
}

/// In the brackets of an array and in `$[ ]`, numbers are shifted.
#[test]
fn a_shift_in_brackets_is_no_heredoc() {
    check(&[
        ("a[1<<n]=3 # n", "..........###"),
        ("a[b[1] << n]=3 # n", "...............###"),
        ("echo $[1<<n] # n", ".............###"),
        ("read a[0] <<EOF", "..............."),
        ("it's", "\"\"\"\""),
        ("EOF", "..."),
        ("[ -f a ] && cat <<EOF >b[1]", "..........................."),
        ("it's", "\"\"\"\""),
        ("EOF", "..."),
        ("# n", "###"),
    ]);
}

/// The manual of a script, between `: <<=cut` and `=cut`.
#[test]
fn a_heredoc_may_end_at_a_sign() {
    check(&[
        (": <<=cut", "........"),
        ("it's # no", "\"\"\"\"\"\"\"\"\""),
        ("=cut", "...."),
        ("(( a <<= n )) # n", "..............###"),
        ("# n", "###"),
    ]);
}

/// The `)` of a choice closes nothing, wherever its `case` starts; a value
/// may be called `case`.
#[test]
fn a_case_in_a_string_is_seen_where_a_command_starts() {
    let choices = "case b in b) c;; esac";
    for script in [
        format!("x=\"$({{ {choices}; }})\" # n"),
        format!("x=\"$(if {choices}; then d; fi)\" # n"),
        format!("x=\"$(case a in a) {choices};; esac)\" # n"),
        "x=\"$(case=1; echo $case)\" # n".to_owned(),
        "x=\"$(case.sh a)\" # n".to_owned(),
        "x=\"$(echo {case,b})\" # n".to_owned(),
    ] {
        let (rows, state) = painted(&script);
        assert!(rows[0].ends_with(".\".###"), "\n{script}\n{}", rows[0]);
        assert_eq!(state, State::NORMAL, "{script}");
    }
}

/// The state of a line is kept for each line of a file, in every language.
#[test]
fn what_a_line_leaves_open_takes_no_more_room() {
    assert!(size_of::<State>() <= 32, "{}", size_of::<State>());
}

/// A line made to be long to read is read in an instant all the same.
#[test]
fn a_line_that_closes_nothing_is_read_once() {
    let start = std::time::Instant::now();
    for piece in ["${", "$(", "\"${", "\"$(", "((", "<<", "'", "${x:-\""] {
        let line = piece.repeat(60_000 / piece.len());
        spans(&line, Language::Shell, State::NORMAL);
    }
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}
