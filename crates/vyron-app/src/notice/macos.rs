//! On macOS, by the program of the system that says a notification. Its own
//! way asks for a program signed by an account of Apple, that VYRON has not
//! yet. What is said this way stays in the list of the system: it cannot be
//! taken back.

use std::ffi::OsString;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use vyron_core::process::{self, Ended, Order, Outputs};
use vyron_platform_core::TaskId;
use vyron_ui::Notice;

/// How long the system has to say it.
const WITHIN: Duration = Duration::from_secs(10);

/// The texts come beside the script, never in it: nothing of them runs.
const SCRIPT: [&str; 3] = [
    "on run argv",
    "display notification (item 2 of argv) with title (item 1 of argv)",
    "end run",
];

/// Says it, or nothing: what was said cannot be taken back.
pub fn tell(notice: Option<&Notice>) {
    let Some(notice) = notice else {
        return;
    };
    let Ok(id) = TaskId::random() else {
        return;
    };
    let order = Order {
        id,
        command: String::new(),
        through: line(notice),
        folder: std::env::temp_dir(),
        room: None,
        limit: Some(WITHIN),
        env: Vec::new(),
        outputs: Outputs::Together,
        may: &|| true,
    };
    let done = process::run(order, &AtomicBool::new(false), &mut |_| {});
    if !matches!(done.ended(), Ended::Succeeded) {
        tracing::debug!("the desktop is not told: osascript refused");
    }
}

fn line(notice: &Notice) -> Vec<OsString> {
    let mut line: Vec<OsString> = vec!["/usr/bin/osascript".into()];
    for part in SCRIPT {
        line.extend(["-e".into(), part.into()]);
    }
    // What follows is no option, whatever the name of the project.
    line.extend([
        "--".into(),
        notice.title.clone().into(),
        notice.text.clone().into(),
    ]);
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The script is read by the system, with a name made to leave it.
    #[test]
    fn a_name_is_a_text_and_not_a_script() {
        let odd = Notice {
            title: "-e \" & (do shell script \"exit 7\") & \"".into(),
            text: "Fini".into(),
        };
        let mut line = line(&odd);
        // The same, that gives back what it was given in place of saying it.
        line[4] = "return (item 1 of argv) & \"|\" & (item 2 of argv)".into();
        let done = std::process::Command::new(&line[0])
            .args(&line[1..])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&done.stdout);
        assert_eq!(said.trim_end(), format!("{}|Fini", odd.title));
    }
}
