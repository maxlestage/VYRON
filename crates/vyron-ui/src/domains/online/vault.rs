//! The tokens of the hosts: given, used again, and forgotten.
//!
//! The keychain is written from here alone, one order after the other, and
//! the tasks that speak to a host only read it. The last order of the person
//! wins: what an older task brings back changes nothing. The state file says
//! first which hosts have a token, so that VYRON stopped in the middle knows
//! of a token that is not there, never the reverse.

use super::{Accepted, Pass, TokenField, Used};
use crate::workbench::Workbench;
use std::collections::VecDeque;
use vyron_core::i18n::fill;
use vyron_core::log::Level;
use vyron_panel::task::{Ended, Task, Worker};
use vyron_settings::{GitAccount, Keys, NotKept, State, git_id};

/// What is to be written in the keychain, and what is being written.
#[derive(Default)]
pub(super) struct Queue {
    waiting: VecDeque<Work>,
    job: Option<(Work, Task<Said>)>,
}

/// Something to write in the keychain.
#[derive(Clone)]
enum Work {
    /// Keeps the token of a host.
    Keep {
        origin: String,
        pass: Pass,
        /// Whose it is, when its projects are listed.
        account: Option<GitAccount>,
        /// An older one may be there.
        before: bool,
    },
    /// Takes the token of a host away.
    Forget {
        origin: String,
        /// The person asked for it, and waits for the answer.
        told: bool,
        /// A publication that has the token was leaving at that moment.
        sending: bool,
    },
}

/// What the keychain answered.
enum Said {
    Kept,
    /// It did not take it. `clean`: it holds nothing of this host.
    NotKept {
        why: NotKept,
        clean: bool,
    },
    Forgotten,
    StillThere(NotKept),
}

impl Work {
    fn origin(&self) -> &str {
        match self {
            Work::Keep { origin, .. } | Work::Forget { origin, .. } => origin,
        }
    }

    /// Writes it, for a task: the keychain can wait for a person.
    fn done(&self, keys: &Keys) -> Said {
        let id = git_id(self.origin());
        match self {
            Work::Keep { pass, .. } => match keys.keep_safe(&id, Some(&pass.text)) {
                Ok(()) => Said::Kept,
                Err(why) => Said::NotKept {
                    why,
                    clean: keys.keep_safe(&id, None).is_ok(),
                },
            },
            Work::Forget { .. } => match keys.keep_safe(&id, None) {
                Ok(()) => Said::Forgotten,
                Err(why) => Said::StillThere(why),
            },
        }
    }

    /// The answer of a task that ended without any: that of a refusal.
    fn lost(&self) -> Said {
        match self {
            Work::Keep { .. } => Said::NotKept {
                why: NotKept::Locked,
                clean: false,
            },
            Work::Forget { .. } => Said::StillThere(NotKept::Locked),
        }
    }
}

impl Queue {
    /// Whether something is written, or waits to be.
    pub(super) fn is_busy(&self) -> bool {
        self.job.is_some() || !self.waiting.is_empty()
    }

    /// Whether something waits to be written for this host.
    fn waits(&self, origin: &str) -> bool {
        self.waiting.iter().any(|w| w.origin() == origin)
    }

    /// Whether the keychain is about to change for this host.
    pub(super) fn concerns(&self, origin: &str) -> bool {
        self.waits(origin) || self.job.as_ref().is_some_and(|(w, _)| w.origin() == origin)
    }

    /// Adds an order, in place of the one that still waits for the same host.
    fn push(&mut self, mut work: Work) {
        let same = |w: &Work| w.origin() == work.origin();
        let before = self.waiting.iter().find(|w| same(w)).cloned();
        let before = before.or_else(|| self.job.as_ref().map(|(w, _)| w.clone()).filter(same));
        // The person still waits for the answer to the first one.
        if let (
            Work::Forget { told, sending, .. },
            Some(Work::Forget {
                told: asked,
                sending: sent,
                ..
            }),
        ) = (&mut work, before)
        {
            *told |= asked;
            *sending |= sent;
        }
        self.waiting.retain(|w| w.origin() != work.origin());
        self.waiting.push_back(work);
    }
}

