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
        key: String,
        pass: Pass,
        /// Whose it is, when its projects are listed.
        account: Option<GitAccount>,
        /// An older one may be there.
        before: bool,
    },
    /// Takes the token of a host away.
    Forget {
        key: String,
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
    fn key(&self) -> &str {
        match self {
            Work::Keep { key, .. } | Work::Forget { key, .. } => key,
        }
    }

    /// Writes it, for a task: the keychain can wait for a person.
    fn done(&self, keys: &Keys) -> Said {
        let id = git_id(self.key());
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
    fn waits(&self, key: &str) -> bool {
        self.waiting.iter().any(|w| w.key() == key)
    }

    /// Whether the keychain is about to change for this host.
    pub(super) fn concerns(&self, key: &str) -> bool {
        self.waits(key) || self.job.as_ref().is_some_and(|(w, _)| w.key() == key)
    }

    /// Adds an order, in place of the one that still waits for the same host.
    fn push(&mut self, mut work: Work) {
        let same = |w: &Work| w.key() == work.key();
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
        self.waiting.retain(|w| w.key() != work.key());
        self.waiting.push_back(work);
    }
}

/// The keychain has a token for this host, with the name `user`. Without
/// `account`, whose it is stays as it was: the server is asked again.
fn has_token(state: &mut State, key: &str, user: &str, account: Option<&GitAccount>) {
    state.git_tokens.insert(key.to_owned(), user.to_owned());
    state.git_to_forget.remove(key);
    if let Some(account) = account {
        let account = account.clone();
        state.git_accounts.insert(key.to_owned(), account);
    }
}

/// The state keeps no account for this host any more.
pub(super) fn no_account(state: &mut State, key: &str) {
    state.git_accounts.remove(key);
    if state.git_last.as_deref() == Some(key) {
        state.git_last = None;
    }
}

/// The host of a key, to show; with the organization, or the collection, on
/// Azure DevOps.
pub(crate) fn host(key: &str) -> &str {
    key.split_once("://").map_or(key, |(_, host)| host)
}

impl Workbench {
    /// A number for a task that signs in, or for an order about a token.
    pub(super) fn online_turn(&mut self) -> u64 {
        self.online.turn += 1;
        self.online.turn
    }

    /// Whether what the task `turn` brings for this host is older than the
    /// last order the person gave.
    pub(super) fn online_is_old(&self, key: &str, turn: u64) -> bool {
        self.online.last.get(key).is_some_and(|last| turn <= *last)
    }

    /// The host accepted a sign-in: it is used again, unless the person gave
    /// another order since. Says whether it is.
    pub(super) fn online_accept(&mut self, accepted: Accepted) -> bool {
        let Accepted {
            key,
            turn,
            used,
            account,
        } = accepted;
        if self.online_is_old(&key, turn) {
            return false;
        }
        let online = &mut self.online;
        if let Some(p) = online.project.as_mut()
            && p.address.account() == key
        {
            // What the host refused before, it may not refuse any more.
            p.parts.forget_sign_in();
        }
        match used {
            // The token stays: it is for the next time the person wants it.
            Used::Own => {
                online.own.insert(key);
            }
            Used::Held => {
                online.own.remove(&key);
                self.online_know(&key, account);
            }
            Used::Read(pass) => {
                online.own.remove(&key);
                online.tokens.entry(key.clone()).or_insert(pass);
                self.online_know(&key, account);
            }
            Used::Given { pass, keep } => {
                online.last.insert(key.clone(), turn);
                online.own.remove(&key);
                let before = online.tokens.insert(key.clone(), pass.clone());
                if before.is_none_or(|before| before.text != pass.text) {
                    online.accounts.another_token(&key);
                }
                if keep {
                    self.online_keep(key, pass, account);
                } else {
                    self.online_drop_kept(&key);
                    self.online_know(&key, account);
                }
            }
        }
        true
    }

    /// Keeps a token the host accepted in the keychain.
    fn online_keep(&mut self, key: String, pass: Pass, account: Option<GitAccount>) {
        let t = self.strings();
        self.online_refresh_git();
        if !self.config.keys.in_keychain() {
            self.say(Level::Warn, t.ol_no_keychain.to_owned());
            self.online_drop_kept(&key);
            self.online_know(&key, account);
            return;
        }
        let state = &self.state;
        let before = state.git_tokens.contains_key(&key) || state.git_to_forget.contains(&key);
        if !self.online_change_git(|s| has_token(s, &key, &pass.user, account.as_ref())) {
            self.say(Level::Warn, t.ac_not_written.to_owned());
            self.online_drop_kept(&key);
            self.online_know(&key, account);
            return;
        }
        if account.is_some() {
            self.online.accounts.kept(&key);
        }
        self.online.vault.push(Work::Keep {
            key,
            pass,
            account,
            before,
        });
    }

    /// The account of this host is for this session only: its token is not
    /// kept.
    fn online_account_visits(&mut self, key: &str) {
        if let Some(account) = self.state.git_accounts.get(key).cloned() {
            self.online.accounts.visits(key, account);
        }
    }

    /// The token of this host in the keychain, if there is one, is not to be
    /// used any more. That of this session stays.
    fn online_drop_kept(&mut self, key: &str) {
        self.online_refresh_git();
        self.online_account_visits(key);
        if self.state.git_tokens.contains_key(key) || self.state.git_to_forget.contains(key) {
            self.online_change_git_anyway(|s| {
                s.git_to_forget.insert(key.to_owned());
                no_account(s, key);
            });
            self.online.vault.push(Work::Forget {
                key: key.to_owned(),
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
    pub(crate) fn online_forget(&mut self, key: &str) {
        let turn = self.online_turn();
        self.online.last.insert(key.to_owned(), turn);
        self.online.tokens.remove(key);
        self.online.own.remove(key);
        let opening = &mut self.online.opening;
        opening.sign_in.clear(key);
        if opening
            .asked
            .as_ref()
            .is_some_and(|(a, _)| a.account() == key)
        {
            // What the task was about to give is not wanted any more.
            opening.job = None;
            opening.progress = None;
            opening.changed();
        }
        if let Some(p) = &mut self.online.project
            && p.address.account() == key
        {
            // Another way to sign in is needed to publish.
            p.publishing.sign_in.clear(key);
            p.publishing.sign_in_open = true;
        }
        if let Some(ctx) = self.repaint.get() {
            TokenField::ALL.into_iter().for_each(|f| f.empty(ctx));
        }
        self.online.accounts.forget(key);
        self.online_refresh_git();
        let sending = self.online_sends_token(key);
        let kept = self.state.git_tokens.contains_key(key)
            || self.state.git_to_forget.contains(key)
            || self.online.vault.concerns(key);
        if kept || self.state.git_accounts.contains_key(key) {
            self.online_change_git_anyway(|s| {
                if s.git_tokens.contains_key(key) {
                    s.git_to_forget.insert(key.to_owned());
                }
                no_account(s, key);
            });
        }
        if !kept {
            self.online_say_forgotten(key, sending);
            return;
        }
        self.online.vault.push(Work::Forget {
            key: key.to_owned(),
            told: true,
            sending,
        });
    }

    /// Asks the keychain again to erase the token it still has, when the
    /// person wants it. One given since, for this session, stays.
    pub(crate) fn online_erase(&mut self, key: &str) {
        self.online_refresh_git();
        if self.state.git_to_forget.contains(key) && !self.online.vault.concerns(key) {
            self.online.vault.push(Work::Forget {
                key: key.to_owned(),
                told: self.online.known_token(key, &self.state).is_none(),
                sending: false,
            });
        }
    }

    /// Whether a publication is leaving for this host with a token.
    fn online_sends_token(&self, key: &str) -> bool {
        self.online
            .project
            .as_ref()
            .is_some_and(|p| p.address.account() == key && p.publishing.sends_token())
    }

    fn online_say_forgotten(&mut self, key: &str, sending: bool) {
        let t = self.strings();
        let text = if sending {
            t.ac_forgotten_sending
        } else {
            t.ac_forgotten
        };
        let text = fill(text, &[&host(key)]);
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
        for key in left {
            if !self.online.vault.concerns(&key) && self.online.tried.insert(key.clone()) {
                self.online.vault.push(Work::Forget {
                    key,
                    told: false,
                    sending: false,
                });
            }
        }
    }

    /// The keychain had no token for this host, though the state said so.
    pub(super) fn online_token_gone(&mut self, key: &str, turn: u64) {
        // Another one given since is on its way there.
        if !self.online_is_old(key, turn) && !self.online.vault.concerns(key) {
            self.online_change_git_anyway(|s| {
                s.git_tokens.remove(key);
                no_account(s, key);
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
            if !vault.waits(work.key()) {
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
        let key = work.key();
        match said {
            Said::Kept => {
                if let Work::Keep { pass, account, .. } = work {
                    let account = account.as_ref();
                    self.online_change_git_anyway(|s| has_token(s, key, &pass.user, account));
                }
            }
            Said::NotKept { why, clean } => {
                let older = matches!(work, Work::Keep { before: true, .. });
                self.online_account_visits(key);
                self.online_change_git_anyway(|s| {
                    s.git_tokens.remove(key);
                    no_account(s, key);
                    if older && !clean {
                        s.git_to_forget.insert(key.to_owned());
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
                    s.git_tokens.remove(key);
                    s.git_to_forget.remove(key);
                });
                if let Work::Forget {
                    told: true,
                    sending,
                    ..
                } = work
                {
                    let sending = *sending && self.online_sends_token(key);
                    self.online_say_forgotten(key, sending);
                }
            }
            Said::StillThere(why) => {
                self.online_change_git_anyway(|s| {
                    s.git_to_forget.insert(key.to_owned());
                });
                if matches!(work, Work::Forget { told: true, .. }) {
                    let text = match why {
                        NotKept::Locked => t.ac_refused,
                        NotKept::NoKeychain => t.ac_refused_none,
                    };
                    self.say(Level::Warn, fill(text, &[&host(key)]));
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
