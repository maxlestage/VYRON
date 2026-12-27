//! What is said of another computer.

use super::Cannot;
use super::line::LARGEST_MB;
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_ssh::mirror::{Came, MOST, Seen, Trouble, Went};
use vyron_ssh::{Fault, Why, Wrong};

impl Cannot {
    /// Why, in words.
    pub(crate) fn text(&self, computer: &str, t: &Strings) -> String {
        match self {
            Cannot::NoProgram if cfg!(windows) => t.ss_no_program_windows.to_owned(),
            Cannot::NoProgram => t.ss_no_program.to_owned(),
            Cannot::Why(why) => reason(why, computer, t),
            Cannot::Trouble(trouble) => match trouble {
                Trouble::There(Fault::Denied) => fill(t.ss_denied_folder, &[&computer]),
                Trouble::There(fault) => fill(t.ss_failed, &[&computer, &self::fault(fault, t)]),
                Trouble::TooMany => fill(t.ss_too_many, &[&t.count(MOST)]),
                Trouble::Here(error) => fill(t.ss_disk, &[error]),
                Trouble::Newer => t.ss_newer.to_owned(),
                Trouble::Other => t.ss_other_copy.to_owned(),
                Trouble::Busy => t.ss_busy.to_owned(),
            },
            Cannot::NoFolder => fill(t.ss_no_folder, &[&computer]),
            Cannot::NotFolder => fill(t.ss_not_folder, &[&computer]),
            Cannot::Asks => fill(t.ss_asks, &[&computer]),
            Cannot::Lost => fill(t.ss_offline, &[&computer]),
        }
    }
}

fn reason(why: &Why, computer: &str, t: &Strings) -> String {
    let text = match why {
        Why::NotStarted(error) => return fill(t.ss_not_started, &[error]),
        Why::NotKnown => t.ss_not_known,
        Why::AnotherKey => t.ss_another_key,
        Why::Refused => t.ss_refused,
        Why::NoSuchHost => t.ss_no_host,
        Why::Silent => t.ss_silent,
        Why::NoFiles => t.ss_no_sftp,
        Why::Stopped => t.ss_offline,
        Why::Other(words) if words.is_empty() => t.ss_offline,
        Why::Other(words) => return fill(t.ss_failed, &[&computer, words]),
    };
    fill(text, &[&computer])
}

/// Why the other computer did not do one thing.
pub(super) fn fault(fault: &Fault, t: &Strings) -> String {
    match fault {
        Fault::Missing => t.ss_f_missing.to_owned(),
        Fault::Denied => t.ss_f_denied.to_owned(),
        Fault::Failed(words) if !words.is_empty() => words.clone(),
        Fault::NotFile => t.ss_f_not_file.to_owned(),
        Fault::TooMuch => fill(t.ss_f_too_much, &[&LARGEST_MB]),
        Fault::Stopped | Fault::Lost => t.ss_f_lost.to_owned(),
        Fault::Lied(what) => (*what).to_owned(),
        Fault::Failed(_) | Fault::Unknown => t.ss_f_unknown.to_owned(),
    }
}

/// Why a file did not come; none when it is here.
pub(super) fn not_come(came: &Came, t: &Strings) -> Option<String> {
    Some(match came {
        Came::Here | Came::Changed => return None,
        Came::Moving => t.ss_f_moving.to_owned(),
        Came::Leads => t.ss_f_leads.to_owned(),
        Came::Failed(fault) => self::fault(fault, t),
        Came::Refused(error) => fill(t.ss_disk, &[error]),
    })
}

/// Why a file that waits needs the person.
pub(crate) fn stuck(file: &str, went: &Went, computer: &str, t: &Strings) -> String {
    match went {
        Went::There => String::new(),
        Went::Moved(Seen::Other(_)) => fill(t.ss_moved, &[&file, &computer]),
        Went::Moved(Seen::Gone) => fill(t.ss_gone, &[&file, &computer]),
        Went::Leads => fill(t.ss_leads, &[&file, &computer]),
        Went::InPlace => fill(t.ss_in_place, &[&file, &computer]),
        Went::Failed(fault) => fill(t.ss_not_sent, &[&file, &computer, &self::fault(fault, t)]),
        Went::Refused(error) => fill(
            t.ss_not_sent,
            &[&file, &computer, &fill(t.ss_disk, &[error])],
        ),
    }
}

/// What is wrong in an address.
pub(crate) fn wrong(wrong: Wrong, t: &'static Strings) -> &'static str {
    match wrong {
        Wrong::NoHost => t.ss_w_no_host,
        Wrong::Name => t.ss_w_name,
        Wrong::Port => t.ss_w_port,
        Wrong::Folder => t.ss_w_folder,
    }
}