/// The keychain has a token for this host, with the name `user`. Without
/// `account`, whose it is stays as it was: the server is asked again.
fn has_token(state: &mut State, origin: &str, user: &str, account: Option<&GitAccount>) {
    state.git_tokens.insert(origin.to_owned(), user.to_owned());
    state.git_to_forget.remove(origin);
    if let Some(account) = account {
        let account = account.clone();
        state.git_accounts.insert(origin.to_owned(), account);
    }
}

/// The state keeps no account for this host any more.
pub(super) fn no_account(state: &mut State, origin: &str) {
    state.git_accounts.remove(origin);
    if state.git_last.as_deref() == Some(origin) {
        state.git_last = None;
    }
}

/// The host of an origin, to show.
pub(crate) fn host(origin: &str) -> &str {
    origin.split_once("://").map_or(origin, |(_, host)| host)
}

impl Workbench {
    /// A number for a task that signs in, or for an order about a token.
    pub(super) fn online_turn(&mut self) -> u64 {
        self.online.turn += 1;
        self.online.turn
    }

    /// Whether what the task `turn` brings for this host is older than the
    /// last order the person gave.
    pub(super) fn online_is_old(&self, origin: &str, turn: u64) -> bool {
        self.online
            .last
            .get(origin)
            .is_some_and(|last| turn <= *last)
    }

    /// The host accepted a sign-in: it is used again, unless the person gave
    /// another order since. Says whether it is.
    pub(super) fn online_accept(&mut self, accepted: Accepted) -> bool {
        let Accepted {
            origin,
            turn,
            used,
            account,
        } = accepted;
        if self.online_is_old(&origin, turn) {
            return false;
        }
        let online = &mut self.online;
        match used {
            // The token stays: it is for the next time the person wants it.
            Used::Own => {
                online.own.insert(origin);
            }
            Used::Held => {
                online.own.remove(&origin);
                self.online_know(&origin, account);
            }
            Used::Read(pass) => {
                online.own.remove(&origin);
                online.tokens.entry(origin.clone()).or_insert(pass);
                self.online_know(&origin, account);
            }
            Used::Given { pass, keep } => {
                online.last.insert(origin.clone(), turn);
                online.own.remove(&origin);
                let before = online.tokens.insert(origin.clone(), pass.clone());
                if before.is_none_or(|before| before.text != pass.text) {
                    online.accounts.another_token(&origin);
                }
                if keep {
                    self.online_keep(origin, pass, account);
                } else {
                    self.online_drop_kept(&origin);
                    self.online_know(&origin, account);
                }
            }
        }
        true
    }

    /// Keeps a token the host accepted in the keychain.
    fn online_keep(&mut self, origin: String, pass: Pass, account: Option<GitAccount>) {
        let t = self.strings();
        self.online_refresh_git();
        if !self.config.keys.in_keychain() {
            self.say(Level::Warn, t.ol_no_keychain.to_owned());
            self.online_drop_kept(&origin);
            self.online_know(&origin, account);
            return;
        }
        let state = &self.state;
        let before =
            state.git_tokens.contains_key(&origin) || state.git_to_forget.contains(&origin);
        if !self.online_change_git(|s| has_token(s, &origin, &pass.user, account.as_ref())) {
            self.say(Level::Warn, t.ac_not_written.to_owned());
            self.online_drop_kept(&origin);
            self.online_know(&origin, account);
            return;
        }
        if account.is_some() {
            self.online.accounts.kept(&origin);
        }
        self.online.vault.push(Work::Keep {
            origin,
            pass,
            account,
            before,
        });
    }

    /// The account of this host is for this session only: its token is not
    /// kept.
    fn online_account_visits(&mut self, origin: &str) {
        if let Some(account) = self.state.git_accounts.get(origin).cloned() {
            self.online.accounts.visits(origin, account);
        }
    }

    /// The token of this host in the keychain, if there is one, is not to be
    /// used any more. That of this session stays.
    fn online_drop_kept(&mut self, origin: &str) {
        self.online_refresh_git();
        self.online_account_visits(origin);
        if self.state.git_tokens.contains_key(origin) || self.state.git_to_forget.contains(origin) {
            self.online_change_git_anyway(|s| {
                s.git_to_forget.insert(origin.to_owned());
                no_account(s, origin);
            });
            self.online.vault.push(Work::Forget {
                origin: origin.to_owned(),
                told: false,
                sending: false,
            });
        }
    }

