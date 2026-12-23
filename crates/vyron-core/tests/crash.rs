//! A panic, with the hook in place, writes a report.

use vyron_core::crash;

#[test]
fn a_panic_writes_a_report() {
    let dir = std::env::temp_dir().join(format!("vyron-crash-hook-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    crash::install(dir.clone());
    let worker = std::thread::Builder::new()
        .name("worker".into())
        .spawn(|| std::hint::black_box(None::<u8>).expect("a value provoked in test"))
        .unwrap();
    assert!(worker.join().is_err());
    let report = crash::pending(&dir).expect("a report");
    let text = std::fs::read_to_string(&report).unwrap();
    assert!(
        text.contains("Message: a value provoked in test\n"),
        "{text}"
    );
    assert!(text.contains("Thread: worker\n"));
    assert!(
        // As the compiler names it, with the separators of the system.
        text.contains(concat!("Place: ", file!(), ":")),
        "{text}"
    );
    assert!(text.contains("Backtrace:\n"));
    let read = crash::mark_read(&report);
    assert!(read.exists());
    assert_eq!(crash::pending(&dir), None);
    let _ = std::fs::remove_dir_all(&dir);
}
