use super::*;

const MARK: &str = "vyron-0123456789abcdef0123456789abcdef";

/// Reads this answer, cut after each `size` bytes.
fn read(answer: &[u8], size: usize) -> Result<Option<Done>, Fault> {
    let mut reading = Reading::default();
    for piece in answer.chunks(size) {
        reading.bytes.extend(piece);
        if let Some(done) = reading.take(MARK)? {
            return Ok(Some(done));
        }
    }
    Ok(None)
}

#[test]
fn what_a_command_writes_is_between_its_marks() {
    let answer = format!(
        "Welcome!\nvyron-0123\n{MARK} b42\none\n\n{} e1\n\0two\n{MARK} e3\nno such file\n\n{MARK} s0\n",
        &MARK[..20]
    );
    for size in [1, 2, 7, 40, 4096] {
        let done = read(answer.as_bytes(), size).unwrap().unwrap();
        assert_eq!(done.code, 3, "{size}");
        let out = format!("one\n\n{} e1\n\0two", &MARK[..20]);
        assert_eq!(done.out, out.as_bytes(), "{size}");
        assert_eq!(done.said, "no such file", "{size}");
    }
    // A folder that is not there: the program never began.
    let answer = format!("noise\n{MARK} e2\nno such folder\n{MARK} s0\n");
    let done = read(answer.as_bytes(), 5).unwrap().unwrap();
    assert_eq!((done.code, done.out.len()), (2, 0));
    assert_eq!(done.said, "no such folder");
}

#[test]
fn an_answer_that_is_not_one_is_refused() {
    for lie in [
        format!("\n{MARK} s0\n"),
        format!("\n{MARK} b1\n\n{MARK} b2\n"),
        format!("\n{MARK} bx\n"),
        format!("\n{MARK}\n"),
        format!("\n{MARK} b11111111111111111111\n"),
    ] {
        assert!(
            matches!(read(lie.as_bytes(), 9), Err(Fault::Lied(_))),
            "{lie}"
        );
    }
    assert_eq!(read(format!("\n{MARK} b1\nout").as_bytes(), 9), Ok(None));
}

#[test]
fn a_word_is_never_a_command() {
    let order = Order::new("/srv/it's here", "grep")
        .word("$(touch /tmp/x); `id`\n'\"\\")
        .variable("LC_ALL", "C; id")
        .input("a'%\\\n\0é");
    let line = String::from_utf8(order.line(MARK).unwrap()).unwrap();
    assert!(line.contains(r"cd -- '/srv/it'\''s here' && "), "{line}");
    assert!(line.contains("LC_ALL='C; id' sh -c"), "{line}");
    let word = "'$(touch /tmp/x); `id`\n'\\''\"\\'";
    assert!(line.contains(word), "{line}");
    let input = r"printf 'a\047\045\134\012\000\303\251' | env";
    assert!(line.contains(input), "{line}");
    assert_eq!(Order::new("/", "ls").word("a\0b").line(MARK), None);
}

/// The `sh` of this computer, spoken to as that of another one.
#[cfg(unix)]
mod here {
    use super::*;
    use std::process::{Child, Command, Stdio};

    struct Here(Shell, Child);

    impl Drop for Here {
        fn drop(&mut self) {
            let _ = self.1.kill();
            let _ = self.1.wait();
        }
    }

    fn open(program: &str) -> Here {
        let mut sh = Command::new(program);
        vyron_core::process::no_window(&mut sh);
        let sh = sh.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = sh.stderr(Stdio::null()).spawn().unwrap();
        let ends = (child.stdout.take(), child.stdin.take());
        let shell = Shell::open(ends.0.unwrap(), ends.1.unwrap()).unwrap();
        Here(shell, child)
    }

    fn go() -> AtomicBool {
        AtomicBool::new(false)
    }

    #[test]
    fn a_program_gets_its_words_as_they_are() {
        for program in ["sh", "bash", "zsh", "ksh"] {
            if vyron_core::process::find(program).is_none() {
                continue;
            }
            let Here(sh, _child) = &mut open(program);
            let words = ["$HOME", "a'b", "", "two\nlines", "-n", "*", "é\u{1}"];
            let order = Order::new("/", "printf").word("%s|").words(words);
            let done = sh.run(&order, 1000, &go()).unwrap();
            let wanted: String = words.iter().map(|w| format!("{w}|")).collect();
            assert_eq!(String::from_utf8(done.out).unwrap(), wanted, "{program}");
            let input: Vec<u8> = (0..=255).cycle().take(70_000).collect();
            let order = Order::new("/", "cat").input(input.clone());
            let done = sh.run(&order, 100_000, &go()).unwrap();
            assert!(done.out == input, "{program}");
            let order = Order::new("/nowhere at all", "ls");
            let done = sh.run(&order, 1000, &go()).unwrap();
            assert!(done.code != 0 && !done.said.is_empty(), "{program}");
            let done = sh.run(&Order::new("/", "no-such-program"), 9, &go());
            assert_eq!(done.unwrap().code, 127, "{program}");
        }
    }

    #[test]
    fn a_command_is_stopped_and_the_next_one_runs() {
        let Here(sh, _child) = &mut open("sh");
        let stop = go();
        let began = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(200));
                stop.store(true, Ordering::Relaxed);
            });
            let long = Order::new("/", "sleep").word("30");
            assert_eq!(sh.run(&long, 10, &stop), Err(Fault::Stopped));
        });
        assert!(began.elapsed() < Duration::from_secs(5));
        // One that never ends of itself, and writes more than what is wanted.
        let endless = Order::new("/", "yes");
        assert_eq!(sh.run(&endless, 100_000, &go()), Err(Fault::TooMuch));
        let next = Order::new("/", "echo").word("here");
        assert_eq!(sh.run(&next, 100, &go()).unwrap().out, b"here\n");
        assert!(!sh.is_over());
    }

    #[test]
    fn once_it_is_gone_nothing_runs() {
        let Here(sh, child) = &mut open("sh");
        child.kill().unwrap();
        let order = Order::new("/", "true");
        assert_eq!(sh.run(&order, 1, &go()), Err(Fault::Lost));
        assert_eq!(sh.run(&order, 1, &go()), Err(Fault::Lost));
        assert!(sh.is_over());
    }
}