    /// Forgets the token of a host, here and in the keychain. Here it is at
    /// once; it is said to be forgotten only once it is in both.
    ///
    /// What is being published is not cut: its task has the token already,
    /// ends with it, and brings nothing back.
    pub(crate) fn online_forget(&mut self, origin: &str) {
        let turn = self.online_turn();
        self.online.last.insert(origin.to_owned(), turn);
        self.online.tokens.remove(origin);
        self.online.own.remove(origin);
        let opening = &mut self.online.opening;
        opening.sign_in.clear(origin);
        if opening
            .asked
            .as_ref()
            .is_some_and(|(a, _)| a.origin() == origin)
        {
            // What the task was about to give is not wanted any more.
            opening.job = None;
            opening.progress = None;
            opening.changed();
        }
        if let Some(p) = &mut self.online.project
            && p.address.origin() == origin
        {
            // Another way to sign in is needed to publish.
            p.publishing.sign_in.clear(origin);
            p.publishing.sign_in_open = true;
        }
        if let Some(ctx) = self.repaint.get() {
            TokenField::ALL.into_iter().for_each(|f| f.empty(ctx));
        }
        self.online.accounts.forget(origin);
        self.online_refresh_git();
        let sending = self.online_sends_token(origin);
        let kept = self.state.git_tokens.contains_key(origin)
            || self.state.git_to_forget.contains(origin)
            || self.online.vault.concerns(origin);
        if kept || self.state.git_accounts.contains_key(origin) {
            self.online_change_git_anyway(|s| {
                if s.git_tokens.contains_key(origin) {
                    s.git_to_forget.insert(origin.to_owned());
                }
                no_account(s, origin);
            });
        }
        if !kept {
            self.online_say_forgotten(origin, sending);
            return;
        }
        self.online.vault.push(Work::Forget {
            origin: origin.to_owned(),
            told: true,
            sending,
        });
    }

    /// Asks the keychain again to erase the token it still has, when the
    /// person wants it. One given since, for this session, stays.
    pub(crate) fn online_erase(&mut self, origin: &str) {
        self.online_refresh_git();
        if self.state.git_to_forget.contains(origin) && !self.online.vault.concerns(origin) {
            self.online.vault.push(Work::Forget {
                origin: origin.to_owned(),
                told: self.online.known_token(origin, &self.state).is_none(),
                sending: false,
            });
        }
    }

    /// Whether a publication is leaving for this host with a token.
    fn online_sends_token(&self, origin: &str) -> bool {
        self.online
            .project
            .as_ref()
            .is_some_and(|p| p.address.origin() == origin && p.publishing.sends_token())
    }

    fn online_say_forgotten(&mut self, origin: &str, sending: bool) {
        let t = self.strings();
        let text = if sending {
            t.ac_forgotten_sending
        } else {
            t.ac_forgotten
        };
        let text = fill(text, &[&host(origin)]);
        // The window hides the status bar.
        self.online.accounts.said = Some(text.clone());
        self.say(Level::Info, text);
    }

    /// Asks the keychain once more to give up what it refused to: once in a
    /// session, when the person opens the window. Not at launch: the system
    /// could ask for a password out of nowhere.
    pub(super) fn online_forget_again(&mut self) {
        if !self.config.keys.in_keychain() {
            return;
        }
        let left: Vec<String> = self.state.git_to_forget.iter().cloned().collect();
        for origin in left {
            if !self.online.vault.concerns(&origin) && self.online.tried.insert(origin.clone()) {
                self.online.vault.push(Work::Forget {
                    origin,
                    told: false,
                    sending: false,
                });
            }
        }
    }

    /// The keychain had no token for this host, though the state said so.
    pub(super) fn online_token_gone(&mut self, origin: &str, turn: u64) {
        // Another one given since is on its way there.
        if !self.online_is_old(origin, turn) && !self.online.vault.concerns(origin) {
            self.online_change_git_anyway(|s| {
                s.git_tokens.remove(origin);
                no_account(s, origin);
            });
        }
    }

    /// Takes what the keychain answered, and starts the next order.
    pub(super) fn online_vault_poll(&mut self) {
        let vault = &mut self.online.vault;
        if let Some((_, task)) = &mut vault.job
            && let Some(ended) = task.poll()
            && let Some((work, _)) = vault.job.take()
        {
            // The answer says nothing of what the next order will leave.
            if !vault.waits(work.origin()) {
                let said = match ended {
                    Ended::Done(said) => said,
                    Ended::Lost => work.lost(),
                };
                self.online_vault_said(&work, said);
            }
        }
        let vault = &mut self.online.vault;
        if vault.job.is_none()
            && let Some(work) = vault.waiting.pop_front()
        {
            let (order, keys) = (work.clone(), self.config.keys.clone());
            let write = move |_: &Worker<()>| order.done(&keys);
            let task = Task::spawn("vyron-online-vault", &self.repaint, write);
            vault.job = Some((work, task));
        }
    }

    /// Writes down what the keychain holds, and says what it refused.
    fn online_vault_said(&mut self, work: &Work, said: Said) {
        let t = self.strings();
        let origin = work.origin();
        match said {
            Said::Kept => {
                if let Work::Keep { pass, account, .. } = work {
                    let account = account.as_ref();
                    self.online_change_git_anyway(|s| has_token(s, origin, &pass.user, account));
                }
            }
            Said::NotKept { why, clean } => {
                let older = matches!(work, Work::Keep { before: true, .. });
                self.online_account_visits(origin);
                self.online_change_git_anyway(|s| {
                    s.git_tokens.remove(origin);
                    no_account(s, origin);
                    if older && !clean {
                        s.git_to_forget.insert(origin.to_owned());
                    }
                });
                let text = match why {
                    NotKept::Locked => t.ol_not_kept,
                    NotKept::NoKeychain => t.ol_no_keychain,
                };
                self.say(Level::Warn, text.to_owned());
            }
            Said::Forgotten => {
                self.online_change_git_anyway(|s| {
                    s.git_tokens.remove(origin);
                    s.git_to_forget.remove(origin);
                });
                if let Work::Forget {
                    told: true,
                    sending,
                    ..
                } = work
                {
                    let sending = *sending && self.online_sends_token(origin);
                    self.online_say_forgotten(origin, sending);
                }
            }
            Said::StillThere(why) => {
                self.online_change_git_anyway(|s| {
                    s.git_to_forget.insert(origin.to_owned());
                });
                if matches!(work, Work::Forget { told: true, .. }) {
                    let text = match why {
                        NotKept::Locked => t.ac_refused,
                        NotKept::NoKeychain => t.ac_refused_none,
                    };
                    self.say(Level::Warn, fill(text, &[&host(origin)]));
                }
            }
        }
    }

    /// Changes what the state file says of the hosts. Says whether it is
    /// written: when it is not, nothing changes.
    pub(super) fn online_change_git(&mut self, change: impl Fn(&mut State)) -> bool {
        let Some(paths) = &self.paths else {
            // Nothing is kept from this window.
            change(&mut self.state);
            return true;
        };
        match self.state.change_git(&paths.state, change) {
            Ok(()) => {
                self.online.ahead = false;
                true
            }
            Err(e) => {
                tracing::warn!("could not save {}: {e}", paths.state.display());
                false
            }
        }
    }

    /// The same, for what is true whether it is written or not. What the file
    /// still says wrongly is found out when it is used.
    pub(super) fn online_change_git_anyway(&mut self, change: impl Fn(&mut State)) {
        if !self.online_change_git(&change) {
            change(&mut self.state);
            self.online.ahead = true;
        }
    }

    /// Takes what the state file says of the hosts now: another window may
    /// have kept a token since, or forgotten one, and what is decided from an
    /// older copy would leave the first in the keychain, or erase the second.
    pub(super) fn online_refresh_git(&mut self) {
        if let Some(paths) = self.paths.as_ref().filter(|_| !self.online.ahead) {
            self.state.refresh_git(&paths.state);
        }
    }
}
